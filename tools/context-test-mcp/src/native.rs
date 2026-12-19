//! A single owned or externally configured local session. The agent cannot
//! choose an address, executable, bearer key or arbitrary BRP method.
use super::{
    internal,
    root,
    VERSION,
};
use http_body_util::{
    BodyExt,
    Full,
    Limited,
};
use hyper::{
    body::Bytes,
    client::conn::http1,
    Request,
};
use hyper_util::rt::TokioIo;
use kernel_test_support::TraceRecord;
use rmcp::{
    schemars,
    ErrorData,
};
use serde::Deserialize;
use serde_json::{
    json,
    Value,
};
use std::{
    env,
    net::{
        Ipv4Addr,
        SocketAddr,
    },
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{
        AsyncBufReadExt,
        AsyncWriteExt,
        BufReader,
    },
    net::TcpStream,
    process::{
        Child,
        Command,
    },
    time::timeout,
};
use xtask::fingerprint::{
    compute_build_fingerprint,
    FingerprintConfig,
};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommandArgs {
    pub version: u32,
    pub action: Action,
    pub job: Option<String>,
    /// A named query or an object with kind and query-specific arguments.
    pub query: Option<Value>,
    /// Compare this step against an independent expectation on replay.
    pub checkpoint: Option<Checkpoint>,
    /// Optional submit precondition from inspect query checkpoint.
    pub revision: Option<String>,
    pub fixture: Option<String>,
    pub actions: Option<Vec<Value>>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    step: usize,
    hash: String,
}

#[derive(Deserialize, schemars::JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Launch,
    Reset,
    Attach,
    Inspect,
    Submit,
    Status,
    Cancel,
    Trace,
    Replay,
    Stop,
}

type Result<T> = std::result::Result<T, ErrorData>;
fn invalid(msg: &'static str) -> ErrorData {
    ErrorData::invalid_params(msg, None)
}

struct Target {
    fixture: &'static str,
    app: &'static str,
    binary: &'static str,
    entry: &'static str,
}
const TARGETS: &[Target] = &[
    Target {
        fixture: "econ-rts/worker-harvest",
        app: "econ-rts",
        binary: "worker_harvest_proof",
        entry: "native_worker::serve",
    },
    Target {
        fixture: "level-editor/dynamic-entities",
        app: "level-editor",
        binary: "level_editor_gizmo_undo",
        entry: "serve",
    },
    Target {
        fixture: "graph-editor/sample-graph",
        app: "graph-editor",
        binary: "graph-editor",
        entry: "interaction::serve",
    },
    Target {
        fixture: "turnbased-rpg/battlefield",
        app: "turnbased-rpg",
        binary: "turnbased-rpg",
        entry: "interaction::serve",
    },
    Target {
        fixture: "svo-demo/showcase",
        app: "svo-demo",
        binary: "svo-demo",
        entry: "serve",
    },
];

pub fn fixtures() -> Vec<&'static str> {
    TARGETS.iter().map(|t| t.fixture).collect()
}

pub struct Session {
    target: &'static Target,
    child: Option<Child>,
    executable: PathBuf,
    addr: SocketAddr,
    key: String,
    info: Value,
    lease: Value,
}

async fn build(target: &Target) -> Result<(PathBuf, String)> {
    let config = FingerprintConfig::for_target(
        "native-interaction",
        "dev",
        &["e2e-brp".into()],
        env::consts::ARCH,
    );
    let hash = compute_build_fingerprint(&root(), &config)
        .map_err(internal)?
        .hex;
    let out = Command::new("cargo")
        .current_dir(root())
        .env("CTX_BUILD_FINGERPRINT", &hash)
        .args([
            "test",
            "--locked",
            "-p",
            target.app,
            "--features",
            "e2e-brp",
            if target.binary == target.app {
                "--bin"
            } else {
                "--test"
            },
            target.binary,
            "--no-run",
            "--message-format=json-render-diagnostics",
        ])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(internal)?;
    if !out.status.success() {
        return Err(internal(String::from_utf8_lossy(&out.stderr)));
    }
    let path = out
        .stdout
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find(|v| {
            v["target"]["name"] == target.binary
                && v["profile"]["test"] == true
                && v["executable"].is_string()
        })
        .ok_or_else(|| internal("fixture host was not built"))?;
    Ok((PathBuf::from(path["executable"].as_str().unwrap()), hash))
}

