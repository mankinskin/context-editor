//! Agent-facing stdio adapter. Only registered scenarios and named browser
//! leaves can be executed. All child output stays outside the MCP stream.
mod native;
use kernel_test_support::TraceRecord;
use rmcp::{
    handler::server::{
        router::tool::ToolRouter,
        wrapper::Parameters,
    },
    model::{
        CallToolResult,
        ServerCapabilities,
        ServerConfig,
    },
    schemars,
    service::RequestContext,
    tool,
    tool_handler,
    tool_router,
    ErrorData,
    RoleServer,
    ServerHandler,
    ServiceExt,
};
use serde::Deserialize;
use serde_json::{
    json,
    Value,
};
use std::{
    env,
    fs,
    path::{
        Path,
        PathBuf,
    },
    process::Stdio,
    time::{
        Duration,
        SystemTime,
        UNIX_EPOCH,
    },
};
use tokio::process::Command;
use xtask::workspace_dag::{
    build_workspace_dag_nodes,
    resolve_isolated_scenario,
    ISOLATED_SCENARIOS,
};

const VERSION: u32 = 1;
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_owned()
}

fn catalog() -> Value {
    let scenarios: Vec<_> = ISOLATED_SCENARIOS
        .iter()
        .map(|s| {
            json!({
                "id": s.canonical_id,
                "aliases": s.aliases,
                "app": s.app_target,
                "description": s.description,
                "trace": s.canonical_id == "worker_harvest_proof"
            })
        })
        .collect();
    let browser: Vec<_> = build_workspace_dag_nodes(&root())
        .into_iter()
        .filter(|n| n.is_browser_execution() && !n.opt_in)
        .map(|n| json!({"id":n.id,"description":n.description}))
        .collect();
    json!({"version":VERSION,"scenarios":scenarios,"browser":browser,"native_attach":true,"native_fixtures":native::fixtures()})
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Run {
    version: u32,
    /// Registered Rust scenario or browser node ID.
    id: String,
}

impl Run {
    fn resolve(&self) -> Result<(&'static str, String), ErrorData> {
        if self.version != VERSION {
            return Err(ErrorData::invalid_params(
                "unsupported contract version",
                None,
            ));
        }
        if let Some(sc) = resolve_isolated_scenario(&self.id) {
            return Ok(("--scenario", sc.canonical_id.into()));
        }
        if build_workspace_dag_nodes(&root())
            .iter()
            .any(|n| n.is_browser_execution() && !n.opt_in && n.id == self.id)
        {
            return Ok(("--filter", self.id.clone()));
        }
        Err(ErrorData::invalid_params(
            "unknown or unavailable check",
            None,
        ))
    }
}

fn internal(e: impl std::fmt::Display) -> ErrorData {
    ErrorData::internal_error(e.to_string(), None)
}

async fn execute(
    req: Run,
    cancel: impl std::future::Future<Output = ()>,
) -> Result<Value, ErrorData> {
    let (flag, id) = req.resolve()?;
    let run_id = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(internal)?
            .as_nanos()
    );
    let dir = root().join("target/interaction-runs").join(&run_id);
    fs::create_dir_all(dir.parent().unwrap()).map_err(internal)?;
    fs::create_dir(&dir).map_err(internal)?;
    let mut cmd = Command::new(env::current_exe().map_err(internal)?);
    cmd.current_dir(root())
        .args(["worker", flag, &id, "--report-dir"])
        .arg(&dir)
        .stdin(Stdio::null())
        .stdout(fs::File::create(dir.join("runner.log")).map_err(internal)?)
        .stderr(fs::File::create(dir.join("errors.log")).map_err(internal)?)
        .kill_on_drop(true);
    let trace_path = dir.join("trace.json");
    if id == "worker_harvest_proof" {
        cmd.env("CTX_WORKER_TRACE", &trace_path);
    }
    let mut child = cmd.spawn().map_err(internal)?;
    let status = tokio::select! {
        result=child.wait()=>Ok(result.map_err(internal)?),
        _=cancel=>Err("cancelled"),
        _=tokio::time::sleep(Duration::from_secs(600))=>Err("timeout"),
    };
    let mut result =
        json!({"version":VERSION,"id":id,"run":run_id,"artifacts":dir});
    match status {
        Ok(exit) => {
            let raw = fs::read(dir.join("results.json")).map_err(internal)?;
            let report: Value =
                serde_json::from_slice(&raw).map_err(internal)?;
            if exit.code().is_none()
                || exit.code().map(i64::from) != report["exit_code"].as_i64()
            {
                return Err(internal(
                    "xtask report disagrees with process exit",
                ));
            }
            result["exit_code"] = report["exit_code"].clone();
            result["nodes"] = Value::Array(
                report["nodes"]
                    .as_array()
                    .ok_or_else(|| internal("missing nodes"))?
                    .iter()
                    .filter(|n| n["status"] != "SKIPPED")
                    .cloned()
                    .collect(),
            );
            if id == "worker_harvest_proof" && exit.success() {
                let trace = TraceRecord::from_json_str(
                    &fs::read_to_string(trace_path).map_err(internal)?,
                )
                .map_err(internal)?;
                if trace.schema_version != TraceRecord::SCHEMA_VERSION
                    || trace.steps.is_empty()
                {
                    return Err(internal("invalid trace"));
                }
                result["trace"] = json!(trace);
            }
        },
        Err(reason) => {
            // xtask forwards termination to its owned process groups.
            #[cfg(unix)]
            if let Some(pid) = child.id() {
                let _ = Command::new("kill")
                    .args(["-TERM", &pid.to_string()])
                    .stdout(Stdio::null())
                    .status()
                    .await;
            }
            #[cfg(not(unix))]
            child.start_kill().map_err(internal)?;
            if tokio::time::timeout(Duration::from_secs(6), child.wait())
                .await
                .is_err()
            {
                child.kill().await.map_err(internal)?;
            }
            result["status"] = json!(reason);
        },
    }
    fs::write(
        dir.join("outcome.json"),
        serde_json::to_vec(&result).map_err(internal)?,
    )
    .map_err(internal)?;
    Ok(result)
}

