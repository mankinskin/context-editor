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
        let checkpoint = (action == "mismatch")
            .then(|| json!({"step":1,"hash":"0x0000000000000000"}));
        let action = if checkpoint.is_some() {
            "replay"
        } else {
            action
        };
        let reply=client.request(seq,"tools/call",json!({
            "name":"native_session",
            "arguments":{"version":1,"action":action,"job":"harvest","query":query,"checkpoint":checkpoint}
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
        let failed = call("mismatch", None);
        assert_eq!(failed["status"], "diverged", "{failed}");
        assert!(failed["reason"]
            .as_str()
            .unwrap()
            .contains("first divergence at step 1"));
        assert_eq!(call("replay", None)["hash"], after["hash"]);
        assert_eq!(call("stop", None)["status"], "detached");
    }
    drop(client);
    assert!(child.wait().unwrap().success());
}

fn native(
    client: &mut Client,
    id: &mut u32,
    args: Value,
) -> Value {
    *id += 1;
    let mut args = args;
    args["version"] = json!(1);
    let response = client.request(
        *id,
        "tools/call",
        json!({"name":"native_session","arguments":args}),
    );
    let data = response["result"]["structuredContent"].clone();
    assert!(!data.is_null(), "{args}: {response}");
    data
}

fn wait_job(
    call: &mut impl FnMut(Value) -> Value,
    job: &str,
) -> Value {
    let deadline =
        std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let reply = call(json!({"action":"status","job":job}));
        if reply["status"] != "queued" {
            return reply;
        }
        assert!(std::time::Instant::now() < deadline, "{job} timed out");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
#[ignore = "launches explicit native fixtures"]
fn native_apps() {
    let (mut child, mut client) = connect();
    let mut seq = 10;
    for (fixture, check, expected) in [
        ("graph-editor/sample-graph", "selected", json!(1)),
        ("turnbased-rpg/battlefield", "active", json!(1)),
        ("svo-demo/showcase", "view", json!(1)),
        ("level-editor/dynamic-entities", "selected", Value::Null),
    ] {
        eprintln!("checking {fixture}");
        let mut call = |args| native(&mut client, &mut seq, args);
        let info = call(json!({"action":"launch","fixture":fixture}));
        assert_eq!(info["capabilities"]["fixture"], fixture);
        let before = call(json!({"action":"inspect"}));
        let page = call(
            json!({"action":"inspect","query":{"kind":"entities","limit":1}}),
        );
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        let id = &page["items"][0]["entity"];
        let detail = call(
            json!({"action":"inspect","query":{"kind":"entity","entity":id}}),
        );
        assert_eq!(&detail["entity"], id);
        assert!(detail["components"].is_array());
        for q in ["resources", "camera"] {
            assert!(call(json!({"action":"inspect","query":q})).is_object());
        }
        let ray = call(
            json!({"action":"inspect","query":{"kind":"ray","logical_px":[640,360]}}),
        );
        assert_eq!(ray["direction"].as_array().unwrap().len(), 3);
        assert_eq!(before, call(json!({"action":"inspect"})));
        let checkpoint = call(json!({"action":"inspect","query":"checkpoint"}));
        assert_eq!(checkpoint["snapshot"], before);
        let ack = call(
            json!({"action":"submit","job":"primary","revision":checkpoint["revision"]}),
        );
        assert_eq!(ack["status"], "queued");
        let done = wait_job(&mut call, "primary");
        assert_eq!(done["status"], "done", "{done}");
        let after = call(json!({"action":"inspect"}));
        if !expected.is_null() {
            assert_eq!(after[check], expected, "{fixture}")
        }
        let trace = call(json!({"action":"trace","job":"primary"}));
        assert_eq!(trace["steps"][0]["snapshot"], after);
        let invalid = call(
            json!({"action":"submit","job":"invalid","actions":[{"op":"frame","count":999999}]}),
        );
        assert_eq!(invalid["status"], "queued");
        let failed = wait_job(&mut call, "invalid");
        assert_eq!(failed["status"], "failed", "{failed}");
        assert_eq!(failed["step"], 0);
        assert_eq!(after, call(json!({"action":"inspect"})));
        if fixture.starts_with("graph-") {
            let fields = call(json!({"action":"inspect","query":"inspector"}));
            let field = fields["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["label"] == "Simulate Layout")
                .unwrap_or_else(|| panic!("{fields}"));
            call(json!({"action":"submit","job":"edit","actions":[
                {"op":"edit","section":field["section"],"field":field["field"],"value":!after["running"].as_bool().unwrap()}
            ]}));
            let edit = wait_job(&mut call, "edit");
            assert_eq!(edit["status"], "done", "{edit}");
            assert_ne!(
                after["running"],
                call(json!({"action":"inspect"}))["running"]
            );
            for q in ["input", "metrics", "logs", "graph"] {
                assert!(call(json!({"action":"inspect","query":q})).is_object());
            }
            let reset = call(json!({"action":"reset"}));
            assert_ne!(reset["scope"], info["scope"]);
            assert_eq!(before, call(json!({"action":"inspect"})));
        }
        if fixture.starts_with("graph-") {
            for (args, message) in [
                (
                    json!({"action":"inspect","query":{"kind":"entity","entity":id}}),
                    "stale handle",
                ),
                (
                    json!({"action":"submit","job":"stale","revision":checkpoint["revision"]}),
                    "stale revision",
                ),
            ] {
                seq += 1;
                let mut args = args;
                args["version"] = json!(1);
                let resp = client.request(
                    seq,
                    "tools/call",
                    json!({"name":"native_session","arguments":args}),
                );
                assert!(resp.to_string().contains(message), "{resp}");
            }
        }
        assert_eq!(
            native(&mut client, &mut seq, json!({"action":"stop"}))["status"],
            "detached"
        );
    }
    drop(client);
    assert!(child.wait().unwrap().success());
}

#[test]
#[ignore = "launches the native simulation"]
fn native_clock() {
    let (mut child, mut client) = connect();
    let mut seq = 10;
    let mut call = |args| native(&mut client, &mut seq, args);
    call(json!({"action":"launch"}));
    let before = call(json!({"action":"inspect","query":"economy"}));
    assert!(before["commands"].is_array());
    call(json!({"action":"submit","job":"clock","actions":[
        {"op":"domain","command":"pause"},{"op":"frame","count":4},
        {"op":"domain","command":"step"},{"op":"domain","command":"resume"}
    ]}));
    let done = wait_job(&mut call, "clock");
    assert_eq!(done["status"], "done", "{done}");
    let trace = call(json!({"action":"trace","job":"clock"}));
    let steps = &trace["steps"];
    assert_eq!(steps[0]["snapshot"], steps[1]["snapshot"]);
    assert_eq!(
        steps[2]["snapshot"]["tick"],
        steps[0]["snapshot"]["tick"].as_u64().unwrap() + 1,
        "{trace}"
    );
    assert_eq!(steps[3]["snapshot"]["paused"], false);
    call(json!({"action":"stop"}));
    drop(client);
    assert!(child.wait().unwrap().success());
}