impl Session {
    async fn call(
        &self,
        op: &str,
        mut params: Value,
    ) -> Result<Value> {
        params["version"] = json!(VERSION);
        params["build"] = self.info["build"].clone();
        params["epoch"] = self.info["epoch"].clone();
        params["lease"] = self.lease.clone();
        let body = json!({"jsonrpc":"2.0","id":1,"method":format!("ctx_e2e/{op}"),"params":params});
        timeout(Duration::from_secs(5), async {
            let stream =
                TcpStream::connect(self.addr).await.map_err(internal)?;
            let (mut client, conn) = http1::handshake(TokioIo::new(stream))
                .await
                .map_err(internal)?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            let request = Request::post("/")
                .header("Host", self.addr.to_string())
                .header("Content-Type", "application/json")
                .header("Authorization", format!("Bearer {}", self.key))
                .body(Full::new(Bytes::from(body.to_string())))
                .map_err(internal)?;
            let reply = client.send_request(request).await.map_err(internal)?;
            if !reply.status().is_success() {
                return Err(internal(reply.status()));
            }
            let raw = Limited::new(reply.into_body(), 256 * 1024)
                .collect()
                .await
                .map_err(internal)?
                .to_bytes();
            let response: Value =
                serde_json::from_slice(&raw).map_err(internal)?;
            if response["jsonrpc"] != "2.0" || response["id"] != 1 {
                return Err(internal("invalid BRP reply"));
            }
            response
                .get("result")
                .cloned()
                .ok_or_else(|| internal(&response["error"]))
        })
        .await
        .map_err(|_| internal("BRP deadline exceeded"))?
    }

