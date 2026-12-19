#![cfg(all(
    debug_assertions,
    feature = "e2e-brp",
    not(target_arch = "wasm32")
))]
//! Native opt-in bridge. HTTP owns no World references. Bevy dispatches
//! provider calls at RemoteLast and queues control requests for the driver.
use bevy_app::App;
use bevy_ecs::prelude::*;
pub use bevy_remote::{
    BrpError,
    BrpResult,
    RemoteLast,
};
use bevy_remote::{
    RemoteMethodSystemId,
    RemoteMethods,
    RemotePlugin,
};
use serde_json::{
    json,
    Value,
};
use std::time::{
    Duration,
    Instant,
};
pub mod driver;
mod http;
pub use kernel_test_support as support;
mod inspect;
pub use http::{
    listen,
    Endpoint,
};
pub use serde_json;

const METHODS: &[&str] = &[
    "ctx_e2e/discover",
    "ctx_e2e/acquire",
    "ctx_e2e/release",
    "ctx_e2e/query",
    "ctx_e2e/submit",
    "ctx_e2e/status",
    "ctx_e2e/cancel",
    "ctx_e2e/trace",
];

pub fn error(
    code: i16,
    message: &str,
) -> BrpError {
    BrpError {
        code,
        message: message.into(),
        data: None,
    }
}
pub fn nonce() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("native random source");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Resource)]
pub struct Session {
    scope: String,
    pub app: &'static str,
    pub build: String,
    pub epoch: u64,
    revision: u64,
    baseline: Option<(String, Value)>,
    pub lease_duration: Duration,
    lease: Option<(String, Instant)>,
    pub capabilities: Value,
    query: fn(&World, &Value) -> BrpResult,
    pending: Option<(String, Value)>,
    active: bool,
    pub cancel: bool,
    last: Option<(String, Value, Value)>,
    trace: Option<Value>,
    seen: std::collections::HashSet<String>,
}
impl Session {
    pub fn new(
        app: &'static str,
        build: String,
        capabilities: Value,
        query: fn(&World, &Value) -> BrpResult,
    ) -> Self {
        Self {
            scope: nonce(),
            app,
            build,
            epoch: 0,
            revision: 0,
            baseline: None,
            lease_duration: Duration::from_secs(30),
            lease: None,
            capabilities,
            query,
            pending: None,
            active: false,
            cancel: false,
            last: None,
            trace: None,
            seen: Default::default(),
        }
    }
    pub fn expire(&mut self) {
        if self
            .lease
            .as_ref()
            .is_some_and(|(_, end)| Instant::now() >= *end)
        {
            self.release();
        }
    }
    fn release(&mut self) {
        self.lease = None;
        self.cancel = self.active;
        self.pending = None;
        self.epoch += 1;
        self.baseline = None;
        self.last = None;
        self.trace = None;
        self.seen.clear();
    }
    pub fn take(&mut self) -> Option<(String, Value)> {
        self.expire();
        let job = self.pending.take()?;
        self.active = true;
        Some(job)
    }
    pub fn finish(
        &mut self,
        result: Value,
        trace: Option<Value>,
    ) {
        if let Some((_, _, out)) = &mut self.last {
            *out = result;
            self.trace = trace;
        }
        self.revision += 1;
        self.active = false;
        self.cancel = false;
    }
}