#[derive(Clone)]
struct Server {
    tool_router: ToolRouter<Self>,
    native: std::sync::Arc<tokio::sync::Mutex<Option<native::Session>>>,
}
#[tool_router]
impl Server {
    #[tool(
        description = "Launch or attach a discovered fixture, inspect snapshot or kernel state, submit declared actions with a job ID, then status, cancel, trace, reset or stop. Worker harvest also supports replay."
    )]
    async fn native_session(
        &self,
        Parameters(req): Parameters<native::CommandArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let mut session = self.native.lock().await;
        native::handle(&mut session, req)
            .await
            .map(CallToolResult::structured)
    }

    #[tool(
        description = "Discover interaction checks, capability limits and contract version."
    )]
    fn discover(&self) -> CallToolResult {
        CallToolResult::structured(catalog())
    }

    #[tool(
        description = "Run one registered interaction check. Returns independent node diagnostics and a trace where supported."
    )]
    async fn test_run(
        &self,
        Parameters(req): Parameters<Run>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = execute(req, ctx.ct.cancelled()).await?;
        Ok(if result["exit_code"] == 0 {
            CallToolResult::structured(result)
        } else {
            CallToolResult::structured_error(result)
        })
    }
}
#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(
                "Call discover for version and available check IDs.",
            )
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [mode] if mode == "list" => println!("{}", catalog()),
        [mode, id] if mode == "run" => {
            let out = execute(
                Run {
                    version: VERSION,
                    id: id.clone(),
                },
                std::future::pending(),
            )
            .await?;
            println!("{out}");
            std::process::exit(out["exit_code"].as_i64().unwrap_or(1) as i32);
        },
        [mode, flag, id, opt, path]
            if mode == "worker" && opt == "--report-dir" =>
        {
            let req = Run {
                version: VERSION,
                id: id.clone(),
            };
            let (expected, canonical) = req.resolve()?;
            if flag != expected || id != &canonical {
                return Err("invalid worker request".into());
            }
            xtask::process::install_signal_handlers();
            let code = xtask::cli::run_from_args([
                "xtask", "test", flag, id, opt, path,
            ]);
            std::process::exit(code.as_i32());
        },
        [] => {
            let server = Server {
                tool_router: Server::tool_router(),
                native: Default::default(),
            };
            server
                .serve(rmcp::transport::stdio())
                .await?
                .waiting()
                .await?;
        },
        _ =>
            return Err(
                "expected list, run <id>, or no arguments for MCP stdio".into(),
            ),
    }
    Ok(())
}
