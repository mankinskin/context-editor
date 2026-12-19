//! Concrete workspace DAG (`B1`/`B2`/`B3`, `T1`..`T10`, `W1`..`W4`, `L1`..`L4`),
//! capability detection, `p0_lockstep_hash` deduplication, `trunk build` caching,
//! and `--scenario` isolated single-scenario execution.

use std::{
    collections::{
        BTreeMap,
        BTreeSet,
    },
    fs,
    path::{
        Path,
        PathBuf,
    },
    process::Command,
    sync::{
        atomic::{
            AtomicUsize,
            Ordering,
        },
        Mutex,
    },
    time::{Duration, Instant},
};

use serde::{
    Deserialize,
    Serialize,
};

use crate::{
    dag::{
        BrowserBackend,
        CacheFlag,
        Capability,
        NodeExecutionResult,
        NodeExecutor,
        NodeFailureKind,
        NodeSpec,
        ResourceRequest,
    },
    fingerprint::{
        compute_build_fingerprint,
        verify_dist_fingerprint,
        write_dist_fingerprint_sidecar,
        ComputedFingerprint,
        FingerprintConfig,
    },
    process::{
        CommandSpec,
        DEFAULT_SIGTERM_GRACE,
        WINDOWS_WRAPPER_SIGTERM_GRACE,
        command_exists,
        run_command_with_watchdog_grace,
    },
    receipt::{
        HARDWARE_GPU_REQUIRED_MARKER,
        HardwareProbeResult,
        LOOPBACK_UNREACHABLE_MARKER,
        ReceiptKeyInputs,
        WIN_TOOLING_REQUIRED_MARKER,
        WSL_WIN_RUNNER_SCRIPT_REL,
        compute_browser_receipt_key,
        compute_dist_content_sha256,
        compute_runner_inputs_sha256_for_backend,
        invalidate_receipt,
        is_receipt_eligible_node,
        lookup_valid_receipt,
        persist_pass_receipt_atomic,
    },
};

pub const ECON_RTS_BOOT_SCRIPT_REL: &str = "apps/econ-rts/e2e/verify-boot.mjs";

pub fn windows_probe_args(script_rel: &str) -> Vec<String> {
    vec![
        WSL_WIN_RUNNER_SCRIPT_REL.to_string(),
        "--mode".to_string(),
        "probe".to_string(),
        "--script".to_string(),
        script_rel.to_string(),
    ]
}

pub fn windows_test_args(
    app: &str,
    script_rel: &str,
    leaf_args: &[String],
) -> Vec<String> {
    let mut args = vec![
        WSL_WIN_RUNNER_SCRIPT_REL.to_string(),
        "--mode".to_string(),
        "test".to_string(),
        "--app".to_string(),
        app.to_string(),
        "--script".to_string(),
        script_rel.to_string(),
        "--".to_string(),
    ];
    args.extend(leaf_args.iter().cloned());
    args
}