fn dispatch(
    world: &mut World,
    method: &str,
    params: Value,
) -> BrpResult {
    let mut s = world.resource_mut::<Session>();
    s.expire();
    if method == "ctx_e2e/discover" {
        let capabilities = s.capabilities.clone();
        let capabilities = inspect::manifest(world, capabilities);
        let s = world.resource::<Session>();
        return Ok(
            json!({"version":1,"app":s.app,"build":s.build,"epoch":s.epoch,
            "kernel_queries":capabilities["kernel_queries"], "scope":s.scope, "methods":METHODS,"capabilities":capabilities,"lease_ms":s.lease_duration.as_millis()}),
        );
    }
    if params["version"] != 1
        || params["build"] != s.build
        || params["epoch"] != s.epoch
    {
        return Err(error(-32602, "incompatible version, build or epoch"));
    }
    if method == "ctx_e2e/query" {
        let query = s.query;
        let req = &params["query"];
        if req == "checkpoint" || req["kind"] == "diff" {
            if s.active || s.pending.is_some() {
                return Err(error(-32001, "job busy"));
            }
            let token = format!("{}:{}:{}", s.scope, s.epoch, s.revision);
            let baseline = s.baseline.clone();
            let snapshot = query(world, &json!("snapshot"))?;
            if req == "checkpoint" {
                return Ok(json!({"revision":token,"snapshot":snapshot}));
            }
            if req["since"] == token {
                return Ok(json!({"revision":token,"changes":{}}));
            }
            let (_, before) = baseline
                .filter(|(revision, _)| req["since"] == *revision)
                .ok_or_else(|| {
                    error(-32602, "diff requires previous revision")
                })?;
            let mut changes = json!({});
            for key in before
                .as_object()
                .into_iter()
                .chain(snapshot.as_object())
                .flat_map(|o| o.keys())
            {
                if before.get(key) != snapshot.get(key) {
                    changes[key] =
                        json!({"before":before[key],"after":snapshot[key]})
                }
            }
            return Ok(json!({"revision":token,"changes":changes}));
        }
        return inspect::query(world, &params["query"])
            .unwrap_or_else(|| query(world, &params["query"]));
    }
    if method == "ctx_e2e/acquire" {
        if s.lease.is_some() || s.active {
            return Err(error(-32001, "controller busy"));
        }
        let key = nonce();
        s.lease = Some((key.clone(), Instant::now() + s.lease_duration));
        return Ok(json!({"lease":key}));
    }
    if !s
        .lease
        .as_ref()
        .is_some_and(|(key, _)| params["lease"] == *key)
    {
        return Err(error(-32002, "control lease required"));
    }
    if method == "ctx_e2e/release" {
        s.release();
        return Ok(json!({"epoch":s.epoch}));
    }
    let id = params["job"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 96)
        .ok_or_else(|| error(-32602, "job id required"))?;
    if let Some((key, request, result)) = &s.last {
        if key == id {
            match method {
                "ctx_e2e/submit"
                    if request["actions"] != params["actions"]
                        || request["revision"] != params["revision"] =>
                    return Err(error(-32602, "conflicting retry")),
                "ctx_e2e/status" | "ctx_e2e/submit" =>
                    return Ok(result.clone()),
                "ctx_e2e/trace" =>
                    return s
                        .trace
                        .clone()
                        .ok_or_else(|| error(-32003, "no trace")),
                "ctx_e2e/cancel" => {
                    if s.pending.is_some() {
                        s.pending = None;
                        s.finish(json!({"status":"cancelled"}), None);
                    } else if s.active {
                        s.cancel = true;
                    }
                    return Ok(json!({"cancel_requested":true}));
                },
                _ => {},
            }
        }
    }
    if method != "ctx_e2e/submit" {
        return Err(error(-32602, "unknown job"));
    }
    if s.pending.is_some() || s.active {
        return Err(error(-32001, "job busy"));
    }
    if !params["revision"].is_null()
        && params["revision"]
            != format!("{}:{}:{}", s.scope, s.epoch, s.revision)
    {
        return Err(error(-32602, "stale revision"));
    }
    let actions = &params["actions"];
    if !actions
        .as_array()
        .is_some_and(|v| (1..=64).contains(&v.len()))
    {
        return Err(error(-32602, "expected 1..64 actions"));
    }
    let revision = format!("{}:{}:{}", s.scope, s.epoch, s.revision);
    let query = s.query;
    let snapshot = query(world, &json!("snapshot"))?;
    let mut s = world.resource_mut::<Session>();
    if s.seen.len() >= 1024 || !s.seen.insert(id.into()) {
        return Err(error(-32602, "stale job or lease limit reached"));
    }
    s.baseline = Some((revision, snapshot));
    let ack = json!({"status":"queued","job":id});
    s.pending = Some((id.into(), actions.clone()));
    s.last = Some((
        id.into(),
        json!({"actions":actions,"revision":params["revision"]}),
        ack.clone(),
    ));
    s.trace = None;
    Ok(ack)
}

#[derive(Resource)]
struct Registry(Vec<(&'static str, RemoteMethodSystemId)>);
fn allowed(world: &World) -> bool {
    let r = world.resource::<RemoteMethods>();
    let a = &world.resource::<Registry>().0;
    a.len()==r.methods().len() && a.iter().all(|(name,id)|
        matches!((r.get(name),id),(Some(RemoteMethodSystemId::Instant(x)),RemoteMethodSystemId::Instant(y)) if x==y))
}

pub fn install(
    app: &mut App,
    session: Session,
) {
    let mut plugin = RemotePlugin::default();
    for &method in METHODS {
        plugin = plugin.with_method(
            method,
            move |In(params): In<Option<Value>>, world: &mut World| {
                if !allowed(world) {
                    return Err(error(-32601, "method registry changed"));
                }
                dispatch(world, method, params.unwrap_or(Value::Null))
            },
        );
    }
    app.add_plugins(plugin);
    let all = app.world().resource::<RemoteMethods>();
    let mut only = RemoteMethods::new();
    let mut ids = Vec::new();
    for &method in METHODS {
        let id = *all.get(method).unwrap();
        only.insert(method, id);
        ids.push((method, id));
    }
    app.insert_resource(only)
        .insert_resource(Registry(ids))
        .insert_resource(session);
    assert!(allowed(app.world()));
}
