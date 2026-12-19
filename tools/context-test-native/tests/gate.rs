#![cfg(all(debug_assertions, feature = "e2e-brp", not(target_arch = "wasm32")))]
use bevy_app::App;
use bevy_remote::{RemoteMethods, RemotePlugin};
use context_test_native::*;
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    thread,
    time::{Duration, Instant},
};

fn post(addr: SocketAddr, key: &str, name: &str, params: Value) -> Value {
    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let body = json!({"jsonrpc":"2.0","id":9,"method":name,"params":params}).to_string();
    write!(socket,"POST / HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    let mut raw = String::new();
    socket.read_to_string(&mut raw).unwrap();
    if raw.starts_with("HTTP/1.1 403") {
        return json!(403);
    }
    assert!(raw.starts_with("HTTP/1.1 200"), "{raw}");
    let out: Value = serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(out["id"], 9);
    out
}

fn sample() -> App {
    let mut app = App::new();
    install(
        &mut app,
        Session::new("probe", "check".into(), json!({}), |_, _| {
            Ok(json!("observed"))
        }),
    );
    app.update();
    app
}
#[test]
fn http_gate() {
    let mut stock = App::new();
    stock.add_plugins(RemotePlugin::default());
    let names = stock.world().resource::<RemoteMethods>().methods();
    assert_eq!(names.len(), 19);
    let mut app = sample();
    app.world_mut().resource_mut::<Session>().lease_duration = Duration::from_millis(750);
    let key = nonce();
    let endpoint = listen(app.world(), key.clone()).unwrap();
    let addr = endpoint.address;
    assert!(addr.ip().is_loopback() && addr.port() != 0);
    assert_eq!(post(addr, "invalid", "ctx_e2e/discover", Value::Null), 403);
    for method in names {
        assert_eq!(
            post(addr, &key, &method, Value::Null)["error"]["code"],
            -32601,
            "{method}"
        );
    }
    let task = thread::spawn(move || {
        let call = |op: &str, p: Value| post(addr, &key, &format!("ctx_e2e/{op}"), p);
        let info = call("discover", Value::Null);
        assert_eq!(info["result"]["app"], "probe");
        let mut p = json!({"version":1,"build":"wrong","epoch":0,"job":"j1","actions":["a"]});
        assert_eq!(call("acquire", p.clone())["error"]["code"], -32602);
        p["build"] = json!("check");
        assert_eq!(call("query", p.clone())["result"], "observed");
        assert_eq!(call("submit", p.clone())["error"]["code"], -32002);
        p["lease"] = call("acquire", p.clone())["result"]["lease"].clone();
        assert_eq!(call("acquire", p.clone())["error"]["code"], -32001);
        let ack = call("submit", p.clone());
        assert_eq!(ack["result"]["status"], "queued");
        assert_eq!(call("submit", p.clone()), ack);
        let mut conflict = p.clone();
        conflict["actions"] = json!(["b"]);
        assert_eq!(call("submit", conflict)["error"]["code"], -32602);
        assert_eq!(
            call("cancel", p.clone())["result"]["cancel_requested"],
            true
        );
        assert_eq!(call("status", p.clone())["result"]["status"], "cancelled");
        assert_eq!(call("release", p.clone())["result"]["epoch"], 1);
        assert_eq!(call("submit", p.clone())["error"]["code"], -32602);
        p["epoch"] = json!(1);
        assert!(call("acquire", p)["result"]["lease"].is_string());
    });
    let deadline = Instant::now() + Duration::from_secs(8);
    while !task.is_finished() {
        assert!(Instant::now() < deadline);
        app.update();
        thread::yield_now();
    }
    task.join().unwrap();
    let mut s = app.world_mut().resource_mut::<Session>();
    assert!(s.take().is_none());
    while s.epoch == 1 {
        assert!(Instant::now() < deadline);
        s.expire();
        thread::yield_now();
    }
    assert_eq!(s.epoch, 2);
    drop(endpoint);
    assert!(TcpStream::connect(addr).is_err());
    let next = sample();
    let _next_endpoint = listen(next.world(), nonce()).unwrap();
}