pub const VISUAL_BASELINES: [&str; 7] = [
    "sandbox-default-scene",
    "calibration-grid",
    "dynamic-entities",
    "lod-showcase",
    "physics-drop",
    "debug-normals",
    "debug-lod",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LockstepCachePayload {
    pub schema_version: u32,
    pub fingerprint: String,
    pub scenarios: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct CapabilitySet {
    pub available: BTreeSet<Capability>,
    pub reasons: BTreeMap<Capability, String>,
}

impl CapabilitySet {
    pub fn probe(workspace_root: &Path) -> Self {
        let all: BTreeSet<Capability> = [
            Capability::Cargo,
            Capability::Trunk,
            Capability::Wasm32Target,
            Capability::Node,
            Capability::Playwright,
            Capability::WebGpu,
            Capability::Xvfb,
        ]
        .into_iter()
        .collect();
        Self::probe_for(workspace_root, &all)
    }

    /// Probe only the requested capabilities so headless runs (`B1`, `T1`..`T10`)
    /// never invoke Playwright, WebGPU, wasm32 target, or Trunk checks.
    pub fn probe_for(
        workspace_root: &Path,
        required: &BTreeSet<Capability>,
    ) -> Self {
        Self::probe_for_backend(workspace_root, required, BrowserBackend::Local)
    }

    /// Probe only the requested capabilities for the selected browser backend.
    /// On the Windows backend (`wsl-win-runner.mjs`), Linux `@playwright/test` and
    /// `xvfb-run`/`$DISPLAY` are not required — only Linux `node` and the wrapper
    /// script are checked locally, while actual Windows tooling/loopback/GPU checks
    /// run in the upfront Windows wrapper probe.
    pub fn probe_for_backend(
        workspace_root: &Path,
        required: &BTreeSet<Capability>,
        backend: BrowserBackend,
    ) -> Self {
        let mut available = BTreeSet::new();
        let mut reasons = BTreeMap::new();

        if required.contains(&Capability::Cargo) {
            if command_exists("cargo") {
                available.insert(Capability::Cargo);
            } else {
                reasons.insert(Capability::Cargo, "cargo not found on PATH".to_string());
            }
        }

        if required.contains(&Capability::Trunk) {
            if command_exists("trunk") {
                available.insert(Capability::Trunk);
            } else {
                reasons.insert(Capability::Trunk, "trunk not found on PATH".to_string());
            }
        }

        if required.contains(&Capability::Wasm32Target) {
            let wasm_ok = Command::new("rustc")
                .args([
                    "--print",
                    "target-libdir",
                    "--target",
                    "wasm32-unknown-unknown",
                ])
                .output()
                .ok()
                .is_some_and(|o| o.status.success() && !o.stdout.is_empty());
            if wasm_ok {
                available.insert(Capability::Wasm32Target);
            } else {
                reasons.insert(
                    Capability::Wasm32Target,
                    "rustc wasm32-unknown-unknown target stdlib missing".to_string(),
                );
            }
        }

        if required.contains(&Capability::Node) {
            if command_exists("node") {
                available.insert(Capability::Node);
            } else {
                reasons.insert(Capability::Node, "node not found on PATH".to_string());
            }
        }

        if required.contains(&Capability::Playwright)
            || required.contains(&Capability::WebGpu)
        {
            match backend {
                BrowserBackend::Local => {
                    let pw_pkg = workspace_root
                        .join("apps/level-editor/e2e/node_modules/@playwright/test/package.json");
                    if pw_pkg.is_file() {
                        if required.contains(&Capability::Playwright) {
                            available.insert(Capability::Playwright);
                        }
                        if required.contains(&Capability::WebGpu) {
                            available.insert(Capability::WebGpu);
                        }
                    } else {
                        if required.contains(&Capability::Playwright) {
                            reasons.insert(
                                Capability::Playwright,
                                "missing apps/level-editor/e2e/node_modules/@playwright/test/package.json"
                                    .to_string(),
                            );
                        }
                        if required.contains(&Capability::WebGpu) {
                            reasons.insert(
                                Capability::WebGpu,
                                "Playwright/@playwright/test missing for WebGPU launch".to_string(),
                            );
                        }
                    }
                },
                BrowserBackend::Windows => {
                    let wrapper =
                        workspace_root.join(WSL_WIN_RUNNER_SCRIPT_REL);
                    if wrapper.is_file() {
                        if required.contains(&Capability::Playwright) {
                            available.insert(Capability::Playwright);
                        }
                        if required.contains(&Capability::WebGpu) {
                            available.insert(Capability::WebGpu);
                        }
                    } else {
                        if required.contains(&Capability::Playwright) {
                            reasons.insert(
                                Capability::Playwright,
                                format!(
                                    "{WIN_TOOLING_REQUIRED_MARKER}: missing {WSL_WIN_RUNNER_SCRIPT_REL}"
                                ),
                            );
                        }
                        if required.contains(&Capability::WebGpu) {
                            reasons.insert(
                                Capability::WebGpu,
                                format!(
                                    "{WIN_TOOLING_REQUIRED_MARKER}: {WSL_WIN_RUNNER_SCRIPT_REL} missing for Windows WebGPU launch"
                                ),
                            );
                        }
                    }
                },
            }
        }

        if required.contains(&Capability::Xvfb) {
            if backend == BrowserBackend::Windows {
                available.insert(Capability::Xvfb);
            } else if cfg!(target_os = "linux") {
                if command_exists("xvfb-run")
                    || std::env::var_os("DISPLAY").is_some()
                {
                    available.insert(Capability::Xvfb);
                } else {
                    reasons.insert(
                        Capability::Xvfb,
                        "neither xvfb-run nor DISPLAY available on Linux"
                            .to_string(),
                    );
                }
            } else {
                available.insert(Capability::Xvfb);
            }
        }

        Self { available, reasons }
    }

    pub fn missing_for(&self, reqs: &[Capability]) -> Vec<(Capability, String)> {
        reqs.iter()
            .filter(|c| !self.available.contains(c))
            .map(|c| {
                let msg = self
                    .reasons
                    .get(c)
                    .cloned()
                    .unwrap_or_else(|| format!("missing capability {}", c.label()));
                (*c, msg)
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct ScenarioCommand {
    pub canonical_id: &'static str,
    pub aliases: &'static [&'static str],
    pub description: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    pub cwd_rel: &'static str,
    pub required_capabilities: &'static [Capability],
    pub app_target: Option<&'static str>,
}

// Native and browser nodes share an app identity, with separate evidence.
const APP_CHECKS: [(&str, &str, &str, &str); 3] = [
    ("graph-editor", "T8", "B4", "G1"),
    ("turnbased-rpg", "T9", "B5", "R1"),
    ("svo-demo", "T10", "B6", "S1"),
];

pub const ISOLATED_SCENARIOS: &[ScenarioCommand] = &[
    ScenarioCommand {
        canonical_id: "worker_harvest_proof",
        aliases: &[
            "worker_harvest",
            "econ-rts/worker-harvest",
            "econ_rts.worker_harvest",
            "worker_harvest_proof",
        ],
        description: "econ-rts in-process deterministic worker harvest proof (IT-1a)",
        program: "cargo",
        args: &["test", "-p", "econ-rts", "--test", "worker_harvest_proof"],
        cwd_rel: ".",
        required_capabilities: &[Capability::Cargo],
        app_target: Some("econ-rts"),
    },
    ScenarioCommand {
        canonical_id: "valley_pointer_suite",
        aliases: &[
            "valley_pointer_suite",
            "econ_rts.valley_pointer_suite",
            "econ_rts_inproc_pointer_suite",
        ],
        description: "econ-rts in-process Worked Flow A valley pointer suite (IT-1b)",
        program: "cargo",
        args: &["test", "-p", "econ-rts", "--test", "valley_pointer_suite"],
        cwd_rel: ".",
        required_capabilities: &[Capability::Cargo],
        app_target: Some("econ-rts"),
    },
    ScenarioCommand {
        canonical_id: "level_editor_gizmo_undo",
        aliases: &[
            "level_editor_gizmo_undo",
            "level_editor.dynamic_entities_gizmo",
            "level_editor_inproc_gizmo_undo",
        ],
        description: "level-editor in-process Worked Flow B picking, gizmo drag & undo (IT-3)",
        program: "cargo",
        args: &["test", "-p", "level-editor", "--test", "level_editor_gizmo_undo"],
        cwd_rel: ".",
        required_capabilities: &[Capability::Cargo],
        app_target: Some("level-editor"),
    },
    ScenarioCommand {
        canonical_id: "svo-demo/showcase",
        aliases: &[],
        description: "svo-demo in-process interaction",
        program: "cargo",
        args: &["test", "-p", "svo-demo", "--bin", "svo-demo", "interaction::showcase_controls", "--", "--exact"],
        cwd_rel: ".",
        required_capabilities: &[Capability::Cargo],
        app_target: Some("svo-demo"),
    },
    ScenarioCommand {
        canonical_id: "turnbased-rpg/battlefield",
        aliases: &[],
        description: "turnbased-rpg in-process interaction",
        program: "cargo",
        args: &["test", "-p", "turnbased-rpg", "--bin", "turnbased-rpg", "interaction::battlefield_move", "--", "--exact"],
        cwd_rel: ".",
        required_capabilities: &[Capability::Cargo],
        app_target: Some("turnbased-rpg"),
    },
    ScenarioCommand {
        canonical_id: "graph-editor/sample-graph",
        aliases: &[],
        description: "graph-editor in-process interaction",
        program: "cargo",
        args: &["test", "-p", "graph-editor", "--bin", "graph-editor", "interaction::sample_graph", "--", "--exact"],
        cwd_rel: ".",
        required_capabilities: &[Capability::Cargo],
        app_target: Some("graph-editor"),
    },
];

pub fn resolve_isolated_scenario(id: &str) -> Option<&'static ScenarioCommand> {
    let needle = id.trim().to_ascii_lowercase();
    ISOLATED_SCENARIOS.iter().find(|sc| {
        sc.canonical_id.to_ascii_lowercase() == needle
            || sc
                .aliases
                .iter()
                .any(|a| a.to_ascii_lowercase() == needle)
    })
}

pub fn build_workspace_dag_nodes(workspace_root: &Path) -> Vec<NodeSpec> {
    let baselines_dir = workspace_root.join("apps/level-editor/e2e/baselines");
    let mut visual_files = Vec::with_capacity(VISUAL_BASELINES.len() * 2);
    for name in VISUAL_BASELINES {
        visual_files.push(baselines_dir.join(format!("{name}.png")));
        visual_files.push(baselines_dir.join(format!("{name}.json")));
    }

    let mut nodes = vec![
        NodeSpec {
            id: "B1".to_string(),
            aliases: vec!["build_sim_core_bevy".to_string()],
            description: "Compile sim-core tests and p0_lockstep_hash example".to_string(),
            deps: vec![],
            resources: ResourceRequest {
                cpu: 2,
                cargo_build: true,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo],
            opt_in: false,
            headless_rust: true,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "T1".to_string(),
            aliases: vec!["sim_core_bounds_audit".to_string()],
            description: "Run sim-core --features bevy unit & pick bounds tests".to_string(),
            deps: vec!["B1".to_string()],
            resources: ResourceRequest {
                cpu: 2,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo],
            opt_in: false,
            headless_rust: true,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "T2".to_string(),
            aliases: vec!["lockstep_hashes_all".to_string()],
            description: "Compute & cache p0_lockstep_hash --scenario all once per fingerprint".to_string(),
            deps: vec!["B1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo],
            opt_in: false,
            headless_rust: true,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "T3".to_string(),
            aliases: vec![
                "econ_rts_inproc_pointer_suite".to_string(),
                "W7".to_string(),
                "econ_rts_picking_stress".to_string(),
                "econ_rts_orders_cap5".to_string(),
                "valley_pointer_suite".to_string(),
                "econ_rts.valley_pointer_suite".to_string(),
            ],
            description: "Run econ-rts in-process valley_pointer_suite".to_string(),
            deps: vec!["B1".to_string()],
            resources: ResourceRequest {
                cpu: 2,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo],
            opt_in: false,
            headless_rust: true,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "T4".to_string(),
            aliases: vec![
                "econ_rts_worker_harvest".to_string(),
                "worker_harvest".to_string(),
                "worker_harvest_proof".to_string(),
                "econ-rts/worker-harvest".to_string(),
            ],
            description: "Run econ-rts in-process worker_harvest_proof".to_string(),
            deps: vec!["B1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo],
            opt_in: false,
            headless_rust: true,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "T5".to_string(),
            aliases: vec![
                "level_editor_inproc_gizmo_undo".to_string(),
                "level_editor_gizmo_undo".to_string(),
                "level_editor.dynamic_entities_gizmo".to_string(),
            ],
            description: "Run level-editor in-process level_editor_gizmo_undo".to_string(),
            deps: vec!["B1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo],
            opt_in: false,
            headless_rust: true,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "T6".to_string(),
            aliases: vec!["econ_rts_unit_tests".to_string()],
            description: "Run econ-rts library unit tests".to_string(),
            deps: vec!["B1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo],
            opt_in: false,
            headless_rust: true,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "T7".to_string(),
            aliases: vec!["level_editor_unit_tests".to_string()],
            description: "Run level-editor library unit tests".to_string(),
            deps: vec!["B1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo],
            opt_in: false,
            headless_rust: true,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "B2".to_string(),
            aliases: vec!["build_econ_rts_wasm".to_string()],
            description: "Build or verify fingerprinted apps/econ-rts/dist WASM bundle".to_string(),
            deps: vec![],
            resources: ResourceRequest {
                cpu: 2,
                cargo_build: true,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo, Capability::Trunk, Capability::Wasm32Target],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "W1".to_string(),
            aliases: vec!["econ_rts_boot_check".to_string()],
            description: "Verify econ-rts browser boot & runtime build_fingerprint parity".to_string(),
            deps: vec!["B2".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                browser_slot: true,
                webgpu_slot: true,
                ..Default::default()
            },
            required_capabilities: vec![
                Capability::Node,
                Capability::Playwright,
                Capability::WebGpu,
                Capability::Xvfb,
            ],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "W2".to_string(),
            aliases: vec!["econ_rts_legacy_parity".to_string()],
            description: "Run econ-rts Native/WASM lockstep parity".to_string(),
            deps: vec!["W1".to_string(), "T2".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                browser_slot: true,
                webgpu_slot: true,
                ..Default::default()
            },
            required_capabilities: vec![
                Capability::Node,
                Capability::Playwright,
                Capability::WebGpu,
                Capability::Xvfb,
            ],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "W3".to_string(),
            aliases: vec!["econ_rts_picking_smoke".to_string(), "W5".to_string(), "econ_rts_badges_same_frame".to_string()],
            description: "Run econ-rts pointer, order and projected badge smoke".to_string(),
            deps: vec!["W1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                browser_slot: true,
                webgpu_slot: true,
                ..Default::default()
            },
            required_capabilities: vec![
                Capability::Node,
                Capability::Playwright,
                Capability::WebGpu,
                Capability::Xvfb,
            ],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "W4".to_string(),
            aliases: vec!["econ_rts_hud".to_string(), "W6".to_string(), "econ_rts_placement".to_string()],
            description: "Run econ-rts placement feedback, HUD and ledger smoke".to_string(),
            deps: vec!["W1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                browser_slot: true,
                webgpu_slot: true,
                ..Default::default()
            },
            required_capabilities: vec![
                Capability::Node,
                Capability::Playwright,
                Capability::WebGpu,
                Capability::Xvfb,
            ],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "B3".to_string(),
            aliases: vec!["build_level_editor_wasm".to_string()],
            description: "Build or verify fingerprinted apps/level-editor/dist WASM bundle".to_string(),
            deps: vec![],
            resources: ResourceRequest {
                cpu: 2,
                cargo_build: true,
                ..Default::default()
            },
            required_capabilities: vec![Capability::Cargo, Capability::Trunk, Capability::Wasm32Target],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "L1".to_string(),
            aliases: vec!["level_editor_boot".to_string()],
            description: "Run level-editor browser T1 boot, build_fingerprint & zero-error check".to_string(),
            deps: vec!["B3".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                browser_slot: true,
                webgpu_slot: true,
                ..Default::default()
            },
            required_capabilities: vec![
                Capability::Node,
                Capability::Playwright,
                Capability::WebGpu,
                Capability::Xvfb,
            ],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "L2".to_string(),
            aliases: vec!["level_editor_web_gizmo_undo".to_string()],
            description: "Run level-editor browser T2,T7,T8,T9,T10 presets, stamp/undo, dynamic entities, manifest & sim debugger".to_string(),
            deps: vec!["L1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                browser_slot: true,
                webgpu_slot: true,
                ..Default::default()
            },
            required_capabilities: vec![
                Capability::Node,
                Capability::Playwright,
                Capability::WebGpu,
                Capability::Xvfb,
            ],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "L3".to_string(),
            aliases: vec!["level_editor_ui_capture_t5".to_string()],
            description: "Run level-editor browser T3,T4,T5,T6 camera, RMB capture, mode toggle & palette".to_string(),
            deps: vec!["L1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                browser_slot: true,
                webgpu_slot: true,
                ..Default::default()
            },
            required_capabilities: vec![
                Capability::Node,
                Capability::Playwright,
                Capability::WebGpu,
                Capability::Xvfb,
            ],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        },
        NodeSpec {
            id: "L4".to_string(),
            aliases: vec!["level_editor_visual_7".to_string()],
            description: "Run level-editor 7 visual baseline comparisons (fail-closed without --update)".to_string(),
            deps: vec!["L1".to_string()],
            resources: ResourceRequest {
                cpu: 1,
                browser_slot: true,
                webgpu_slot: true,
                ..Default::default()
            },
            required_capabilities: vec![
                Capability::Node,
                Capability::Playwright,
                Capability::WebGpu,
                Capability::Xvfb,
            ],
            opt_in: true,
            headless_rust: false,
            required_baseline_files: visual_files,
        },
    ];
    for (app, rust, build, smoke) in APP_CHECKS {
        nodes.push(NodeSpec {
            id: rust.into(),
            aliases: vec![format!("{app}/interaction")],
            description: format!("Run {app} Rust tests"),
            deps: vec![],
            resources: ResourceRequest { cpu: 1, cargo_build: true, ..Default::default() },
            required_capabilities: vec![Capability::Cargo],
            opt_in: false,
            headless_rust: true,
            required_baseline_files: vec![],
        });
        nodes.push(NodeSpec {
            id: build.into(),
            aliases: vec![format!("{app}/wasm")],
            description: format!("Build or verify {app} WASM"),
            deps: vec![],
            resources: ResourceRequest { cpu: 2, cargo_build: true, ..Default::default() },
            required_capabilities: vec![Capability::Cargo, Capability::Trunk, Capability::Wasm32Target],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        });
        nodes.push(NodeSpec {
            id: smoke.into(),
            aliases: vec![format!("{app}/browser")],
            description: format!("Check {app} browser interaction"),
            deps: vec![build.into()],
            resources: ResourceRequest {
                cpu: 1, browser_slot: true, webgpu_slot: true, ..Default::default()
            },
            required_capabilities: vec![
                Capability::Node, Capability::Playwright, Capability::WebGpu, Capability::Xvfb,
            ],
            opt_in: false,
            headless_rust: false,
            required_baseline_files: vec![],
        });
    }
    nodes
}

/// Default watchdog timeout for `W2` (`econ_rts_legacy_parity`, 3-scenario parity):
/// cold WSL runs were observed at 275.86s (internal scenario step budgets sum >300s), so `W2`
/// defaults to 600s unless `--timeout-secs` is explicitly passed.
pub const W2_DEFAULT_TIMEOUT_SECS: u64 = 600;

#[derive(Clone, Debug)]
pub struct RunnerOptions {
    pub workspace_root: PathBuf,
    pub profile: String,
    pub features: Vec<String>,
    pub target_triple: String,
    pub no_rebuild: bool,
    pub force_rerun: bool,
    pub update_baselines: bool,
    pub timeout: Duration,
    pub timeout_explicit: bool,
    pub browser_backend: BrowserBackend,
    pub hardware_probe: Option<HardwareProbeResult>,
}

pub struct WorkspaceExecutor {
    pub opts: RunnerOptions,
    pub capabilities: CapabilitySet,
    pub fingerprints: Mutex<BTreeMap<(String, String), ComputedFingerprint>>,
    pub lockstep_cache: Mutex<BTreeMap<String, LockstepCachePayload>>,
    pub built_apps: Mutex<BTreeSet<(String, String)>>,
    pub dist_hashes: Mutex<BTreeMap<(String, String), String>>,
    pub runner_hashes: Mutex<BTreeMap<(String, bool, BrowserBackend), String>>,
    pub p0_lockstep_invocations: AtomicUsize,
    pub trunk_build_invocations: AtomicUsize,
}

impl WorkspaceExecutor {
    pub fn new(opts: RunnerOptions, capabilities: CapabilitySet) -> Self {
        Self {
            opts,
            capabilities,
            fingerprints: Mutex::new(BTreeMap::new()),
            lockstep_cache: Mutex::new(BTreeMap::new()),
            built_apps: Mutex::new(BTreeSet::new()),
            dist_hashes: Mutex::new(BTreeMap::new()),
            runner_hashes: Mutex::new(BTreeMap::new()),
            p0_lockstep_invocations: AtomicUsize::new(0),
            trunk_build_invocations: AtomicUsize::new(0),
        }
    }

    pub fn fingerprint_for(&self, target: &str) -> anyhow::Result<ComputedFingerprint> {
        let triple = self.opts.target_triple.clone();
        self.fingerprint_for_triple(target, &triple)
    }

    pub fn fingerprint_for_triple(
        &self,
        target: &str,
        target_triple: &str,
    ) -> anyhow::Result<ComputedFingerprint> {
        let key = (target.to_string(), target_triple.to_string());
        {
            let guard = self.fingerprints.lock().unwrap();
            if let Some(existing) = guard.get(&key) {
                return Ok(existing.clone());
            }
        }
        let cfg = FingerprintConfig::for_target(
            target,
            &self.opts.profile,
            &self.opts.features,
            target_triple,
        );
        let computed = compute_build_fingerprint(&self.opts.workspace_root, &cfg)?;
        let mut guard = self.fingerprints.lock().unwrap();
        if let Some(existing) = guard.get(&key) {
            return Ok(existing.clone());
        }
        guard.insert(key, computed.clone());
        Ok(computed)
    }

    pub fn timeout_for_node(&self, node_id: &str) -> Duration {
        if !self.opts.timeout_explicit {
            match node_id {
                "W2" => return Duration::from_secs(W2_DEFAULT_TIMEOUT_SECS),
                _ => {}
            }
        }
        self.opts.timeout
    }

    pub fn browser_node_env(
        &self,
        node_id: &str,
    ) -> (BTreeMap<String, String>, Option<String>, Duration) {
        let mut env = BTreeMap::new();
        let node_timeout = self.timeout_for_node(node_id);
        let app = if let Some(&(app, ..)) = APP_CHECKS.iter().find(|row| row.3 == node_id) {
            app
        } else if node_id.starts_with('W') {
            "econ-rts"
        } else {
            "level-editor"
        };
        let fp = self
            .fingerprint_for_triple(app, "wasm32-unknown-unknown")
            .ok()
            .map(|f| f.hex);
        if let Some(ref hex) = fp {
            env.insert("CTX_EXPECTED_BUILD_FINGERPRINT".to_string(), hex.clone());
        }
        if node_id == "W2" {
            if let Ok(sim_fp) = self.fingerprint_for("sim-core") {
                let cache_file = self
                    .opts
                    .workspace_root
                    .join("target/xtask-cache/lockstep")
                    .join(format!("{}.json", sim_fp.hex));
                env.insert(
                    "CTX_LOCKSTEP_CACHE_FILE".to_string(),
                    cache_file.display().to_string(),
                );
            }
        }
        (env, fp, node_timeout)
    }

    pub fn fingerprint_map(&self) -> BTreeMap<String, String> {
        self.fingerprints
            .lock()
            .unwrap()
            .iter()
            .map(|((target, triple), v)| (format!("{target}@{triple}"), v.hex.clone()))
            .collect()
    }

    fn exec_command(
        &self,
        program: &str,
        args: &[String],
        cwd: &Path,
        env: BTreeMap<String, String>,
        fp: Option<String>,
        cache_hit: CacheFlag,
    ) -> NodeExecutionResult {
        self.exec_command_with_timeout(
            program,
            args,
            cwd,
            env,
            fp,
            cache_hit,
            self.opts.timeout,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn exec_command_with_timeout(
        &self,
        program: &str,
        args: &[String],
        cwd: &Path,
        env: BTreeMap<String, String>,
        fp: Option<String>,
        cache_hit: CacheFlag,
        timeout: Duration,
    ) -> NodeExecutionResult {
        self.exec_command_with_timeout_grace(
            program,
            args,
            cwd,
            env,
            fp,
            cache_hit,
            timeout,
            DEFAULT_SIGTERM_GRACE,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn exec_command_with_timeout_grace(
        &self,
        program: &str,
        args: &[String],
        cwd: &Path,
        env: BTreeMap<String, String>,
        fp: Option<String>,
        cache_hit: CacheFlag,
        timeout: Duration,
        sigterm_grace: Duration,
    ) -> NodeExecutionResult {
        let spec = CommandSpec {
            program: program.to_string(),
            args: args.to_vec(),
            cwd: cwd.to_path_buf(),
            env,
            timeout,
        };
        match run_command_with_watchdog_grace(&spec, sigterm_grace) {
            Ok(out) if out.interrupted => NodeExecutionResult::fail(
                NodeFailureKind::Fail,
                format!(
                    "interrupted by termination signal running `{program}`"
                ),
                fp,
                out.stdout,
                out.stderr,
            ),
            Ok(out) if out.timed_out => NodeExecutionResult::fail(
                NodeFailureKind::WatchdogTimeout,
                format!(
                    "watchdog timeout after {}ms running `{}`",
                    timeout.as_millis(),
                    program
                ),
                fp,
                out.stdout,
                out.stderr,
            ),
            Ok(out) if out.success() => NodeExecutionResult {
                status: crate::dag::NodeStatus::Pass,
                cache_hit,
                receipt_reused: false,
                receipt_key: None,
                build_fingerprint: fp,
                failure_reason: None,
                stdout: out.stdout,
                stderr: out.stderr,
                failure_kind: None,
            },
            Ok(out) => {
                let combined = format!("{}\n{}", out.stdout, out.stderr);
                let kind = if combined.contains("STALE_FINGERPRINT:") {
                    NodeFailureKind::StaleFingerprint
                } else if combined.contains(WIN_TOOLING_REQUIRED_MARKER)
                    || combined.contains(LOOPBACK_UNREACHABLE_MARKER)
                    || combined.contains(HARDWARE_GPU_REQUIRED_MARKER)
                    || (combined.contains("WebGPU")
                        && combined.contains("unavailable"))
                {
                    NodeFailureKind::Unavailable
                } else {
                    NodeFailureKind::Fail
                };
                NodeExecutionResult::fail(
                    kind,
                    format!(
                        "`{} {}` exited with code {:?}",
                        program,
                        args.join(" "),
                        out.exit_code
                    ),
                    fp,
                    out.stdout,
                    out.stderr,
                )
            }
            Err(err) => NodeExecutionResult::fail(
                NodeFailureKind::Fail,
                err.to_string(),
                fp,
                String::new(),
                String::new(),
            ),
        }
    }

    fn run_b1(&self) -> NodeExecutionResult {
        let fp = match self.fingerprint_for("sim-core") {
            Ok(f) => f,
            Err(e) => {
                return NodeExecutionResult::fail(
                    NodeFailureKind::Fail,
                    e.to_string(),
                    None,
                    String::new(),
                    String::new(),
                );
            }
        };
        let marker = self
            .opts
            .workspace_root
            .join("target/xtask-cache/b1")
            .join(format!("{}.ok", fp.hex));
        if marker.is_file() {
            return NodeExecutionResult::pass(
                CacheFlag::Warm,
                Some(fp.hex.clone()),
                format!("B1 warm cache hit (target/xtask-cache/b1/{}.ok)", fp.hex),
            );
        }

        let mut env = BTreeMap::new();
        env.insert("CTX_BUILD_FINGERPRINT".to_string(), fp.hex.clone());
        let args: Vec<String> = [
            "test",
            "--no-run",
            "-p",
            "sim-core",
            "--features",
            "bevy",
            "--example",
            "p0_lockstep_hash",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let res = self.exec_command(
            "cargo",
            &args,
            &self.opts.workspace_root,
            env,
            Some(fp.hex.clone()),
            CacheFlag::Cold,
        );
        if res.status == crate::dag::NodeStatus::Pass {
            if let Some(parent) = marker.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&marker, format!("{}\n", fp.hex));
        }
        res
    }

    fn run_t2_lockstep(&self) -> NodeExecutionResult {
        let fp = match self.fingerprint_for("sim-core") {
            Ok(f) => f,
            Err(e) => {
                return NodeExecutionResult::fail(
                    NodeFailureKind::Fail,
                    e.to_string(),
                    None,
                    String::new(),
                    String::new(),
                );
            }
        };

        // 1. Check in-memory run deduplication cache first.
        {
            let guard = self.lockstep_cache.lock().unwrap();
            if let Some(payload) = guard.get(&fp.hex) {
                return NodeExecutionResult::pass(
                    CacheFlag::Warm,
                    Some(fp.hex.clone()),
                    serde_json::to_string_pretty(payload).unwrap_or_default(),
                );
            }
        }

        // 2. Check immutable disk cache per fingerprint.
        let cache_file = self
            .opts
            .workspace_root
            .join("target/xtask-cache/lockstep")
            .join(format!("{}.json", fp.hex));
        if cache_file.is_file() {
            if let Ok(raw) = fs::read_to_string(&cache_file) {
                if let Ok(payload) = serde_json::from_str::<LockstepCachePayload>(&raw) {
                    if Self::is_valid_lockstep_payload(&payload, &fp.hex) {
                        self.lockstep_cache
                            .lock()
                            .unwrap()
                            .insert(fp.hex.clone(), payload);
                        return NodeExecutionResult::pass(
                            CacheFlag::Warm,
                            Some(fp.hex),
                            raw,
                        );
                    }
                }
            }
        }

        // 3. Invoke p0_lockstep_hash --scenario all once.
        self.p0_lockstep_invocations.fetch_add(1, Ordering::SeqCst);
        let args: Vec<String> = [
            "run",
            "--quiet",
            "-p",
            "sim-core",
            "--example",
            "p0_lockstep_hash",
            "--",
            "--scenario",
            "all",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let res = self.exec_command(
            "cargo",
            &args,
            &self.opts.workspace_root,
            BTreeMap::new(),
            Some(fp.hex.clone()),
            CacheFlag::Cold,
        );
        if res.status != crate::dag::NodeStatus::Pass {
            return res;
        }

        let mut scenarios = BTreeMap::new();
        for line in res.stdout.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with('{') {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                if let (Some(sc), Some(hash)) = (
                    val.get("scenario").and_then(|v| v.as_str()),
                    val.get("state_hash").and_then(|v| v.as_str()),
                ) {
                    let ticks = match sc {
                        "p0_canonical_lockstep" => 180,
                        "01_bootstrap_loop" => 1000,
                        "02_depletion_and_farming" => 4000,
                        _ => continue,
                    };
                    if val["ticks"].as_u64() == Some(ticks) {
                        scenarios.insert(sc.to_string(), hash.to_string());
                    }
                }
            }
        }
        if !Self::valid_hashes(&scenarios) {
            return NodeExecutionResult::fail(
                NodeFailureKind::Fail,
                format!(
                    "p0_lockstep_hash --scenario all returned invalid ticks or hashes: {:?}",
                    scenarios
                ),
                Some(fp.hex),
                res.stdout,
                res.stderr,
            );
        }

        let payload = LockstepCachePayload {
            schema_version: 2,
            fingerprint: fp.hex.clone(),
            scenarios,
        };
        let write_cache = || -> anyhow::Result<()> {
            if let Some(parent) = cache_file.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&cache_file, serde_json::to_vec_pretty(&payload)?)?;
            Ok(())
        };
        if let Err(err) = write_cache() {
            return NodeExecutionResult::fail(
                NodeFailureKind::Fail,
                format!("Cannot persist T2 hashes for browser parity: {err}"),
                Some(fp.hex),
                res.stdout,
                res.stderr,
            );
        }
        self.lockstep_cache
            .lock()
            .unwrap()
            .insert(fp.hex.clone(), payload);
        res
    }

    fn run_wasm_build(&self, app: &str) -> NodeExecutionResult {
        let app_dir = self.opts.workspace_root.join("apps").join(app);
        let fp = match self.fingerprint_for_triple(app, "wasm32-unknown-unknown") {
            Ok(f) => f,
            Err(e) => {
                return NodeExecutionResult::fail(
                    NodeFailureKind::Fail,
                    e.to_string(),
                    None,
                    String::new(),
                    String::new(),
                );
            }
        };

        if verify_dist_fingerprint(&app_dir, &fp).is_ok() {
            return NodeExecutionResult::pass(
                CacheFlag::Warm,
                Some(fp.hex),
                format!("dist/.build-fingerprint.json matched for {app}"),
            );
        }

        if self.opts.no_rebuild {
            let err = verify_dist_fingerprint(&app_dir, &fp).unwrap_err();
            return NodeExecutionResult::fail(
                NodeFailureKind::StaleFingerprint,
                err.to_string(),
                Some(fp.hex),
                String::new(),
                String::new(),
            );
        }

        // Prevent duplicate trunk build within the same invocation.
        {
            let mut built = self.built_apps.lock().unwrap();
            if !built.insert((app.to_string(), fp.hex.clone())) {
                return NodeExecutionResult::pass(
                    CacheFlag::Warm,
                    Some(fp.hex),
                    format!("deduplicated trunk build for {app}"),
                );
            }
        }

        self.trunk_build_invocations.fetch_add(1, Ordering::SeqCst);
        let mut args = vec!["build".to_string()];
        if self.opts.profile == "release" {
            args.push("--release".to_string());
        }
        let mut env = BTreeMap::new();
        env.insert("CTX_BUILD_FINGERPRINT".to_string(), fp.hex.clone());
        // Trunk parses NO_COLOR as a boolean, while terminals often export "1".
        if std::env::var("NO_COLOR").as_deref() == Ok("1") {
            env.insert("NO_COLOR".to_string(), "true".to_string());
        }
        let res = self.exec_command(
            "trunk",
            &args,
            &app_dir,
            env,
            Some(fp.hex.clone()),
            CacheFlag::Cold,
        );
        if res.status == crate::dag::NodeStatus::Pass {
            if let Err(e) = write_dist_fingerprint_sidecar(&app_dir, app, &fp) {
                return NodeExecutionResult::fail(
                    NodeFailureKind::Fail,
                    format!("failed to write dist/.build-fingerprint.json: {e}"),
                    Some(fp.hex),
                    res.stdout,
                    res.stderr,
                );
            }
            self.dist_hashes
                .lock()
                .unwrap()
                .retain(|(a, _), _| a != app);
        }
        res
    }

    fn dist_hash_for(&self, app: &str, fp_hex: &str) -> anyhow::Result<String> {
        let key = (app.to_string(), fp_hex.to_string());
        if let Some(existing) = self.dist_hashes.lock().unwrap().get(&key) {
            return Ok(existing.clone());
        }
        let app_dir = self.opts.workspace_root.join("apps").join(app);
        let computed = compute_dist_content_sha256(&app_dir)?;
        let mut guard = self.dist_hashes.lock().unwrap();
        Ok(guard.entry(key).or_insert(computed).clone())
    }

    fn runner_hash_for(
        &self,
        app: &str,
        allow_missing_app_e2e: bool,
        backend: BrowserBackend,
    ) -> anyhow::Result<String> {
        let key = (app.to_string(), allow_missing_app_e2e, backend);
        if let Some(existing) = self.runner_hashes.lock().unwrap().get(&key) {
            return Ok(existing.clone());
        }
        let computed = compute_runner_inputs_sha256_for_backend(
            &self.opts.workspace_root,
            app,
            allow_missing_app_e2e,
            backend,
        )?;
        let mut guard = self.runner_hashes.lock().unwrap();
        Ok(guard.entry(key).or_insert(computed).clone())
    }

    // V2 writers check native tick counts before caching. Require all three
    // canonical identities and reject unrelated or malformed cache entries.
    fn valid_hashes(scenarios: &BTreeMap<String, String>) -> bool {
        scenarios.len() == 3
            && scenarios.get("p0_canonical_lockstep").map(String::as_str) == Some("0x94119e1ba1ce9a8d")
            && ["01_bootstrap_loop", "02_depletion_and_farming"].iter().all(|key| {
                scenarios.get(*key).is_some_and(|s| {
                    s.len() == 18 && s.starts_with("0x") && s[2..].bytes().all(|b| b.is_ascii_hexdigit())
                })
            })
    }

    pub(crate) fn is_valid_lockstep_payload(payload: &LockstepCachePayload, expected_fp: &str) -> bool {
        payload.schema_version == 2
            && payload.fingerprint == expected_fp
            && Self::valid_hashes(&payload.scenarios)
    }

    fn load_w2_lockstep_evidence(&self) -> Option<(String, LockstepCachePayload)> {
        let sim_fp = self.fingerprint_for("sim-core").ok()?;
        {
            let guard = self.lockstep_cache.lock().unwrap();
            if let Some(payload) = guard
                .get(&sim_fp.hex)
                .filter(|p| Self::is_valid_lockstep_payload(p, &sim_fp.hex))
            {
                return Some((sim_fp.hex, payload.clone()));
            }
        }
        let cache_file = self
            .opts
            .workspace_root
            .join("target/xtask-cache/lockstep")
            .join(format!("{}.json", sim_fp.hex));
        let raw = fs::read_to_string(&cache_file).ok()?;
        let payload: LockstepCachePayload = serde_json::from_str(&raw).ok()?;
        if Self::is_valid_lockstep_payload(&payload, &sim_fp.hex) {
            self.lockstep_cache
                .lock()
                .unwrap()
                .insert(sim_fp.hex.clone(), payload.clone());
            Some((sim_fp.hex, payload))
        } else {
            None
        }
    }

    fn run_browser_node(
        &self,
        node_id: &str,
        app: &str,
        leaf_script: &str,
        leaf_args: Vec<String>,
    ) -> NodeExecutionResult {
        // 1. Fail closed if the fresh hardware GPU probe did not succeed in this run.
        let Some(ref probe) = self.opts.hardware_probe else {
            return NodeExecutionResult::fail(
                NodeFailureKind::Unavailable,
                format!(
                    "HARDWARE_GPU_REQUIRED: hardware GPU probe did not succeed before browser node '{node_id}'"
                ),
                None,
                String::new(),
                String::new(),
            );
        };

        // 2. Preserve build/dist staleness checks BEFORE any receipt lookup or launch.
        let app_dir = self.opts.workspace_root.join("apps").join(app);
        let fp = match self.fingerprint_for_triple(app, "wasm32-unknown-unknown") {
            Ok(f) => f,
            Err(e) => {
                return NodeExecutionResult::fail(
                    NodeFailureKind::Fail,
                    e.to_string(),
                    None,
                    String::new(),
                    String::new(),
                );
            }
        };

        if let Err(e) = verify_dist_fingerprint(&app_dir, &fp) {
            return NodeExecutionResult::fail(
                NodeFailureKind::StaleFingerprint,
                e.to_string(),
                Some(fp.hex),
                String::new(),
                String::new(),
            );
        }

        let (args, sigterm_grace) = match self.opts.browser_backend {
            BrowserBackend::Local => {
                let mut local_args = Vec::with_capacity(1 + leaf_args.len());
                local_args.push(leaf_script.to_string());
                local_args.extend(leaf_args);
                (local_args, DEFAULT_SIGTERM_GRACE)
            },
            BrowserBackend::Windows => (
                windows_test_args(app, leaf_script, &leaf_args),
                WINDOWS_WRAPPER_SIGTERM_GRACE,
            ),
        };

        let (env, _, node_timeout) = self.browser_node_env(node_id);
        let receipts_allowed =
            is_receipt_eligible_node(node_id) && !self.opts.update_baselines;

        if !receipts_allowed {
            return self.exec_command_with_timeout_grace(
                "node",
                &args,
                &self.opts.workspace_root,
                env,
                Some(fp.hex),
                CacheFlag::None,
                node_timeout,
                sigterm_grace,
            );
        }

        // 3. Compute versioned fail-closed receipt key (reusing per-invocation dist & runner digests).
        let w2_evidence = if node_id == "W2" {
            self.load_w2_lockstep_evidence()
        } else {
            None
        };
        let computed_key =
            self.dist_hash_for(app, &fp.hex).and_then(|dist_sha| {
                let runner_sha = self.runner_hash_for(
                    app,
                    false,
                    self.opts.browser_backend,
                )?;
                let w2_ref = w2_evidence
                    .as_ref()
                    .map(|(fp_hex, payload)| (fp_hex.as_str(), payload));
                compute_browser_receipt_key(&ReceiptKeyInputs {
                    node_id,
                    app,
                    browser_backend: self.opts.browser_backend,
                    program: "node",
                    args: &args,
                    inline_script: None,
                    profile: &self.opts.profile,
                    features: &self.opts.features,
                    host_target_triple: &self.opts.target_triple,
                    node_timeout_ms: node_timeout.as_millis() as u64,
                    build_fingerprint: &fp.hex,
                    dist_content_sha256: &dist_sha,
                    runner_inputs_sha256: &runner_sha,
                    node_env: &env,
                    probe,
                    w2_lockstep_evidence: w2_ref,
                })
            });

        // 4. Check for a verified receipt hit unless `--force-rerun` is set.
        if !self.opts.force_rerun {
            if let Ok(ref key) = computed_key {
                if let Some(hit) =
                    lookup_valid_receipt(&self.opts.workspace_root, key)
                {
                    return NodeExecutionResult::pass_receipt_reused(
                        Some(fp.hex),
                        hit.receipt_key.clone(),
                        format!(
                            "RECEIPT_REUSED node={} key={} passed_at={} original_duration_ms={}",
                            node_id,
                            hit.receipt_key,
                            hit.passed_at_epoch_secs,
                            hit.original_duration_ms
                        ),
                    );
                }
            }
        }

        // 5. Invalidate any prior/stale/corrupt/forced receipt BEFORE fresh live execution.
        invalidate_receipt(&self.opts.workspace_root, node_id);

        let live_start = Instant::now();
        let res = self.exec_command_with_timeout_grace(
            "node",
            &args,
            &self.opts.workspace_root,
            env,
            Some(fp.hex),
            CacheFlag::Cold,
            node_timeout,
            sigterm_grace,
        );
        let live_dur_ms = live_start.elapsed().as_millis() as u64;

        // 6. Persist atomically IMMEDIATELY on PASS only (never on fail/timeout/unavailable).
        if res.status == crate::dag::NodeStatus::Pass {
            if let Ok(ref key) = computed_key {
                let _ = persist_pass_receipt_atomic(
                    &self.opts.workspace_root,
                    key,
                    live_dur_ms,
                );
            }
        }
        res
    }

    fn run_econ_rts_boot_check(&self) -> NodeExecutionResult {
        self.run_browser_node(
            "W1",
            "econ-rts",
            ECON_RTS_BOOT_SCRIPT_REL,
            vec![],
        )
    }
}

impl NodeExecutor for WorkspaceExecutor {
    fn execute(&self, node: &NodeSpec) -> NodeExecutionResult {
        // 1. Check required capabilities — never report UNAVAILABLE as PASS.
        let missing = self.capabilities.missing_for(&node.required_capabilities);
        if !missing.is_empty() {
            let msg = missing
                .iter()
                .map(|(c, r)| format!("{}: {r}", c.label()))
                .collect::<Vec<_>>()
                .join("; ");
            return NodeExecutionResult::fail(
                NodeFailureKind::Unavailable,
                format!("missing required capability: {msg}"),
                None,
                String::new(),
                String::new(),
            );
        }

        let env = BTreeMap::new();
        let cargo_args = |args: &[&str]| -> Vec<String> {
            args.iter().map(|s| s.to_string()).collect()
        };

        for (app, rust, build, smoke) in APP_CHECKS {
            if node.id == rust {
                return self.exec_command(
                    "cargo",
                    &cargo_args(&["test", "-p", app]),
                    &self.opts.workspace_root,
                    env,
                    self.fingerprint_for(app).ok().map(|f| f.hex),
                    CacheFlag::None,
                );
            }
            if node.id == build {
                return self.run_wasm_build(app);
            }
            if node.id == smoke {
                return self.run_browser_node(
                    smoke, app, "apps/level-editor/e2e/verify-app-smoke.mjs", vec![app.into()],
                );
            }
        }
        match node.id.as_str() {
            "B1" => self.run_b1(),
            "T1" => {
                let fp = self.fingerprint_for("sim-core").ok().map(|f| f.hex);
                self.exec_command(
                    "cargo",
                    &cargo_args(&["test", "-p", "sim-core", "--features", "bevy"]),
                    &self.opts.workspace_root,
                    env,
                    fp,
                    CacheFlag::None,
                )
            }
            "T2" => self.run_t2_lockstep(),
            "T3" => {
                let fp = self.fingerprint_for("econ-rts").ok().map(|f| f.hex);
                self.exec_command(
                    "cargo",
                    &cargo_args(&["test", "-p", "econ-rts", "--test", "valley_pointer_suite"]),
                    &self.opts.workspace_root,
                    env,
                    fp,
                    CacheFlag::None,
                )
            }
            "T4" => {
                let fp = self.fingerprint_for("econ-rts").ok().map(|f| f.hex);
                self.exec_command(
                    "cargo",
                    &cargo_args(&["test", "-p", "econ-rts", "--test", "worker_harvest_proof"]),
                    &self.opts.workspace_root,
                    env,
                    fp,
                    CacheFlag::None,
                )
            }
            "T5" => {
                let fp = self.fingerprint_for("level-editor").ok().map(|f| f.hex);
                self.exec_command(
                    "cargo",
                    &cargo_args(&["test", "-p", "level-editor", "--test", "level_editor_gizmo_undo"]),
                    &self.opts.workspace_root,
                    env,
                    fp,
                    CacheFlag::None,
                )
            }
            "T6" => {
                let fp = self.fingerprint_for("econ-rts").ok().map(|f| f.hex);
                self.exec_command(
                    "cargo",
                    &cargo_args(&["test", "-p", "econ-rts", "--lib"]),
                    &self.opts.workspace_root,
                    env,
                    fp,
                    CacheFlag::None,
                )
            }
            "T7" => {
                let fp = self.fingerprint_for("level-editor").ok().map(|f| f.hex);
                self.exec_command(
                    "cargo",
                    &cargo_args(&["test", "-p", "level-editor", "--lib"]),
                    &self.opts.workspace_root,
                    env,
                    fp,
                    CacheFlag::None,
                )
            }
            "B2" => self.run_wasm_build("econ-rts"),
            "W1" => self.run_econ_rts_boot_check(),
            "W2" | "W3" | "W4" => {
                let mode = match node.id.as_str() {
                    "W2" => "--parity",
                    "W3" => "--smoke",
                    _ => "--hud",
                };
                self.run_browser_node(
                    &node.id, "econ-rts", ECON_RTS_BOOT_SCRIPT_REL, vec![mode.to_string()],
                )
            },
            "B3" => self.run_wasm_build("level-editor"),
            "L1" | "L2" | "L3" => {
                let only = match node.id.as_str() {
                    "L1" => "T1",
                    "L2" => "T2,T7,T8,T9,T10",
                    "L3" => "T3,T4,T5,T6",
                    _ => "T1",
                };
                let leaf_args = vec!["--only".to_string(), only.to_string()];
                self.run_browser_node(
                    &node.id,
                    "level-editor",
                    "apps/level-editor/e2e/verify-behavioral.mjs",
                    leaf_args,
                )
            },
            "L4" => {
                let mut leaf_args = Vec::new();
                if self.opts.update_baselines {
                    leaf_args.push("--update".to_string());
                }
                self.run_browser_node(
                    "L4",
                    "level-editor",
                    "apps/level-editor/e2e/verify-visual-baseline.mjs",
                    leaf_args,
                )
            },
            other => NodeExecutionResult::fail(
                NodeFailureKind::Fail,
                format!("no executor handler registered for node '{other}'"),
                None,
                String::new(),
                String::new(),
            ),
        }
    }
}

#[cfg(test)]
mod lockstep_tests {
    use super::*;

    #[test]
    fn parity_requires_validated_native_fixtures() {
        let mut payload = LockstepCachePayload {
            schema_version: 2,
            fingerprint: "native".into(),
            scenarios: BTreeMap::from([
                ("p0_canonical_lockstep".into(), "0x94119e1ba1ce9a8d".into()),
                ("01_bootstrap_loop".into(), "0x1111111111111111".into()),
                ("02_depletion_and_farming".into(), "0x2222222222222222".into()),
            ]),
        };
        let valid = |p: &LockstepCachePayload| WorkspaceExecutor::is_valid_lockstep_payload(p, "native");
        assert!(valid(&payload));
        payload.schema_version = 1;
        assert!(!valid(&payload));
        payload.schema_version = 2;
        for key in payload.scenarios.keys().cloned().collect::<Vec<_>>() {
            let hash = payload.scenarios.remove(&key).unwrap();
            assert!(!valid(&payload));
            payload.scenarios.insert(key.clone(), "invalid".into());
            assert!(!valid(&payload));
            payload.scenarios.insert(key, hash);
        }
        payload.scenarios.insert("p0_canonical_lockstep".into(), "0x0000000000000000".into());
        assert!(!valid(&payload));
    }
}
