use super::*;
use bevy_remote::{
    BrpMessage,
    BrpRequest,
    BrpResponse,
    BrpSender,
};
use http_body_util::{
    BodyExt,
    Full,
    Limited,
};
use hyper::{
    body::{
        Bytes,
        Incoming,
    },
    service::service_fn,
    Request,
    Response,
    StatusCode,
};
use hyper_util::rt::TokioIo;
use std::{
    io,
    net::{
        Ipv4Addr,
        SocketAddr,
        TcpListener,
    },
    thread,
};
use tokio::sync::oneshot;
const MAX_BYTES: usize = 256 * 1024;
type Reply = Response<Full<Bytes>>;

pub struct Endpoint {
    pub address: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    handle: Option<thread::JoinHandle<()>>,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        if let Some(task) = self.handle.take() {
            let _ = task.join();
        }
    }
}

pub fn listen(
    world: &World,
    key: String,
) -> io::Result<Endpoint> {
    if !allowed(world)
        || key.len() != 64
        || !key.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(io::Error::other("invalid registry or local session key"));
    }
    let sender = (**world.resource::<BrpSender>()).clone();
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    socket.set_nonblocking(true)?;
    let address = socket.local_addr()?;
    let (tx, mut stop) = oneshot::channel();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let task = thread::spawn(move || {
        runtime.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(socket).unwrap();
            loop {
                tokio::select! {
                    _=&mut stop=>break,
                    conn=listener.accept()=>{
                        let Ok((stream,_))=conn else{break};
                        let svc=service_fn(|req|serve(req,address,&key,&sender));
                        let mut http=hyper::server::conn::http1::Builder::new();
                        http.keep_alive(false).max_buf_size(16384);
                        let conn=http.serve_connection(TokioIo::new(stream),svc);
                        // Give a release acknowledgement time to flush when
                        // the owning application immediately tears down.
                        tokio::pin!(conn);
                        tokio::select! {
                            _ = &mut stop => {
                                let _ = tokio::time::timeout(Duration::from_millis(150),conn).await;
                                break;
                            }
                            _ = tokio::time::timeout(Duration::from_secs(4), &mut conn) => {}
                        }
                    }
                }
            }
        })
    });
    Ok(Endpoint {
        address,
        stop: Some(tx),
        handle: Some(task),
    })
}

fn reject(code: StatusCode) -> io::Result<Reply> {
    let mut r = Response::new(Full::default());
    *r.status_mut() = code;
    Ok(r)
}

async fn serve(
    req: Request<Incoming>,
    addr: SocketAddr,
    key: &str,
    sender: &async_channel::Sender<BrpMessage>,
) -> io::Result<Reply> {
    let h = req.headers();
    if req.method() != hyper::Method::POST
        || req.uri().path() != "/"
        || h.contains_key("origin")
        || h.get("host").and_then(|v| v.to_str().ok())
            != Some(&addr.to_string())
        || h.get("authorization").and_then(|v| v.to_str().ok())
            != Some(&format!("Bearer {key}"))
    {
        return reject(StatusCode::FORBIDDEN);
    }
    let Ok(body) = Limited::new(req.into_body(), MAX_BYTES).collect().await
    else {
        return reject(StatusCode::PAYLOAD_TOO_LARGE);
    };
    let Ok(call) = serde_json::from_slice::<BrpRequest>(&body.to_bytes())
    else {
        return reject(StatusCode::BAD_REQUEST);
    };
    if call.jsonrpc != "2.0" || call.id.is_none() {
        return reject(StatusCode::BAD_REQUEST);
    }
    let result = if !METHODS.contains(&call.method.as_str()) {
        Err(error(-32601, "method not found"))
    } else {
        let (tx, rx) = async_channel::bounded(1);
        sender
            .try_send(BrpMessage {
                method: call.method,
                params: call.params,
                sender: tx,
            })
            .map_err(io::Error::other)?;
        rx.recv().await.map_err(io::Error::other)?
    };
    let data = serde_json::to_vec(&BrpResponse::new(call.id, result))?;
    if data.len() > MAX_BYTES {
        return reject(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let mut response = Response::new(Full::new(Bytes::from(data)));
    response
        .headers_mut()
        .insert("content-type", "application/json".parse().unwrap());
    Ok(response)
}
