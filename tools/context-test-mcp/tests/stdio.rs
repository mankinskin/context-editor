use serde_json::{
    json,
    Value,
};
use std::{
    io::{
        BufRead,
        BufReader,
        Write,
    },
    process::{
        ChildStdin,
        Command,
        Stdio,
    },
    sync::mpsc,
    time::Duration,
};

struct Client {
    stdin: ChildStdin,
    stdout: mpsc::Receiver<String>,
}
impl Client {
    fn send(
        &mut self,
        message: Value,
    ) {
        writeln!(&mut self.stdin, "{message}").unwrap();
    }
    fn request(
        &mut self,
        id: u32,
        method: &str,
        params: Value,
    ) -> Value {
        self.send(
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
        );
        loop {
            let line = self
                .stdout
                .recv_timeout(Duration::from_secs(660))
                .expect("server response");
            let reply: Value = serde_json::from_str(&line)
                .expect("only JSON-RPC is allowed on stdout");
            if reply["id"] == id {
                return reply;
            }
        }
    }
}

fn connect() -> (std::process::Child, Client) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_context-test-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let pipe = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(pipe).lines() {
            if tx.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let mut client = Client {
        stdin: child.stdin.take().unwrap(),
        stdout: rx,
    };
    let hello = client.request(
        1,
        "initialize",
        json!({
            "protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"interaction-test","version":"1"}
        }),
    );
    assert!(
        hello["result"]["capabilities"]["tools"].is_object(),
        "{hello}"
    );
    client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    (child, client)
}

#[test]
fn real_client() {
    let (mut child, mut client) = connect();
    let tools = client.request(2, "tools/list", json!({}));
    let tools = tools["result"]["tools"].as_array().unwrap();
    for name in ["discover", "test_run"] {
        assert!(tools.iter().any(|t| t["name"] == name));
    }
    let discovery = client.request(
        3,
        "tools/call",
        json!({"name":"discover","arguments":{}}),
    );
    let catalog = &discovery["result"]["structuredContent"];
    assert_eq!(catalog["version"], 1, "{discovery}");
    assert_eq!(catalog["native_attach"], true);
    assert!(catalog["browser"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["id"] == "G1"));
    for (i, args) in [
        json!({"version":2,"id":"worker_harvest"}),
        json!({"version":1,"id":"unknown"}),
        json!({"version":1,"id":"L4"}),
        json!({"version":1,"id":"worker_harvest","command":"unregistered"}),
    ]
    .into_iter()
    .enumerate()
    {
        let response = client.request(
            4 + i as u32,
            "tools/call",
            json!({"name":"test_run","arguments":args}),
        );
        assert!(
            response["error"].is_object()
                || response["result"]["isError"] == true,
            "{response}"
        );
    }
    let run=client.request(8,"tools/call",json!({"name":"test_run","arguments":{"version":1,"id":"worker_harvest"}}));
    let data = &run["result"]["structuredContent"];
    assert_eq!(data["exit_code"], 0, "{run}");
    assert_eq!(data["nodes"][0]["status"], "PASS");
    let trace = &data["trace"];
    assert_eq!(trace["steps"].as_array().unwrap().len(), 3);
    assert_ne!(trace["initial_state_hash"], trace["final_state_hash"]);
    // Cancel a second invocation as soon as the worker exists. Wait for
    // acknowledgement on disk because MCP suppresses cancelled responses.
    let first = std::path::Path::new(data["artifacts"].as_str().unwrap());
    let prefix = format!("{}-", child.id());
    client.send(json!({
        "jsonrpc":"2.0","id":9,"method":"tools/call",
        "params":{"name":"test_run","arguments":{"version":1,"id":"worker_harvest"}}
    }));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let next = loop {
        if let Some(dir) = std::fs::read_dir(first.parent().unwrap())
            .unwrap()
            .flatten()
            .find(|f| {
                f.path() != first
                    && f.file_name().to_string_lossy().starts_with(&prefix)
                    && f.path().join("runner.log").is_file()
            })
        {
            break dir.path();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "second worker missing"
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    client.send(json!({"jsonrpc":"2.0","method":"notifications/cancelled",
        "params":{"requestId":9,"reason":"test cancellation"}}));
    let outcome = next.join("outcome.json");
    loop {
        if let Ok(bytes) = std::fs::read(&outcome) {
            if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
                assert_eq!(v["status"], "cancelled", "{v}");
                break;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "cancellation timed out"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        client.request(10, "tools/list", json!({}))["result"]["tools"]
            .is_array()
    );
    drop(client);
    assert!(child.wait().unwrap().success());
}

#[test]
#[ignore = "launches the opt-in native BRP fixture"]
fn native_worker() {
    let (mut child, mut client) = connect();
    let mut seq = 10;
    let mut call = |action: &str, query: Option<&str>| {
        seq += 1;
        let reply=client.request(seq,"tools/call",json!({
            "name":"native_session",
            "arguments":{"version":1,"action":action,"job":"harvest","query":query}
        }));
        let result = reply["result"]["structuredContent"].clone();
        assert!(!result.is_null(), "{action}: {reply}");
        result
    };
    for _ in 0..2 {
        let config = call("launch", None);
        assert_eq!(
            config["capabilities"]["fixture"],
            "econ-rts/worker-harvest"
        );
        let before = call("inspect", None);
        for alias in ["worker_1", "deposit_1"] {
            let target = call("inspect", Some(alias));
            assert_eq!(before[alias], target["id"]);
            assert_eq!(target["viewport_px"].as_array().unwrap().len(), 2);
        }
        assert_eq!(before, call("inspect", None));
        assert_eq!(call("submit", None)["status"], "queued");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let done = loop {
            let result = call("status", None);
            if result["status"] != "queued" {
                break result;
            }
            assert!(std::time::Instant::now() < deadline);
        };
        assert_eq!(done["status"], "done", "{done}");
        assert_eq!(call("submit", None), done, "retry must not run twice");
        let trace = call("trace", None);
        assert_eq!(trace["initial_state_hash"], before["hash"]);
        assert_eq!(
            trace["steps"][1]["diagnostic"]["command_enqueued"],
            "ContextualOrder"
        );
        let after = call("inspect", None);
        assert_eq!(trace["final_state_hash"], after["hash"]);
        assert_ne!(before["hash"], after["hash"]);
        assert_eq!(call("replay", None)["hash"], after["hash"]);
        assert_eq!(call("stop", None)["status"], "detached");
    }
    drop(client);
    assert!(child.wait().unwrap().success());
}