    async fn open(
        owned: bool,
        target: &'static Target,
    ) -> Result<Self> {
        let (executable, hash) =
            timeout(Duration::from_secs(600), build(target))
                .await
                .map_err(internal)??;
        let (addr, key, child) = if owned {
            let mut random = [0; 32];
            getrandom::fill(&mut random).map_err(internal)?;
            let key: String =
                random.iter().map(|b| format!("{b:02x}")).collect();
            let mut child = Command::new(&executable)
                .current_dir(root())
                .env("CTX_BRP_KEY", &key)
                .env("CTX_BRP_OWNED", "1")
                .args(["--exact", "--ignored", target.entry, "--nocapture"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(internal)?;
            let mut lines =
                BufReader::new(child.stdout.take().unwrap()).lines();
            let addr = timeout(Duration::from_secs(20), async {
                while let Some(line) =
                    lines.next_line().await.map_err(internal)?
                {
                    if let Some(addr) = line.strip_prefix("CTX_BRP_READY ") {
                        return addr.parse::<SocketAddr>().map_err(internal);
                    }
                }
                Err(internal("host exited before readiness"))
            })
            .await
            .map_err(internal)??;
            tokio::spawn(async move {
                while let Ok(Some(_)) = lines.next_line().await {}
            });
            (addr, key, Some(child))
        } else {
            (
                env::var("CTX_BRP_ADDR")
                    .map_err(internal)?
                    .parse()
                    .map_err(internal)?,
                env::var("CTX_BRP_KEY").map_err(internal)?,
                None,
            )
        };
        Self::connect(target, executable, hash, addr, key, child).await
    }

    async fn connect(
        target: &'static Target,
        executable: PathBuf,
        hash: String,
        addr: SocketAddr,
        key: String,
        child: Option<Child>,
    ) -> Result<Self> {
        if addr.ip() != Ipv4Addr::LOCALHOST || addr.port() == 0 {
            return Err(invalid("loopback endpoint required"));
        }
        let mut session = Self {
            target,
            addr,
            key,
            child,
            executable,
            info: Value::Null,
            lease: Value::Null,
        };
        let info = session.call("discover", json!({})).await?;
        if info["version"] != VERSION
            || info["build"] != hash
            || info["app"] != target.app
            || info["capabilities"]["fixture"] != target.fixture
        {
            return Err(invalid("incompatible host, fixture or build"));
        }
        session.info = info;
        Ok(session)
    }

    async fn replay(
        &self,
        trace: Value,
        checkpoint: Option<Checkpoint>,
    ) -> Result<Value> {
        let mut record: TraceRecord = serde_json::from_value(trace)
            .map_err(|_| invalid("expected scripted harvest trace"))?;
        if let Some(check) = checkpoint {
            if check.hash.len() != 18
                || !check.hash.starts_with("0x")
                || !check.hash[2..].bytes().all(|c| c.is_ascii_hexdigit())
            {
                return Err(invalid("expected 0x and 16 hexadecimal digits"));
            }
            record
                .steps
                .get_mut(check.step)
                .ok_or_else(|| invalid("invalid checkpoint index"))?
                .state_hash_after = check.hash.to_ascii_lowercase();
        }
        let mut child = Command::new(&self.executable)
            .current_dir(root())
            .args([
                "--exact",
                "--ignored",
                "native_worker::replay",
                "--nocapture",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(internal)?;
        let data = serde_json::to_vec(&record).map_err(internal)?;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&data)
            .await
            .map_err(internal)?;
        let output = timeout(Duration::from_secs(15), child.wait_with_output())
            .await
            .map_err(internal)?
            .map_err(internal)?;
        if output.status.success() {
            if let Some(reason) = String::from_utf8_lossy(&output.stdout)
                .lines()
                .find_map(|s| s.strip_prefix("CTX_DIVERGENCE "))
            {
                return serde_json::from_str(reason).map_err(internal);
            }
        }
        if !output.status.success()
            || !String::from_utf8_lossy(&output.stdout)
                .contains(&format!("CTX_REPLAY_OK {}", record.final_state_hash))
        {
            return Err(internal(String::from_utf8_lossy(&output.stderr)));
        }
        Ok(
            json!({"status":"replayed","steps":record.steps.len(),"hash":record.final_state_hash}),
        )
    }
}

pub async fn handle(
    slot: &mut Option<Session>,
    req: CommandArgs,
) -> Result<Value> {
    use Action::*;
    if req.version != VERSION {
        return Err(invalid("unsupported protocol"));
    }
    if req.checkpoint.is_some() && req.action != Replay {
        return Err(invalid("checkpoint requires replay"));
    }
    if matches!(req.action, Launch | Attach) {
        if slot.is_some() {
            return Err(invalid("stop current session first"));
        }
        let name = req.fixture.as_deref().unwrap_or(TARGETS[0].fixture);
        let target = TARGETS
            .iter()
            .find(|t| t.fixture == name)
            .ok_or_else(|| invalid("unknown fixture"))?;
        let session = Session::open(req.action == Launch, target).await?;
        let info = session.info.clone();
        *slot = Some(session);
        return Ok(info);
    }
    if req.action == Reset {
        let session =
            slot.as_ref().ok_or_else(|| invalid("no active session"))?;
        if session.child.is_none() {
            return Err(invalid("reset requires an owned fixture"));
        }
        let target = session.target;
        let mut old = slot.take().unwrap();
        if let Some(mut child) = old.child.take() {
            child.kill().await.map_err(internal)?;
        }
        let new = Session::open(true, target).await?;
        let info = new.info.clone();
        *slot = Some(new);
        return Ok(info);
    }
    if req.action == Stop {
        let mut session =
            slot.take().ok_or_else(|| invalid("no active session"))?;
        if !session.lease.is_null() {
            session.call("release", json!({})).await?;
        }
        if let Some(mut child) = session.child.take() {
            if session.lease.is_null() {
                child.kill().await.map_err(internal)?;
            } else {
                timeout(Duration::from_secs(5), child.wait())
                    .await
                    .map_err(internal)?
                    .map_err(internal)?;
            }
        }
        return Ok(json!({"status":"detached"}));
    }
    let session = slot.as_mut().ok_or_else(|| invalid("no active session"))?;
    if req.action == Inspect {
        return session
            .call(
                "query",
                json!({"query":req.query.unwrap_or_else(||"snapshot".into())}),
            )
            .await;
    }
    let job = req
        .job
        .filter(|j| !j.is_empty() && j.len() <= 96)
        .ok_or_else(|| invalid("job required"))?;
    if req.action == Submit && session.lease.is_null() {
        let r = session.call("acquire", json!({})).await?;
        session.lease = r["lease"].clone();
    }
    let params = json!({"job":job});
    let actions = req
        .actions
        .map(Value::Array)
        .unwrap_or_else(|| session.info["capabilities"]["actions"].clone());
    match req.action {
        Submit => session
            .call(
                "submit",
                json!({"job":job,"actions":actions,"revision":req.revision}),
            )
            .await,
        Status => session.call("status", params).await,
        Cancel => session.call("cancel", params).await,
        Trace => session.call("trace", params).await,
        Replay if session.target.app != "econ-rts" =>
            Err(invalid("serialized replay unavailable for this fixture")),
        Replay =>
            session
                .replay(session.call("trace", params).await?, req.checkpoint)
                .await,
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "launches external graph fixture"]
    async fn attached_controller_does_not_own_process() {
        let target = &TARGETS[2];
        let (exe, hash) = build(target).await.unwrap();
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).unwrap();
        let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut host = Command::new(&exe)
            .current_dir(root())
            .env("CTX_BRP_KEY", &key)
            .env_remove("CTX_BRP_OWNED")
            .args(["--exact", "--ignored", target.entry, "--nocapture"])
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(host.stdout.take().unwrap()).lines();
        let addr = timeout(Duration::from_secs(20), async {
            while let Some(line) = lines.next_line().await.unwrap() {
                if let Some(addr) = line.strip_prefix("CTX_BRP_READY ") {
                    return addr.parse::<SocketAddr>().unwrap();
                }
            }
            panic!("host never became ready")
        })
        .await
        .unwrap();
        let args = |action: &str| {
            serde_json::from_value(
                json!({"version":1,"action":action,"job":"j"}),
            )
            .unwrap()
        };
        for epoch in 0..2 {
            let session = Session::connect(
                target,
                exe.clone(),
                hash.clone(),
                addr,
                key.clone(),
                None,
            )
            .await
            .unwrap();
            assert_eq!(session.info["epoch"], epoch);
            let mut slot = Some(session);
            assert!(handle(&mut slot, args("reset")).await.is_err());
            handle(&mut slot, args("submit")).await.unwrap();
            handle(&mut slot, args("stop")).await.unwrap();
            assert!(host.try_wait().unwrap().is_none());
        }
        host.kill().await.unwrap();
    }
}
