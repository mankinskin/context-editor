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
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use xtask::{
    dag::{
        execute_dag,
        BrowserBackend,
        CacheFlag,
        Capability,
        DagGraph,
        ExitCode,
        NodeExecutionResult,
        NodeExecutor,
        NodeFailureKind,
        NodeSpec,
        NodeStatus,
        ResourceBudget,
        ResourceRequest,
    },
    fingerprint::{
        compute_build_fingerprint,
        verify_dist_fingerprint,
        write_dist_fingerprint_sidecar,
        FingerprintConfig,
    },
    isolation::build_five_orderings,
    process::{
        run_command_with_watchdog,
        CommandSpec,
    },
    report::write_reports,
    sha256::sha256_hex,
    workspace_dag::{
        build_workspace_dag_nodes,
        resolve_isolated_scenario,
    },
};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "xtask_test_{prefix}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .expect("git command");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn sha256_matches_nist_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn fingerprint_invalidates_on_unstaged_staged_untracked_deleted_and_env_and_ignores_outputs() {
    let tmp = TempDir::new("fp");
    let root = &tmp.path;

    fs::create_dir_all(root.join("crates/sim-core/src")).unwrap();
    fs::create_dir_all(root.join("apps/econ-rts/src")).unwrap();
    fs::create_dir_all(root.join("apps/econ-rts/dist")).unwrap();
    fs::create_dir_all(root.join("target/debug")).unwrap();
    fs::write(root.join(".gitignore"), "target/\napps/*/dist/\n*.actual.png\n").unwrap();
    fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/sim-core\", \"apps/econ-rts\"]\n").unwrap();
    fs::write(root.join("Cargo.lock"), "# lock\n").unwrap();
    fs::write(root.join("crates/sim-core/src/lib.rs"), "pub fn tick() -> u64 { 1 }\n").unwrap();
    fs::write(root.join("apps/econ-rts/src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(root.join("apps/econ-rts/Trunk.toml"), "[serve]\nport = 8094\n").unwrap();
    fs::write(root.join("apps/econ-rts/index.html"), "<html></html>\n").unwrap();

    git(root, &["init"]);
    git(root, &["config", "user.email", "test@example.com"]);
    git(root, &["config", "user.name", "Test"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "init"]);

    let cfg = FingerprintConfig {
        target: "econ-rts".to_string(),
        profile: "dev".to_string(),
        features: vec![],
        target_triple: "wasm32-unknown-unknown".to_string(),
        rustc_version: "rustc 1.99.0-test".to_string(),
        env_vars: BTreeMap::new(),
    };

    let fp_clean = compute_build_fingerprint(root, &cfg).unwrap();

    // 1. Generated output noise in target/ and apps/*/dist/ and *.actual.png MUST NOT change fingerprint.
    fs::write(root.join("target/debug/junk.bin"), vec![1, 2, 3, 4]).unwrap();
    fs::write(root.join("apps/econ-rts/dist/index.html"), "old bundle").unwrap();
    fs::write(root.join("apps/econ-rts/frame.actual.png"), "png").unwrap();
    let fp_after_noise = compute_build_fingerprint(root, &cfg).unwrap();
    assert_eq!(
        fp_clean.hex, fp_after_noise.hex,
        "generated output noise in target/ and dist/ must be excluded"
    );

    // 2. Unstaged edit to tracked crate source MUST invalidate immediately.
    fs::write(root.join("crates/sim-core/src/lib.rs"), "pub fn tick() -> u64 { 2 }\n").unwrap();
    let fp_unstaged = compute_build_fingerprint(root, &cfg).unwrap();
    assert_ne!(fp_clean.hex, fp_unstaged.hex, "unstaged edit must invalidate fingerprint");

    // 3. Staged edit (git add) with further change MUST invalidate immediately.
    git(root, &["add", "crates/sim-core/src/lib.rs"]);
    let fp_staged = compute_build_fingerprint(root, &cfg).unwrap();
    assert_eq!(fp_unstaged.hex, fp_staged.hex, "staging same content preserves working-tree hash");
    fs::write(root.join("crates/sim-core/src/lib.rs"), "pub fn tick() -> u64 { 3 }\n").unwrap();
    let fp_unstaged_on_staged = compute_build_fingerprint(root, &cfg).unwrap();
    assert_ne!(fp_staged.hex, fp_unstaged_on_staged.hex, "unstaged edit over staged file must invalidate");

    // 4. Untracked non-ignored source file MUST invalidate immediately.
    fs::write(root.join("apps/econ-rts/src/extra_helper.rs"), "pub const X: u32 = 42;\n").unwrap();
    let fp_untracked = compute_build_fingerprint(root, &cfg).unwrap();
    assert_ne!(fp_unstaged_on_staged.hex, fp_untracked.hex, "untracked non-ignored source file must invalidate");

    // 5. Deleted tracked file MUST invalidate immediately.
    fs::remove_file(root.join("apps/econ-rts/index.html")).unwrap();
    let fp_deleted = compute_build_fingerprint(root, &cfg).unwrap();
    assert_ne!(fp_untracked.hex, fp_deleted.hex, "deleted tracked file must invalidate");

    // 6. Env flag / config change MUST invalidate immediately.
    let mut cfg_env = cfg.clone();
    cfg_env
        .env_vars
        .insert("RUSTFLAGS".to_string(), "-C target-feature=+simd128".to_string());
    let fp_env = compute_build_fingerprint(root, &cfg_env).unwrap();
    assert_ne!(fp_deleted.hex, fp_env.hex, "RUSTFLAGS change must invalidate");

    // 7. Sidecar verification: matching passes, mismatching fails (maps to exit 4).
    let app_dir = root.join("apps/econ-rts");
    write_dist_fingerprint_sidecar(&app_dir, "econ-rts", &fp_deleted).unwrap();
    assert!(verify_dist_fingerprint(&app_dir, &fp_deleted).is_ok());
    assert!(verify_dist_fingerprint(&app_dir, &fp_env).is_err());
}

fn test_node(id: &str, deps: &[&str]) -> NodeSpec {
    NodeSpec {
        id: id.to_string(),
        aliases: vec![],
        description: id.to_string(),
        deps: deps.iter().map(|s| (*s).to_string()).collect(),
        resources: ResourceRequest::default(),
        required_capabilities: vec![],
        opt_in: false,
        headless_rust: true,
        required_baseline_files: vec![],
    }
}

#[test]
fn dag_static_validation_rejects_cycles_duplicates_unknown_deps_and_missing_baselines() {
    // Cycle
    let err_cycle =
        DagGraph::validate_and_build(vec![test_node("A", &["B"]), test_node("B", &["A"])])
            .unwrap_err();
    assert!(err_cycle.to_string().contains("cycle"));

    // Duplicate ID
    let err_dup =
        DagGraph::validate_and_build(vec![test_node("A", &[]), test_node("A", &[])]).unwrap_err();
    assert!(err_dup.to_string().contains("duplicate"));

    // Unknown dep
    let err_dep = DagGraph::validate_and_build(vec![test_node("A", &["NOPE"])]).unwrap_err();
    assert!(err_dep.to_string().contains("unknown prerequisite"));

    // Missing visual baseline without --update
    let tmp = TempDir::new("baselines");
    let missing_png = tmp.path.join("missing.png");
    let mut vis_node = test_node("L4", &[]);
    vis_node.required_baseline_files = vec![missing_png];
    let graph = DagGraph::validate_and_build(vec![vis_node]).unwrap();
    let sel: BTreeSet<String> = ["L4".to_string()].into_iter().collect();
    assert!(graph.validate_selected_baselines(&sel, false).is_err());
    assert!(graph.validate_selected_baselines(&sel, true).is_ok());
}

#[test]
fn filter_computes_exact_transitive_prerequisite_closure() {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let graph = DagGraph::validate_and_build(build_workspace_dag_nodes(workspace_root)).unwrap();

    let w4_closure = graph
        .select_closure(&["W4".to_string()], false, false)
        .unwrap();
    let expected_w4: BTreeSet<String> = ["B2", "W1", "W4"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(w4_closure, expected_w4);

    let l4_closure = graph
        .select_closure(&["level_editor_visual_7".to_string()], false, false)
        .unwrap();
    let expected_l4: BTreeSet<String> = ["B3", "L1", "L4"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(l4_closure, expected_l4);

    assert!(graph
        .select_closure(&["does_not_exist".to_string()], false, false)
        .is_err());
}

struct MockExecutor {
    behavior: Mutex<BTreeMap<String, NodeExecutionResult>>,
    executed: Mutex<Vec<String>>,
}

impl NodeExecutor for MockExecutor {
    fn execute(&self, node: &NodeSpec) -> NodeExecutionResult {
        self.executed.lock().unwrap().push(node.id.clone());
        self.behavior
            .lock()
            .unwrap()
            .get(&node.id)
            .cloned()
            .unwrap_or_else(|| NodeExecutionResult::pass(CacheFlag::None, None, "ok".to_string()))
    }
}

#[test]
fn failure_short_circuits_dependents_as_blocked_while_independent_branch_passes() {
    let graph = DagGraph::validate_and_build(vec![
        test_node("A_root", &[]),
        test_node("A_mid", &["A_root"]),
        test_node("A_leaf", &["A_mid"]),
        test_node("B_root", &[]),
        test_node("B_leaf", &["B_root"]),
    ])
    .unwrap();

    let mut behavior = BTreeMap::new();
    behavior.insert(
        "A_root".to_string(),
        NodeExecutionResult::fail(
            NodeFailureKind::Fail,
            "boom".to_string(),
            None,
            "out".to_string(),
            "err".to_string(),
        ),
    );
    let exec = Arc::new(MockExecutor {
        behavior: Mutex::new(behavior),
        executed: Mutex::new(Vec::new()),
    });
    let selected: BTreeSet<String> = graph.nodes.iter().map(|n| n.id.clone()).collect();
    let summary = execute_dag(&graph, &selected, ResourceBudget::with_cpus(4), exec.clone(), None);

    assert_eq!(summary.exit_code, ExitCode::TestFailed);
    let status_of = |id: &str| summary.reports.iter().find(|r| r.id == id).unwrap();
    assert_eq!(status_of("A_root").status, NodeStatus::Fail);
    assert_eq!(status_of("A_mid").status, NodeStatus::Blocked);
    assert_eq!(status_of("A_mid").root_cause_node_id.as_deref(), Some("A_root"));
    assert_eq!(status_of("A_leaf").status, NodeStatus::Blocked);
    assert_eq!(status_of("A_leaf").root_cause_node_id.as_deref(), Some("A_root"));
    assert_eq!(status_of("B_root").status, NodeStatus::Pass);
    assert_eq!(status_of("B_leaf").status, NodeStatus::Pass);

    // Ensure A_mid and A_leaf were never executed.
    let ran = exec.executed.lock().unwrap();
    assert!(!ran.contains(&"A_mid".to_string()));
    assert!(!ran.contains(&"A_leaf".to_string()));
}

#[test]
fn unavailable_stale_and_timeout_map_to_exit_codes_3_4_5() {
    let node = |id: &str| NodeSpec {
        id: id.to_string(),
        aliases: vec![],
        description: id.to_string(),
        deps: vec![],
        resources: ResourceRequest::default(),
        required_capabilities: vec![Capability::WebGpu],
        opt_in: false,
        headless_rust: false,
        required_baseline_files: vec![],
    };

    let graph = DagGraph::validate_and_build(vec![node("N1")]).unwrap();
    let selected: BTreeSet<String> = ["N1".to_string()].into_iter().collect();

    // Unavailable -> Exit 3
    let mut b3 = BTreeMap::new();
    b3.insert(
        "N1".to_string(),
        NodeExecutionResult::fail(
            NodeFailureKind::Unavailable,
            "missing webgpu".to_string(),
            None,
            String::new(),
            String::new(),
        ),
    );
    let s3 = execute_dag(
        &graph,
        &selected,
        ResourceBudget::with_cpus(1),
        Arc::new(MockExecutor {
            behavior: Mutex::new(b3),
            executed: Mutex::new(vec![]),
        }),
        None,
    );
    assert_eq!(s3.exit_code, ExitCode::CapabilityUnavailable);
    assert_eq!(s3.exit_code.as_i32(), 3);

    // StaleFingerprint -> Exit 4
    let mut b4 = BTreeMap::new();
    b4.insert(
        "N1".to_string(),
        NodeExecutionResult::fail(
            NodeFailureKind::StaleFingerprint,
            "stale dist".to_string(),
            None,
            String::new(),
            String::new(),
        ),
    );
    let s4 = execute_dag(
        &graph,
        &selected,
        ResourceBudget::with_cpus(1),
        Arc::new(MockExecutor {
            behavior: Mutex::new(b4),
            executed: Mutex::new(vec![]),
        }),
        None,
    );
    assert_eq!(s4.exit_code, ExitCode::StaleFingerprint);
    assert_eq!(s4.exit_code.as_i32(), 4);

    // Real watchdog timeout on `sleep 5` -> Exit 5
    struct TimeoutExec {
        cwd: PathBuf,
    }
    impl NodeExecutor for TimeoutExec {
        fn execute(&self, _node: &NodeSpec) -> NodeExecutionResult {
            let out = run_command_with_watchdog(&CommandSpec {
                program: "sleep".to_string(),
                args: vec!["5".to_string()],
                cwd: self.cwd.clone(),
                env: BTreeMap::new(),
                timeout: Duration::from_millis(100),
            })
            .unwrap();
            assert!(out.timed_out, "sleep 5 must trigger 100ms watchdog");
            assert!(out.duration < Duration::from_secs(2), "watchdog must kill promptly");
            NodeExecutionResult::fail(
                NodeFailureKind::WatchdogTimeout,
                "timed out".to_string(),
                None,
                out.stdout,
                out.stderr,
            )
        }
    }
    let s5 = execute_dag(
        &graph,
        &selected,
        ResourceBudget::with_cpus(1),
        Arc::new(TimeoutExec {
            cwd: std::env::temp_dir(),
        }),
        None,
    );
    assert_eq!(s5.exit_code, ExitCode::WatchdogTimeout);
    assert_eq!(s5.exit_code.as_i32(), 5);
}

#[test]
fn reports_json_and_junit_xml_are_valid_and_isolation_seeds_match_contract() {
    let tmp = TempDir::new("reports");
    let graph =
        DagGraph::validate_and_build(vec![test_node("B1", &[]), test_node("T1", &["B1"])]).unwrap();
    let selected: BTreeSet<String> = ["B1", "T1"].into_iter().map(String::from).collect();
    let exec = Arc::new(MockExecutor {
        behavior: Mutex::new(BTreeMap::new()),
        executed: Mutex::new(vec![]),
    });
    let summary = execute_dag(&graph, &selected, ResourceBudget::with_cpus(2), exec, None);
    let mut fps = BTreeMap::new();
    fps.insert("sim-core".to_string(), "abc123".to_string());
    write_reports(&tmp.path, &summary, fps, 1, 0, None).unwrap();

    let json_text = fs::read_to_string(tmp.path.join("results.json")).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    assert_eq!(parsed["exit_code"], 0);
    assert_eq!(parsed["p0_lockstep_invocations"], 1);
    assert_eq!(parsed["nodes"].as_array().unwrap().len(), 2);

    let xml_text = fs::read_to_string(tmp.path.join("junit.xml")).unwrap();
    assert!(xml_text.contains("<testsuites"));
    assert!(xml_text.contains("name=\"B1\""));
    assert!(xml_text.contains("name=\"T1\""));

    // Verify 5 deterministic orderings & scenario aliases
    let orderings = build_five_orderings(&["worker_harvest_proof", "valley_pointer_suite", "level_editor_gizmo_undo"]);
    assert_eq!(orderings.len(), 5);
    assert_eq!(orderings[0].1, "forward");
    assert_eq!(orderings[1].1, "reverse");
    assert_eq!(orderings[2].1, "0xA11CE");
    assert_eq!(orderings[3].1, "0xB0B0");
    assert_eq!(orderings[4].1, "0xCAFE");

    assert!(resolve_isolated_scenario("worker_harvest").is_some());
    assert!(resolve_isolated_scenario("econ-rts/worker-harvest").is_some());
    assert!(resolve_isolated_scenario("valley_pointer_suite").is_some());
    assert!(resolve_isolated_scenario("econ_rts.valley_pointer_suite").is_some());
    assert!(resolve_isolated_scenario("level_editor_gizmo_undo").is_some());
    assert!(resolve_isolated_scenario("level_editor.dynamic_entities_gizmo").is_some());
}

#[test]
fn visual_baseline_script_fails_closed_without_update_when_baseline_missing() {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let tmp = TempDir::new("vis_fail_closed");
    let e2e_dir = tmp.path.join("apps/level-editor/e2e");
    let lib_dir = e2e_dir.join("lib");
    let baselines_dir = e2e_dir.join("baselines");
    let gpu_policy_dir = tmp.path.join("crates/ui-shell/src");
    fs::create_dir_all(&lib_dir).unwrap();
    fs::create_dir_all(&baselines_dir).unwrap();
    fs::create_dir_all(&gpu_policy_dir).unwrap();

    fs::copy(
        workspace_root.join("apps/level-editor/e2e/verify-visual-baseline.mjs"),
        e2e_dir.join("verify-visual-baseline.mjs"),
    )
    .unwrap();
    for entry in
        fs::read_dir(workspace_root.join("apps/level-editor/e2e/lib")).unwrap()
    {
        let entry = entry.unwrap();
        if entry.path().is_file() {
            fs::copy(entry.path(), lib_dir.join(entry.file_name())).unwrap();
        }
    }
    let gpu_policy_src = workspace_root.join("crates/ui-shell/src/gpu-policy.mjs");
    if gpu_policy_src.is_file() {
        fs::copy(gpu_policy_src, gpu_policy_dir.join("gpu-policy.mjs")).unwrap();
    }

    let out = Command::new("node")
        .arg(e2e_dir.join("verify-visual-baseline.mjs"))
        .arg("--scenario")
        .arg("sandbox-default-scene")
        .output()
        .expect("run node verify-visual-baseline.mjs");

    assert_eq!(
        out.status.code(),
        Some(2),
        "missing baseline without --update must exit 2 before launching browser; stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !baselines_dir.join("sandbox-default-scene.png").exists(),
        "must never silently create missing baseline without --update"
    );
}

#[test]
fn cli_exits_2_on_invalid_filter_and_4_on_stale_dist_without_rebuild() {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let exe = env!("CARGO_BIN_EXE_xtask");

    let bad_filter = Command::new(exe)
        .current_dir(workspace_root)
        .args(["test", "--filter", "NONEXISTENT_NODE"])
        .output()
        .unwrap();
    assert_eq!(bad_filter.status.code(), Some(2));

    let bad_scenario = Command::new(exe)
        .current_dir(workspace_root)
        .args(["test", "--scenario", "unknown_scenario"])
        .output()
        .unwrap();
    assert_eq!(bad_scenario.status.code(), Some(2));

    // Verify fingerprint --verify exits 4 when dist/.build-fingerprint.json is missing or stale in a temp workspace
    let tmp = TempDir::new("stale_cli");
    let app_dist = tmp.path.join("apps/econ-rts/dist");
    fs::create_dir_all(&app_dist).unwrap();
    fs::write(tmp.path.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();
    fs::write(app_dist.join("index.html"), "<html></html>").unwrap();

    let stale_fp_cli = Command::new(exe)
        .current_dir(&tmp.path)
        .args(["fingerprint", "--target-app", "econ-rts", "--verify"])
        .output()
        .unwrap();
    assert_eq!(stale_fp_cli.status.code(), Some(4));

    let stale_check = Command::new(exe)
        .current_dir(&tmp.path)
        .args(["test", "--filter", "B2", "--no-rebuild", "--report-dir"])
        .arg(tmp.path.join("reports"))
        .output()
        .unwrap();
    assert_eq!(stale_check.status.code(), Some(4));
}

#[test]
fn workspace_executor_fingerprints_keyed_by_target_and_triple_never_alias() {
    use xtask::workspace_dag::{
        CapabilitySet,
        RunnerOptions,
        WorkspaceExecutor,
    };

    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let host_triple = "x86_64-unknown-linux-gnu";
    let wasm_triple = "wasm32-unknown-unknown";

    let exec = WorkspaceExecutor::new(
        RunnerOptions {
            workspace_root: workspace_root.to_path_buf(),
            profile: "dev".to_string(),
            features: vec![],
            target_triple: host_triple.to_string(),
            no_rebuild: true,
            force_rerun: false,
            update_baselines: false,
            timeout: Duration::from_secs(30),
            timeout_explicit: false,
            browser_backend: BrowserBackend::Local,
            hardware_probe: None,
        },
        CapabilitySet::probe(workspace_root),
    );

    for target in ["econ-rts", "level-editor"] {
        let host_fp = exec.fingerprint_for(target).unwrap();
        let wasm_fp = exec.fingerprint_for_triple(target, wasm_triple).unwrap();
        assert_ne!(
            host_fp.hex, wasm_fp.hex,
            "{target} host and wasm32 fingerprints must differ"
        );
        // Re-reading host must not have been overwritten by wasm32!
        let host_fp_again = exec.fingerprint_for(target).unwrap();
        assert_eq!(
            host_fp.hex, host_fp_again.hex,
            "{target} host fingerprint must not be overwritten by wasm32 entry"
        );
    }

    let fp_map = exec.fingerprint_map();
    assert_eq!(fp_map.len(), 4);
    assert!(fp_map.contains_key(&format!("econ-rts@{host_triple}")));
    assert!(fp_map.contains_key(&format!("econ-rts@{wasm_triple}")));
    assert!(fp_map.contains_key(&format!("level-editor@{host_triple}")));
    assert!(fp_map.contains_key(&format!("level-editor@{wasm_triple}")));
}

#[test]
fn headless_scenario_no_rebuild_does_not_require_browser_dist() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new("headless_scenario_no_rebuild");
    let root = &tmp.path;
    let app_dir = root.join("apps/econ-rts");
    let bin_dir = root.join("bin");
    fs::create_dir_all(app_dir.join("src")).unwrap();
    fs::create_dir_all(&bin_dir).unwrap();

    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"apps/econ-rts\"]\n",
    )
    .unwrap();
    fs::write(root.join("Cargo.lock"), "# lock\n").unwrap();
    fs::write(app_dir.join("src/main.rs"), "fn main() {}\n").unwrap();

    // Stub `cargo` so `--scenario worker_harvest` exercises CLI `--no-rebuild` without touching workspace cargo.
    let stub_cargo = bin_dir.join("cargo");
    fs::write(
        &stub_cargo,
        "#!/bin/sh\necho 'test result: ok. 1 passed; 0 failed; 0 ignored'\nexit 0\n",
    )
    .unwrap();
    let mut perms = fs::metadata(&stub_cargo).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&stub_cargo, perms).unwrap();

    let orig_path = std::env::var("PATH").unwrap_or_default();
    let path_with_stub = format!("{}:{}", bin_dir.display(), orig_path);
    let exe = env!("CARGO_BIN_EXE_xtask");

    let host_cfg = FingerprintConfig::for_target("econ-rts", "dev", &[], "host");
    let wasm_cfg =
        FingerprintConfig::for_target("econ-rts", "dev", &[], "wasm32-unknown-unknown");
    let host_fp = compute_build_fingerprint(root, &host_cfg).unwrap();
    let wasm_fp = compute_build_fingerprint(root, &wasm_cfg).unwrap();
    assert_ne!(host_fp.hex, wasm_fp.hex);

    // 1. With NO apps/econ-rts/dist/ at all, headless host `--scenario worker_harvest --no-rebuild` MUST PASS (exit 0).
    let report_no_dist = root.join("reports_no_dist");
    let out_no_dist = Command::new(exe)
        .current_dir(root)
        .env("PATH", &path_with_stub)
        .args([
            "test",
            "--scenario",
            "worker_harvest",
            "--no-rebuild",
            "--report-dir",
        ])
        .arg(&report_no_dist)
        .output()
        .unwrap();
    assert_eq!(
        out_no_dist.status.code(),
        Some(0),
        "headless host scenario --no-rebuild must not require browser dist/; stdout={}, stderr={}",
        String::from_utf8_lossy(&out_no_dist.stdout),
        String::from_utf8_lossy(&out_no_dist.stderr)
    );
    let no_dist_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(report_no_dist.join("results.json")).unwrap())
            .unwrap();
    assert_eq!(no_dist_json["exit_code"], 0);
    assert_eq!(no_dist_json["build_fingerprints"]["econ-rts@host"], host_fp.hex);
    assert!(
        no_dist_json["build_fingerprints"]
            .get("econ-rts@wasm32-unknown-unknown")
            .is_none(),
        "headless host scenario should not compute browser wasm32 fingerprint"
    );

    // 2. Even with a stale/host-triple sidecar in apps/econ-rts/dist/, headless host scenario still passes,
    //    while browser WASM dist verification (`--filter B2 --no-rebuild`) still fails closed with exit 4 + triple mismatch hint.
    let dist_dir = app_dir.join("dist");
    fs::create_dir_all(&dist_dir).unwrap();
    fs::write(dist_dir.join("index.html"), "<html></html>\n").unwrap();
    write_dist_fingerprint_sidecar(&app_dir, "econ-rts", &host_fp).unwrap();

    let report_stale_dist = root.join("reports_stale_dist");
    let out_headless_with_stale = Command::new(exe)
        .current_dir(root)
        .env("PATH", &path_with_stub)
        .args([
            "test",
            "--scenario",
            "worker_harvest",
            "--no-rebuild",
            "--report-dir",
        ])
        .arg(&report_stale_dist)
        .output()
        .unwrap();
    assert_eq!(out_headless_with_stale.status.code(), Some(0));

    let err_msg = verify_dist_fingerprint(&app_dir, &wasm_fp)
        .unwrap_err()
        .to_string();
    assert!(
        err_msg.contains("triple mismatch"),
        "expected triple mismatch diagnostic, got: {err_msg}"
    );
    let out_b2_stale = Command::new(exe)
        .current_dir(root)
        .args([
            "test",
            "--filter",
            "B2",
            "--no-rebuild",
            "--report-dir",
        ])
        .arg(root.join("reports_b2_stale"))
        .output()
        .unwrap();
    assert_eq!(out_b2_stale.status.code(), Some(4));
}

#[test]
fn timing_deltas_require_explicit_compare_results_and_match_honestly() {
    use xtask::{
        dag::{DagRunSummary, NodeReport},
        report::{load_comparison_baseline, write_reports_with_comparison},
    };

    let tmp = TempDir::new("timing_deltas");
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let hist_path = workspace_root
        .join("tools/xtask/baselines/pre-migration-level-editor-t1-t10.json");
    let hist_loaded = load_comparison_baseline(&hist_path).unwrap();

    let mk_report = |id: &str, status: NodeStatus, dur_ms: u64, cache: CacheFlag, s: Option<u64>, f: Option<u64>| NodeReport {
        id: id.to_string(),
        aliases: vec![],
        description: id.to_string(),
        deps: vec![],
        status,
        duration_ms: dur_ms,
        cache_hit: cache,
        receipt_reused: false,
        receipt_key: None,
        build_fingerprint: None,
        root_cause_node_id: None,
        failure_reason: None,
        stdout_tail: String::new(),
        stderr_tail: String::new(),
        diagnostic_bundle_path: None,
        started_ms: s,
        finished_ms: f,
        failure_kind: None,
    };

    // 1. Without explicit `--compare-results`, even a full passing [B3, L1, L2, L3] run emits ZERO timing_deltas
    //    (no hardcoded historical baseline or auto-comparison inside the executable).
    let le_no_cmp_dir = tmp.path.join("level_editor_no_cmp");
    let le_summary = DagRunSummary {
        exit_code: ExitCode::AllPassed,
        total_duration: Duration::from_millis(60_000),
        reports: vec![
            mk_report("B3", NodeStatus::Pass, 10_000, CacheFlag::Cold, Some(0), Some(10_000)),
            mk_report("L1", NodeStatus::Pass, 5_000, CacheFlag::None, Some(10_000), Some(15_000)),
            mk_report("W1", NodeStatus::Pass, 4_000, CacheFlag::None, Some(15_000), Some(19_000)),
            mk_report("L2", NodeStatus::Pass, 21_000, CacheFlag::None, Some(19_000), Some(40_000)),
            mk_report("L3", NodeStatus::Pass, 20_000, CacheFlag::None, Some(40_000), Some(60_000)),
        ],
    };
    let deltas_none =
        write_reports_with_comparison(&le_no_cmp_dir, &le_summary, BTreeMap::new(), 0, 1, None, None)
            .unwrap();
    assert!(
        deltas_none.is_empty(),
        "must not emit any timing_deltas when --compare-results is not provided"
    );

    // 2. Cold econ-rts [B2, W1, W4] baseline written to prior_dir/results.json
    let prior_dir = tmp.path.join("prior");
    let prior_summary = DagRunSummary {
        exit_code: ExitCode::AllPassed,
        total_duration: Duration::from_millis(20_000),
        reports: vec![
            mk_report("B2", NodeStatus::Pass, 15_000, CacheFlag::Cold, Some(0), Some(15_000)),
            mk_report("W1", NodeStatus::Pass, 2_000, CacheFlag::None, Some(15_000), Some(17_000)),
            mk_report("W4", NodeStatus::Pass, 3_000, CacheFlag::None, Some(17_000), Some(20_000)),
            mk_report("L1", NodeStatus::Skipped, 0, CacheFlag::None, None, None),
        ],
    };
    write_reports(&prior_dir, &prior_summary, BTreeMap::new(), 0, 1, None).unwrap();
    let prior_path = prior_dir.join("results.json");
    let prior_loaded = load_comparison_baseline(&prior_path).unwrap();

    // 3. Warm econ-rts [B2, W1, W4]: exact like-scope comparison -> comparable=true, NO fabricated econ baseline.
    let warm_dir = tmp.path.join("warm");
    let warm_summary = DagRunSummary {
        exit_code: ExitCode::AllPassed,
        total_duration: Duration::from_millis(5_200),
        reports: vec![
            mk_report("B2", NodeStatus::Pass, 5, CacheFlag::Warm, Some(0), Some(5)),
            mk_report("W1", NodeStatus::Pass, 2_100, CacheFlag::None, Some(5), Some(2_105)),
            mk_report("W4", NodeStatus::Pass, 3_095, CacheFlag::None, Some(2_105), Some(5_200)),
            mk_report("L1", NodeStatus::Skipped, 0, CacheFlag::None, None, None),
        ],
    };
    let deltas_same = write_reports_with_comparison(
        &warm_dir,
        &warm_summary,
        BTreeMap::new(),
        0,
        0,
        None,
        Some((&prior_path, &prior_loaded)),
    )
    .unwrap();
    assert_eq!(deltas_same.len(), 1, "must emit exactly one comparison entry");
    assert!(deltas_same[0].comparable);
    assert_eq!(deltas_same[0].current_wall_ms, Some(5_200));
    assert_eq!(deltas_same[0].baseline_wall_ms, Some(20_000));
    assert_eq!(deltas_same[0].delta_ms, Some(-14_800));
    assert_eq!(deltas_same[0].node_deltas.len(), 3);
    assert_eq!(deltas_same[0].node_deltas[0].id, "B2");
    assert_eq!(deltas_same[0].node_deltas[0].delta_ms, -14_995);
    assert_eq!(deltas_same[0].node_deltas[0].baseline_cache_hit, CacheFlag::Cold);
    assert_eq!(deltas_same[0].node_deltas[0].current_cache_hit, CacheFlag::Warm);

    // 4. Mismatched scope [B2, W1, W3] vs prior [B2, W1, W4]: comparable=false, whole-run delta=None, shared PASS nodes only.
    let mismatch_dir = tmp.path.join("mismatch");
    let mismatch_summary = DagRunSummary {
        exit_code: ExitCode::AllPassed,
        total_duration: Duration::from_millis(4_000),
        reports: vec![
            mk_report("B2", NodeStatus::Pass, 5, CacheFlag::Warm, Some(0), Some(5)),
            mk_report("W1", NodeStatus::Pass, 1_995, CacheFlag::None, Some(5), Some(2_000)),
            mk_report("W3", NodeStatus::Pass, 2_000, CacheFlag::None, Some(2_000), Some(4_000)),
        ],
    };
    let deltas_mismatch = write_reports_with_comparison(
        &mismatch_dir,
        &mismatch_summary,
        BTreeMap::new(),
        0,
        0,
        None,
        Some((&prior_path, &prior_loaded)),
    )
    .unwrap();
    assert_eq!(deltas_mismatch.len(), 1);
    assert!(!deltas_mismatch[0].comparable);
    assert_eq!(deltas_mismatch[0].current_wall_ms, None);
    assert_eq!(deltas_mismatch[0].baseline_wall_ms, None);
    assert_eq!(deltas_mismatch[0].delta_ms, None);
    assert_eq!(deltas_mismatch[0].node_deltas.len(), 2); // B2, W1 only

    // 5. Explicit historical comparator (`pre-migration-level-editor-t1-t10.json`) against full passing L1..L3:
    //    measures ONLY {L1, L2, L3} wall-clock (excluding B3 and interleaved W1).
    let le_hist_dir = tmp.path.join("level_editor_hist");
    let deltas_le = write_reports_with_comparison(
        &le_hist_dir,
        &le_summary,
        BTreeMap::new(),
        0,
        1,
        None,
        Some((&hist_path, &hist_loaded)),
    )
    .unwrap();
    assert_eq!(deltas_le.len(), 1);
    assert_eq!(
        deltas_le[0].baseline_source,
        "it3_qa_record:level-editor-T1-T10-prebuilt-dist"
    );
    assert_eq!(deltas_le[0].scope, "level-editor:T1-T10(L1,L2,L3)");
    assert!(deltas_le[0].comparable);
    // 5_000 + 21_000 + 20_000 = 46_000ms (excludes B3=10s and interleaved W1=4s)
    assert_eq!(deltas_le[0].current_wall_ms, Some(46_000));
    assert_eq!(deltas_le[0].baseline_wall_ms, Some(67_300));
    assert_eq!(deltas_le[0].delta_ms, Some(-21_300));
    assert!(deltas_le[0].node_deltas.is_empty());

    // 6. Explicit historical comparator against partial/failed L1..L3 or econ-rts-only MUST be non-comparable (no extrapolation).
    let le_partial_dir = tmp.path.join("level_editor_partial");
    let le_partial = DagRunSummary {
        exit_code: ExitCode::TestFailed,
        total_duration: Duration::from_millis(6_000),
        reports: vec![
            mk_report("B3", NodeStatus::Pass, 1_000, CacheFlag::Warm, Some(0), Some(1_000)),
            mk_report("L1", NodeStatus::Pass, 4_000, CacheFlag::None, Some(1_000), Some(5_000)),
            mk_report("L2", NodeStatus::Fail, 1_000, CacheFlag::None, Some(5_000), Some(6_000)),
            mk_report("L3", NodeStatus::Blocked, 0, CacheFlag::None, None, None),
        ],
    };
    let deltas_partial = write_reports_with_comparison(
        &le_partial_dir,
        &le_partial,
        BTreeMap::new(),
        0,
        0,
        None,
        Some((&hist_path, &hist_loaded)),
    )
    .unwrap();
    assert_eq!(deltas_partial.len(), 1);
    assert!(!deltas_partial[0].comparable);
    assert_eq!(deltas_partial[0].current_wall_ms, None);
    assert_eq!(deltas_partial[0].baseline_wall_ms, None);
    assert_eq!(deltas_partial[0].delta_ms, None);
    assert!(deltas_partial[0]
        .reason
        .as_deref()
        .unwrap_or("")
        .contains("L2,L3"));

    let econ_vs_hist_dir = tmp.path.join("econ_vs_hist");
    let deltas_econ_hist = write_reports_with_comparison(
        &econ_vs_hist_dir,
        &warm_summary,
        BTreeMap::new(),
        0,
        0,
        None,
        Some((&hist_path, &hist_loaded)),
    )
    .unwrap();
    assert_eq!(deltas_econ_hist.len(), 1);
    assert!(!deltas_econ_hist[0].comparable);
    assert_eq!(deltas_econ_hist[0].delta_ms, None);

    // 7. CLI `--compare-results` rejects missing prior file with exit 2, and no `--baseline-results` alias exists.
    let exe = env!("CARGO_BIN_EXE_xtask");
    let bad_cmp = Command::new(exe)
        .current_dir(workspace_root)
        .args([
            "test",
            "--headless-only",
            "--compare-results",
            &tmp.path.join("does_not_exist.json").to_string_lossy(),
        ])
        .output()
        .unwrap();
    assert_eq!(bad_cmp.status.code(), Some(2));

    let removed_alias = Command::new(exe)
        .current_dir(workspace_root)
        .args([
            "test",
            "--headless-only",
            "--baseline-results",
            &prior_path.to_string_lossy(),
        ])
        .output()
        .unwrap();
    assert_eq!(removed_alias.status.code(), Some(2));
}

#[test]
fn w2_and_w7_timeouts_default_to_600s_with_explicit_cli_override_and_minimal_env() {
    use clap::parser::ValueSource;
    use xtask::{
        cli::build_cli,
        workspace_dag::{
            CapabilitySet, RunnerOptions, WorkspaceExecutor, W2_DEFAULT_TIMEOUT_SECS,
            W7_DEFAULT_TIMEOUT_SECS,
        },
    };

    assert_eq!(
        W2_DEFAULT_TIMEOUT_SECS, 600,
        "W2 default timeout must safely exceed observed 275.86s cold WSL runtime"
    );
    assert_eq!(
        W7_DEFAULT_TIMEOUT_SECS, 600,
        "W7 default timeout must accommodate 100 cases at ~4-8fps on WSL"
    );

    // Verify CLI parses default vs explicit `--timeout-secs` ValueSource accurately.
    let m_default = build_cli()
        .try_get_matches_from(["xtask", "test", "--filter", "W7"])
        .unwrap();
    let sub_default = m_default.subcommand_matches("test").unwrap();
    assert_ne!(
        sub_default.value_source("timeout-secs"),
        Some(ValueSource::CommandLine)
    );

    let m_override = build_cli()
        .try_get_matches_from(["xtask", "test", "--filter", "W7", "--timeout-secs", "900"])
        .unwrap();
    let sub_override = m_override.subcommand_matches("test").unwrap();
    assert_eq!(
        sub_override.value_source("timeout-secs"),
        Some(ValueSource::CommandLine)
    );
    assert_eq!(sub_override.get_one::<u64>("timeout-secs"), Some(&900));

    let m_explicit_300 = build_cli()
        .try_get_matches_from(["xtask", "test", "--filter", "W2,W7", "--timeout-secs", "300"])
        .unwrap();
    let sub_explicit_300 = m_explicit_300.subcommand_matches("test").unwrap();
    assert_eq!(
        sub_explicit_300.value_source("timeout-secs"),
        Some(ValueSource::CommandLine)
    );

    let tmp = TempDir::new("w2_w7_timeouts");
    let root = &tmp.path;
    fs::create_dir_all(root.join("apps/econ-rts/e2e")).unwrap();
    fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();

    let mut caps = CapabilitySet {
        available: BTreeSet::new(),
        reasons: BTreeMap::new(),
    };
    caps.available.insert(Capability::Node);
    caps.available.insert(Capability::Playwright);
    caps.available.insert(Capability::WebGpu);
    caps.available.insert(Capability::Xvfb);

    let exec_default = WorkspaceExecutor::new(
        RunnerOptions {
            workspace_root: root.to_path_buf(),
            profile: "dev".to_string(),
            features: vec![],
            target_triple: "host".to_string(),
            no_rebuild: true,
            force_rerun: false,
            update_baselines: false,
            timeout: Duration::from_secs(300),
            timeout_explicit: false,
            browser_backend: BrowserBackend::Local,
            hardware_probe: None,
        },
        caps.clone(),
    );
    assert_eq!(
        exec_default.timeout_for_node("W2"),
        Duration::from_secs(W2_DEFAULT_TIMEOUT_SECS)
    );
    assert_eq!(
        exec_default.timeout_for_node("W7"),
        Duration::from_secs(W7_DEFAULT_TIMEOUT_SECS)
    );
    assert_eq!(exec_default.timeout_for_node("W1"), Duration::from_secs(300));
    assert_eq!(exec_default.timeout_for_node("W3"), Duration::from_secs(300));
    assert_eq!(exec_default.timeout_for_node("L1"), Duration::from_secs(300));

    let exec_override = WorkspaceExecutor::new(
        RunnerOptions {
            workspace_root: root.to_path_buf(),
            profile: "dev".to_string(),
            features: vec![],
            target_triple: "host".to_string(),
            no_rebuild: true,
            force_rerun: false,
            update_baselines: false,
            timeout: Duration::from_secs(900),
            timeout_explicit: true,
            browser_backend: BrowserBackend::Local,
            hardware_probe: None,
        },
        caps.clone(),
    );
    assert_eq!(exec_override.timeout_for_node("W2"), Duration::from_secs(900));
    assert_eq!(exec_override.timeout_for_node("W7"), Duration::from_secs(900));

    let exec_low_override = WorkspaceExecutor::new(
        RunnerOptions {
            workspace_root: root.to_path_buf(),
            profile: "dev".to_string(),
            features: vec![],
            target_triple: "host".to_string(),
            no_rebuild: true,
            force_rerun: false,
            update_baselines: false,
            timeout: Duration::from_secs(15),
            timeout_explicit: true,
            browser_backend: BrowserBackend::Local,
            hardware_probe: None,
        },
        caps,
    );
    assert_eq!(
        exec_low_override.timeout_for_node("W2"),
        Duration::from_secs(15)
    );
    assert_eq!(
        exec_low_override.timeout_for_node("W7"),
        Duration::from_secs(15)
    );

    // Default runs emit zero unrelated timeout env vars (`CTX_NODE_TIMEOUT_MS` is never injected;
    // `CTX_PICKING_STRESS_TIMEOUT_MS` is only relayed to W7 when `--timeout-secs` is explicitly passed).
    for node_id in ["W2", "W3", "W7", "L1"] {
        let (env, _, _) = exec_default.browser_node_env(node_id);
        assert!(
            !env.contains_key("CTX_NODE_TIMEOUT_MS"),
            "{node_id} must not receive unrelated CTX_NODE_TIMEOUT_MS"
        );
        assert!(
            !env.contains_key("CTX_PICKING_STRESS_TIMEOUT_MS"),
            "{node_id} must not receive CTX_PICKING_STRESS_TIMEOUT_MS under default timeout"
        );
    }

    let (w7_env_override, _, w7_t_override) = exec_override.browser_node_env("W7");
    assert_eq!(w7_t_override, Duration::from_secs(900));
    assert!(!w7_env_override.contains_key("CTX_NODE_TIMEOUT_MS"));
    assert_eq!(
        w7_env_override
            .get("CTX_PICKING_STRESS_TIMEOUT_MS")
            .map(String::as_str),
        Some("900000")
    );

    let (w2_env_override, _, w2_t_override) = exec_override.browser_node_env("W2");
    assert_eq!(w2_t_override, Duration::from_secs(900));
    assert!(!w2_env_override.contains_key("CTX_NODE_TIMEOUT_MS"));
    assert!(!w2_env_override.contains_key("CTX_PICKING_STRESS_TIMEOUT_MS"));

    let (w7_env_low, _, w7_t_low) = exec_low_override.browser_node_env("W7");
    assert_eq!(w7_t_low, Duration::from_secs(15));
    assert!(!w7_env_low.contains_key("CTX_NODE_TIMEOUT_MS"));
    assert_eq!(
        w7_env_low
            .get("CTX_PICKING_STRESS_TIMEOUT_MS")
            .map(String::as_str),
        Some("15000")
    );
}

#[cfg(unix)]
fn write_executable_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, body).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

#[cfg(unix)]
struct MockXtaskEnv {
    _tmp: TempDir,
    ws: PathBuf,
    bin_dir: PathBuf,
    state_dir: PathBuf,
}

#[cfg(unix)]
impl MockXtaskEnv {
    fn new(prefix: &str) -> Self {
        let tmp = TempDir::new(prefix);
        let ws = tmp.path.join("ws");
        let bin_dir = tmp.path.join("bin");
        let state_dir = tmp.path.join("state");
        fs::create_dir_all(&ws).unwrap();
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(&state_dir).unwrap();

        // Minimal workspace layout covering fingerprint inputs, gpu-policy.mjs,
        // probe-hardware.mjs, shared e2e harness, Playwright manifests, and app scripts.
        fs::write(
            ws.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/sim-core\", \"crates/ui-shell\", \"apps/econ-rts\", \"apps/level-editor\"]\n",
        )
        .unwrap();
        fs::write(ws.join("Cargo.lock"), "# lock v1\n").unwrap();

        for (rel, content) in [
            (
                "crates/sim-core/Cargo.toml",
                "[package]\nname = \"sim-core\"\nversion = \"0.1.0\"\n",
            ),
            (
                "crates/sim-core/src/lib.rs",
                "pub fn sim_step() -> u64 { 42 }\n",
            ),
            (
                "crates/ui-shell/Cargo.toml",
                "[package]\nname = \"ui-shell\"\nversion = \"0.1.0\"\n",
            ),
            ("crates/ui-shell/src/lib.rs", "pub fn shell() {}\n"),
            (
                "crates/ui-shell/src/gpu-policy.mjs",
                "export const GPU_POLICY = 'hardware-only-v1';\n",
            ),
            (
                "apps/econ-rts/Cargo.toml",
                "[package]\nname = \"econ-rts\"\nversion = \"0.1.0\"\n",
            ),
            (
                "apps/econ-rts/Trunk.toml",
                "[build]\ntarget = \"index.html\"\n",
            ),
            ("apps/econ-rts/index.html", "<html>econ-rts</html>\n"),
            ("apps/econ-rts/src/main.rs", "fn main() {}\n"),
            ("apps/econ-rts/e2e/verify-boot.mjs", "// econ boot v1\n"),
            ("apps/econ-rts/e2e/verify-lockstep.mjs", "// lockstep v1\n"),
            (
                "apps/econ-rts/e2e/verify-behavioral.mjs",
                "// econ behavioral v1\n",
            ),
            (
                "apps/econ-rts/e2e/verify-picking-stress.mjs",
                "// picking stress v1\n",
            ),
            (
                "apps/level-editor/Cargo.toml",
                "[package]\nname = \"level-editor\"\nversion = \"0.1.0\"\n",
            ),
            (
                "apps/level-editor/Trunk.toml",
                "[build]\ntarget = \"index.html\"\n",
            ),
            (
                "apps/level-editor/index.html",
                "<html>level-editor</html>\n",
            ),
            ("apps/level-editor/src/main.rs", "fn main() {}\n"),
            (
                "apps/level-editor/e2e/package.json",
                "{\"name\":\"e2e\",\"dependencies\":{\"@playwright/test\":\"1.50.0\"}}\n",
            ),
            (
                "apps/level-editor/e2e/package-lock.json",
                "{\"lockfileVersion\":3}\n",
            ),
            (
                "apps/level-editor/e2e/node_modules/@playwright/test/package.json",
                "{\"name\":\"@playwright/test\",\"version\":\"1.50.0\"}\n",
            ),
            (
                "apps/level-editor/e2e/node_modules/playwright-core/package.json",
                "{\"name\":\"playwright-core\",\"version\":\"1.50.0\"}\n",
            ),
            (
                "apps/level-editor/e2e/node_modules/playwright-core/browsers.json",
                "{\"browsers\":[{\"name\":\"chromium\",\"revision\":\"1155\"}]}\n",
            ),
            (
                "apps/level-editor/e2e/lib/harness.mjs",
                "export const HARNESS_VERSION = 1;\n",
            ),
            ("apps/level-editor/e2e/probe-hardware.mjs", "// probe v1\n"),
            (
                "apps/level-editor/e2e/verify-behavioral.mjs",
                "// editor behavioral v1\n",
            ),
            (
                "apps/level-editor/e2e/verify-visual-baseline.mjs",
                "// visual baseline v1\n",
            ),
        ] {
            let p = ws.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, content).unwrap();
        }
        let baselines_dir = ws.join("apps/level-editor/e2e/baselines");
        fs::create_dir_all(&baselines_dir).unwrap();
        for name in xtask::workspace_dag::VISUAL_BASELINES {
            fs::write(baselines_dir.join(format!("{name}.png")), b"PNG").unwrap();
            fs::write(baselines_dir.join(format!("{name}.json")), "{}").unwrap();
        }

        // Stub `cargo`
        write_executable_script(
            &bin_dir.join("cargo"),
            r#"#!/bin/sh
if [ "$1" = "--version" ]; then
  echo "cargo 1.85.0-mock"
  exit 0
fi
echo "cargo $*" >> "$MOCK_STATE_DIR/cargo_calls.log"
exit 0
"#,
        );

        // Stub `trunk`
        write_executable_script(
            &bin_dir.join("trunk"),
            r#"#!/bin/sh
if [ "$1" = "--version" ]; then
  echo "trunk 0.21.0-mock"
  exit 0
fi
echo "trunk $*" >> "$MOCK_STATE_DIR/trunk_calls.log"
mkdir -p dist
printf '<html>built</html>' > dist/index.html
printf 'wasm-bytes-v1' > dist/app.wasm
exit 0
"#,
        );

        // Stub `node`
        write_executable_script(
            &bin_dir.join("node"),
            r#"#!/bin/sh
if [ "$1" = "--version" ]; then
  echo "v22.10.0-mock"
  exit 0
fi
if [ "$1" = "apps/level-editor/e2e/probe-hardware.mjs" ]; then
  echo "probe" >> "$MOCK_STATE_DIR/probe_calls.log"
  MODE="ok"
  if [ -f "$MOCK_STATE_DIR/probe_mode" ]; then
    MODE="$(cat "$MOCK_STATE_DIR/probe_mode")"
  fi
  case "$MODE" in
    ok)
      echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","gpu":{"vendor":"nvidia","architecture":"ampere","device":"0x2484","description":"NVIDIA GeForce RTX 3070","isFallbackAdapter":false,"deviceVerified":true},"browser":{"name":"chromium","channel":"chromium","version":"134.0.6998.35"},"platform":{"os":"linux","arch":"x64","release":"6.6.87.2-microsoft-standard-WSL2","xvfb":true},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"channel":"chromium","args":["--enable-unsafe-webgpu","--renderer-process-limit=1"],"ignoreDefaultArgs":["--enable-unsafe-swiftshader"]}}'
      exit 0
      ;;
    ok_noisy)
      echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","gpu":{"vendor":"nvidia","architecture":"ampere","device":"0x2484","description":"NVIDIA GeForce RTX 3070","isFallbackAdapter":false,"deviceVerified":true},"browser":{"name":"chromium","channel":"chromium","version":"134.0.6998.35","userAgent":"Noise/9.9"},"platform":{"os":"linux","arch":"x64","release":"6.6.87.2-microsoft-standard-WSL2","display":":101","xvfb":true},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"channel":"chromium","args":["--enable-unsafe-webgpu","--renderer-process-limit=1"],"ignoreDefaultArgs":["--enable-unsafe-swiftshader"],"envOverrides":{"VK_ICD_FILENAMES":"/tmp/ephemeral/dzn_icd.json"}}}'
      exit 0
      ;;
    gpu2)
      echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","gpu":{"vendor":"amd","architecture":"rdna3","device":"0x744c","description":"AMD Radeon RX 7900 XTX","isFallbackAdapter":false,"deviceVerified":true},"browser":{"name":"chromium","channel":"chromium","version":"134.0.6998.35"},"platform":{"os":"linux","arch":"x64","release":"6.6.87.2-microsoft-standard-WSL2","xvfb":true},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"channel":"chromium","args":["--enable-unsafe-webgpu","--renderer-process-limit=1"],"ignoreDefaultArgs":["--enable-unsafe-swiftshader"]}}'
      exit 0
      ;;
    headless)
      echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","gpu":{"vendor":"nvidia","architecture":"ampere","device":"0x2484","description":"NVIDIA GeForce RTX 3070","isFallbackAdapter":false,"deviceVerified":true},"browser":{"name":"chromium","channel":"chromium","version":"134.0.6998.35"},"platform":{"os":"linux","arch":"x64","release":"6.6.87.2-microsoft-standard-WSL2","xvfb":false},"node":{"version":"v22.10.0"},"launchOptions":{"headless":true,"channel":"chromium","args":["--enable-unsafe-webgpu","--renderer-process-limit=1"],"ignoreDefaultArgs":["--enable-unsafe-swiftshader"]}}'
      exit 0
      ;;
    missing_gpu)
      echo 'HARDWARE_GPU_REQUIRED: no hardware WebGPU/WebGL adapter detected' >&2
      exit 3
      ;;
    invalid_json)
      echo 'not-json-output'
      exit 0
      ;;
    empty)
      exit 0
      ;;
    unverified_obj)
      echo '{"foo":"bar"}'
      exit 0
      ;;
    legacy_json)
      echo '{"gpu":"Mock Hardware RTX","browser":"chromium 134","node":"v22.10.0","hardware":true,"launchFlags":["--use-gl=angle"]}'
      exit 0
      ;;
    unverified_device)
      echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","gpu":{"vendor":"nvidia","architecture":"ampere","device":"0x2484","description":"NVIDIA GeForce RTX 3070","isFallbackAdapter":false,"deviceVerified":false},"browser":{"name":"chromium","version":"134.0.6998.35"},"platform":{"os":"linux","arch":"x64","release":"6.6.87","xvfb":true},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"args":["--enable-unsafe-webgpu"]}}'
      exit 0
      ;;
    incomplete_browser)
      echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","gpu":{"vendor":"nvidia","architecture":"ampere","device":"0x2484","description":"NVIDIA GeForce RTX 3070","isFallbackAdapter":false,"deviceVerified":true},"browser":{"name":"chromium","version":""},"platform":{"os":"linux","arch":"x64","release":"6.6.87","xvfb":true},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"args":["--enable-unsafe-webgpu"]}}'
      exit 0
      ;;
    software)
      echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","gpu":{"vendor":"google","architecture":"","device":"","description":"Google SwiftShader","isFallbackAdapter":true,"deviceVerified":true},"browser":{"name":"chromium","version":"134.0.6998.35"},"platform":{"os":"linux","arch":"x64","release":"6.6.87","xvfb":true},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"args":["--enable-unsafe-webgpu"]}}'
      exit 0
      ;;
    timeout)
      sleep 5
      exit 0
      ;;
  esac
fi

TAG="$1"
if [ "$1" = "-e" ] || [ "$2" = "-e" ]; then
  TAG="W1_INLINE"
else
  TAG="$*"
fi
echo "$TAG" >> "$MOCK_STATE_DIR/browser_calls.log"

if [ -f "$MOCK_STATE_DIR/fail_pattern" ]; then
  PAT="$(cat "$MOCK_STATE_DIR/fail_pattern")"
  if [ -n "$PAT" ]; then
    case "$TAG" in
      *"$PAT"*)
        echo "MOCK_NODE_FAIL: matched $PAT" >&2
        exit 1
        ;;
    esac
  fi
fi

echo "PASS $TAG"
exit 0
"#,
        );

        let env = Self {
            _tmp: tmp,
            ws,
            bin_dir,
            state_dir,
        };
        env.prepare_warm_dist("econ-rts");
        env.prepare_warm_dist("level-editor");
        env.prepare_lockstep_cache("hash_v1");
        env
    }

    fn prepare_warm_dist(&self, app: &str) {
        let app_dir = self.ws.join("apps").join(app);
        let dist = app_dir.join("dist");
        fs::create_dir_all(&dist).unwrap();
        fs::write(dist.join("index.html"), format!("<html>{app}</html>")).unwrap();
        fs::write(dist.join("app.wasm"), format!("wasm-{app}-v1")).unwrap();
        let cfg = FingerprintConfig::for_target(app, "dev", &[], "wasm32-unknown-unknown");
        let fp = compute_build_fingerprint(&self.ws, &cfg).unwrap();
        write_dist_fingerprint_sidecar(&app_dir, app, &fp).unwrap();
    }

    fn prepare_lockstep_cache(&self, scenario_hash: &str) {
        let sim_cfg = FingerprintConfig::for_target("sim-core", "dev", &[], "host");
        let sim_fp = compute_build_fingerprint(&self.ws, &sim_cfg).unwrap();
        let dir = self.ws.join("target/xtask-cache/lockstep");
        fs::create_dir_all(&dir).unwrap();
        let payload = serde_json::json!({
            "schema_version": 1,
            "fingerprint": sim_fp.hex,
            "scenarios": {
                "combat": scenario_hash,
                "gather": scenario_hash,
                "pathfind": scenario_hash,
            },
        });
        fs::write(
            dir.join(format!("{}.json", sim_fp.hex)),
            serde_json::to_string_pretty(&payload).unwrap(),
        )
        .unwrap();
    }

    fn set_probe_mode(&self, mode: &str) {
        fs::write(self.state_dir.join("probe_mode"), mode).unwrap();
    }

    fn set_fail_pattern(&self, pattern: &str) {
        fs::write(self.state_dir.join("fail_pattern"), pattern).unwrap();
    }

    fn clear_logs(&self) {
        for f in [
            "cargo_calls.log",
            "trunk_calls.log",
            "probe_calls.log",
            "browser_calls.log",
        ] {
            let _ = fs::remove_file(self.state_dir.join(f));
        }
    }

    fn read_log_lines(&self, name: &str) -> Vec<String> {
        let p = self.state_dir.join(name);
        if !p.exists() {
            return vec![];
        }
        fs::read_to_string(p)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn run_xtask(&self, args: &[&str], extra_env: &[(&str, &str)]) -> std::process::Output {
        let orig_path = std::env::var("PATH").unwrap_or_default();
        let path_env = format!("{}:{orig_path}", self.bin_dir.display());
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_xtask"));
        cmd.current_dir(&self.ws)
            .args(args)
            .env("PATH", path_env)
            .env("MOCK_STATE_DIR", &self.state_dir)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("E2E_HEADLESS")
            .env_remove("E2E_UNDER_XVFB")
            .env_remove("E2E_USE_HOST_DISPLAY")
            .env_remove("VK_ICD_FILENAMES")
            .env_remove("MESA_D3D12_DEFAULT_ADAPTER_NAME")
            .env_remove("WGPU_BACKEND")
            .env_remove("QA_SCREENSHOT_DIR");
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        cmd.output().expect("failed to run xtask binary")
    }

    fn run_xtask_local(
        &self,
        args: &[&str],
        extra_env: &[(&str, &str)],
    ) -> std::process::Output {
        let mut full = Vec::with_capacity(args.len() + 2);
        full.extend_from_slice(args);
        full.push("--browser-backend");
        full.push("local");
        self.run_xtask(&full, extra_env)
    }

    fn read_results_json(&self) -> serde_json::Value {
        let p = self.ws.join("target/xtask-reports/results.json");
        serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
    }

    fn read_junit_xml(&self) -> String {
        fs::read_to_string(self.ws.join("target/xtask-reports/junit.xml")).unwrap()
    }
}

#[test]
fn dag_selection_modes_default_headless_browser_all_opt_in_and_filter_never_broadens() {
    use xtask::dag::SelectionMode;

    let tmp = TempDir::new("selection_modes");
    let graph = DagGraph::validate_and_build(build_workspace_dag_nodes(&tmp.path)).unwrap();

    let headless_expected: BTreeSet<String> = ["B1", "T1", "T2", "T3", "T4", "T5", "T6", "T7"]
        .into_iter()
        .map(String::from)
        .collect();
    let browser_expected: BTreeSet<String> = [
        "B1", "T1", "T2", "T3", "T4", "T5", "T6", "T7", "B2", "W1", "W2", "W3", "W4", "W5", "W6",
        "B3", "L1", "L2", "L3",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let all_expected: BTreeSet<String> = [
        "B1", "T1", "T2", "T3", "T4", "T5", "T6", "T7", "B2", "W1", "W2", "W3", "W4", "W5", "W6",
        "W7", "B3", "L1", "L2", "L3", "L4",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    // Bare default == --headless-only => {B1, T1..T7}
    let bare = graph.select_nodes(&[], SelectionMode::default()).unwrap();
    let explicit_headless = graph
        .select_nodes(
            &[],
            SelectionMode {
                browser: false,
                include_opt_in: false,
                headless_only: true,
            },
        )
        .unwrap();
    assert_eq!(bare, headless_expected);
    assert_eq!(explicit_headless, headless_expected);
    assert!(!graph.selected_requires_browser(&bare));
    assert_eq!(
        graph.required_capabilities_for(&bare),
        [Capability::Cargo].into_iter().collect()
    );

    // --browser => former normal non-opt-in suite
    let browser = graph
        .select_nodes(
            &[],
            SelectionMode {
                browser: true,
                include_opt_in: false,
                headless_only: false,
            },
        )
        .unwrap();
    assert_eq!(browser, browser_expected);
    assert!(graph.selected_requires_browser(&browser));

    // --browser --include-opt-in == --all => all 21 nodes
    let all_mode = graph
        .select_nodes(
            &[],
            SelectionMode {
                browser: true,
                include_opt_in: true,
                headless_only: false,
            },
        )
        .unwrap();
    assert_eq!(all_mode, all_expected);

    // --include-opt-in alone remains backward compatible (all non-opt-in + opt-in = all 21 nodes)
    let opt_in_alone = graph
        .select_nodes(
            &[],
            SelectionMode {
                browser: false,
                include_opt_in: true,
                headless_only: false,
            },
        )
        .unwrap();
    assert_eq!(opt_in_alone, all_expected);
    assert!(graph.selected_requires_browser(&opt_in_alone));

    // --headless-only --include-opt-in stays strictly headless-only
    let headless_with_opt_in = graph
        .select_nodes(
            &[],
            SelectionMode {
                browser: false,
                include_opt_in: true,
                headless_only: true,
            },
        )
        .unwrap();
    assert_eq!(headless_with_opt_in, headless_expected);

    // Explicit --filter NEVER silently broadens even with --browser or --include-opt-in
    let filtered = graph
        .select_nodes(
            &["W4".to_string()],
            SelectionMode {
                browser: true,
                include_opt_in: true,
                headless_only: false,
            },
        )
        .unwrap();
    let w4_closure: BTreeSet<String> = ["B2", "W1", "W4"].into_iter().map(String::from).collect();
    assert_eq!(filtered, w4_closure);

    let filtered_opt_in = graph
        .select_nodes(
            &["W4".to_string()],
            SelectionMode {
                browser: false,
                include_opt_in: true,
                headless_only: false,
            },
        )
        .unwrap();
    assert_eq!(filtered_opt_in, w4_closure);

    // Build-only filter B2 does not require browser execution or GPU probe
    let b2_only = graph
        .select_nodes(&["B2".to_string()], SelectionMode::default())
        .unwrap();
    assert_eq!(b2_only, ["B2".to_string()].into_iter().collect());
    assert!(!graph.selected_requires_browser(&b2_only));
}

#[cfg(unix)]
#[test]
fn cli_bare_test_is_headless_only_no_probe_no_playwright_and_rejects_broadening_conflicts() {
    let env = MockXtaskEnv::new("cli_bare_headless");
    // Remove Playwright & probe script entirely — bare `xtask test` must STILL pass!
    fs::remove_dir_all(env.ws.join("apps/level-editor/e2e/node_modules")).unwrap();
    fs::remove_file(env.ws.join("apps/level-editor/e2e/probe-hardware.mjs")).unwrap();

    let out = env.run_xtask(&["test"], &[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "bare `xtask test` must pass without Playwright/probe: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(env.read_log_lines("probe_calls.log").is_empty());
    assert!(env.read_log_lines("trunk_calls.log").is_empty());
    assert!(env.read_log_lines("browser_calls.log").is_empty());
    let results = env.read_results_json();
    let executed_ids: BTreeSet<String> = results["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["status"].as_str() != Some("SKIPPED"))
        .map(|n| n["id"].as_str().unwrap().to_string())
        .collect();
    let expected: BTreeSet<String> = ["B1", "T1", "T2", "T3", "T4", "T5", "T6", "T7"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(executed_ids, expected);

    // --list never invokes probe, and --include-opt-in alone lists all 21 nodes (matching --all)
    let list_out = env.run_xtask(&["test", "--browser", "--list"], &[]);
    assert_eq!(list_out.status.code(), Some(0));
    assert!(env.read_log_lines("probe_calls.log").is_empty());

    let list_opt_in = env.run_xtask(&["test", "--include-opt-in", "--list"], &[]);
    assert_eq!(list_opt_in.status.code(), Some(0));
    let list_opt_in_stdout = String::from_utf8_lossy(&list_opt_in.stdout);
    assert!(
        list_opt_in_stdout.contains("Selected for current flags (21):"),
        "--include-opt-in alone must remain backward compatible and select all 21 nodes; got:\n{list_opt_in_stdout}"
    );
    assert!(env.read_log_lines("probe_calls.log").is_empty());

    // Conflicting flags / invalid headless filter exit 2
    for bad_args in [
        &["test", "--headless-only", "--browser"][..],
        &["test", "--headless-only", "--all"][..],
        &["test", "--all", "--filter", "W4"][..],
        &["test", "--headless-only", "--filter", "W4"][..],
    ] {
        let bad = env.run_xtask(bad_args, &[]);
        assert_eq!(
            bad.status.code(),
            Some(2),
            "expected exit 2 for {:?}, got {:?}; stderr={}",
            bad_args,
            bad.status.code(),
            String::from_utf8_lossy(&bad.stderr)
        );
    }
}

#[test]
fn wasm_fingerprint_covers_gpu_policy_mjs_and_ignores_unrelated_runner_changes() {
    let tmp = TempDir::new("fp_gpu_policy");
    let ws = &tmp.path;
    for (rel, content) in [
        ("Cargo.toml", "[workspace]\n"),
        ("Cargo.lock", "# lock\n"),
        (
            "crates/ui-shell/Cargo.toml",
            "[package]\nname=\"ui-shell\"\n",
        ),
        ("crates/ui-shell/src/lib.rs", "pub fn a() {}\n"),
        (
            "crates/ui-shell/src/gpu-policy.mjs",
            "export const P = 1;\n",
        ),
        ("apps/econ-rts/Cargo.toml", "[package]\nname=\"econ-rts\"\n"),
        ("apps/econ-rts/src/main.rs", "fn main() {}\n"),
        ("apps/econ-rts/e2e/verify-behavioral.mjs", "// v1\n"),
        (
            "apps/level-editor/Cargo.toml",
            "[package]\nname=\"level-editor\"\n",
        ),
        ("apps/level-editor/src/main.rs", "fn main() {}\n"),
        ("apps/level-editor/e2e/lib/harness.mjs", "// v1\n"),
        ("apps/level-editor/e2e/probe-hardware.mjs", "// v1\n"),
        ("tools/xtask/src/cli.rs", "// v1\n"),
    ] {
        let p = ws.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    let econ_cfg = FingerprintConfig::for_target("econ-rts", "dev", &[], "wasm32-unknown-unknown");
    let ed_cfg =
        FingerprintConfig::for_target("level-editor", "dev", &[], "wasm32-unknown-unknown");

    let econ_fp1 = compute_build_fingerprint(ws, &econ_cfg).unwrap().hex;
    let ed_fp1 = compute_build_fingerprint(ws, &ed_cfg).unwrap().hex;

    // Unrelated runner / xtask / e2e script edits MUST NOT invalidate WASM fingerprints
    fs::write(ws.join("tools/xtask/src/cli.rs"), "// v2 changed\n").unwrap();
    fs::write(
        ws.join("apps/level-editor/e2e/lib/harness.mjs"),
        "// v2 changed\n",
    )
    .unwrap();
    fs::write(
        ws.join("apps/level-editor/e2e/probe-hardware.mjs"),
        "// v2 changed\n",
    )
    .unwrap();
    fs::write(
        ws.join("apps/econ-rts/e2e/verify-behavioral.mjs"),
        "// v2 changed\n",
    )
    .unwrap();

    assert_eq!(
        compute_build_fingerprint(ws, &econ_cfg).unwrap().hex,
        econ_fp1,
        "unrelated runner changes must not invalidate econ-rts WASM fingerprint"
    );
    assert_eq!(
        compute_build_fingerprint(ws, &ed_cfg).unwrap().hex,
        ed_fp1,
        "unrelated runner changes must not invalidate level-editor WASM fingerprint"
    );

    // Editing crates/ui-shell/src/gpu-policy.mjs MUST invalidate BOTH WASM fingerprints
    fs::write(
        ws.join("crates/ui-shell/src/gpu-policy.mjs"),
        "export const P = 2;\n",
    )
    .unwrap();
    assert_ne!(
        compute_build_fingerprint(ws, &econ_cfg).unwrap().hex,
        econ_fp1,
        "crates/ui-shell/src/gpu-policy.mjs must be included in econ-rts WASM fingerprint"
    );
    assert_ne!(
        compute_build_fingerprint(ws, &ed_cfg).unwrap().hex,
        ed_fp1,
        "crates/ui-shell/src/gpu-policy.mjs must be included in level-editor WASM fingerprint"
    );
}

#[test]
fn probe_validation_rejects_unverified_incomplete_software_and_strips_unstable_fields() {
    use xtask::receipt::{parse_and_validate_probe_output, HARDWARE_GPU_REQUIRED_MARKER};

    let valid = serde_json::json!({
        "schemaVersion": 1,
        "status": "ok",
        "marker": HARDWARE_GPU_REQUIRED_MARKER,
        "gpu": {
            "vendor": "nvidia",
            "architecture": "ampere",
            "device": "0x2484",
            "description": "NVIDIA GeForce RTX 3070",
            "isFallbackAdapter": false,
            "deviceVerified": true
        },
        "browser": {
            "name": "chromium",
            "channel": "chromium",
            "version": "134.0.6998.35"
        },
        "platform": {
            "os": "linux",
            "arch": "x64",
            "release": "6.6.87.2-microsoft-standard-WSL2",
            "xvfb": true
        },
        "node": {
            "version": "v22.10.0"
        },
        "launchOptions": {
            "headless": false,
            "channel": "chromium",
            "args": ["--enable-unsafe-webgpu", "--renderer-process-limit=1"],
            "ignoreDefaultArgs": ["--enable-unsafe-swiftshader"]
        }
    });

    let parsed = parse_and_validate_probe_output(&valid.to_string()).unwrap();
    assert_eq!(parsed.report.schema_version, 1);
    assert_eq!(parsed.report.status, "ok");
    assert_eq!(parsed.report.marker, HARDWARE_GPU_REQUIRED_MARKER);
    assert!(parsed.report.platform.xvfb);
    assert!(!parsed.report.launch_options.headless);
    assert_eq!(
        parsed.report.launch_options.ignore_default_args.as_deref(),
        Some(&["--enable-unsafe-swiftshader".to_string()][..])
    );

    // Extra unstable fields (display, envOverrides, userAgent) must not leak into report or digest.
    let mut noisy = valid.clone();
    noisy["platform"]["display"] = serde_json::json!(":105");
    noisy["launchOptions"]["envOverrides"] =
        serde_json::json!({"VK_ICD_FILENAMES": "/home/user/dzn_icd.json"});
    noisy["browser"]["userAgent"] = serde_json::json!("Mozilla/5.0 Ephemeral");
    let parsed_noisy = parse_and_validate_probe_output(&noisy.to_string()).unwrap();
    assert_eq!(parsed_noisy.report, parsed.report);
    assert_eq!(parsed_noisy.digest, parsed.digest);
    let serialized = serde_json::to_string(&parsed_noisy.report).unwrap();
    assert!(!serialized.contains("display"));
    assert!(!serialized.contains(":105"));
    assert!(!serialized.contains("envOverrides"));
    assert!(!serialized.contains("/home/user"));

    // Some empty GPU fields are valid when meaningful hardware evidence remains.
    let mut partial_gpu = valid.clone();
    partial_gpu["gpu"]["architecture"] = serde_json::json!("");
    partial_gpu["gpu"]["device"] = serde_json::json!("");
    assert!(parse_and_validate_probe_output(&partial_gpu.to_string()).is_ok());

    // Meaningful changes (headless/xvfb, GPU, browser version, args) MUST change digest.
    let mut headless_variant = valid.clone();
    headless_variant["platform"]["xvfb"] = serde_json::json!(false);
    headless_variant["launchOptions"]["headless"] = serde_json::json!(true);
    let parsed_headless = parse_and_validate_probe_output(&headless_variant.to_string()).unwrap();
    assert_ne!(parsed_headless.digest, parsed.digest);

    // Fail-closed rejections:
    let mut cases: Vec<(&str, String)> = vec![
        ("empty", "".to_string()),
        ("invalid_json", "{broken".to_string()),
        ("non_object", "[]".to_string()),
        ("empty_object", "{}".to_string()),
        ("unverified_nonempty_object", r#"{"foo":"bar"}"#.to_string()),
        (
            "legacy_unverified_json",
            r#"{"gpu":"Mock Hardware RTX","browser":"chromium 134","node":"v22.10.0","hardware":true}"#
                .to_string(),
        ),
    ];

    let mut push_mut = |label: &'static str, mutate: fn(&mut serde_json::Value)| {
        let mut v = valid.clone();
        mutate(&mut v);
        cases.push((label, v.to_string()));
    };
    push_mut("wrong_schema_version", |v| {
        v["schemaVersion"] = serde_json::json!(2)
    });
    push_mut("missing_schema_version", |v| {
        v.as_object_mut().unwrap().remove("schemaVersion");
    });
    push_mut("wrong_status", |v| v["status"] = serde_json::json!("error"));
    push_mut("wrong_marker", |v| v["marker"] = serde_json::json!("OTHER"));
    push_mut("missing_marker", |v| {
        v.as_object_mut().unwrap().remove("marker");
    });
    push_mut("fallback_adapter_true", |v| {
        v["gpu"]["isFallbackAdapter"] = serde_json::json!(true)
    });
    push_mut("device_verified_false", |v| {
        v["gpu"]["deviceVerified"] = serde_json::json!(false)
    });
    push_mut("missing_device_verified", |v| {
        v["gpu"].as_object_mut().unwrap().remove("deviceVerified");
    });
    push_mut("all_empty_gpu", |v| {
        v["gpu"]["vendor"] = serde_json::json!("");
        v["gpu"]["architecture"] = serde_json::json!("");
        v["gpu"]["device"] = serde_json::json!("");
        v["gpu"]["description"] = serde_json::json!("");
    });
    push_mut("generic_unknown_gpu", |v| {
        v["gpu"]["vendor"] = serde_json::json!("unknown");
        v["gpu"]["architecture"] = serde_json::json!("none");
        v["gpu"]["device"] = serde_json::json!("n/a");
        v["gpu"]["description"] = serde_json::json!("generic");
    });
    push_mut("software_swiftshader", |v| {
        v["gpu"]["vendor"] = serde_json::json!("google");
        v["gpu"]["description"] = serde_json::json!("Google SwiftShader");
    });
    push_mut("software_llvmpipe", |v| {
        v["gpu"]["vendor"] = serde_json::json!("mesa");
        v["gpu"]["description"] = serde_json::json!("llvmpipe (LLVM 17.0)");
    });
    push_mut("software_warp", |v| {
        v["gpu"]["vendor"] = serde_json::json!("microsoft");
        v["gpu"]["description"] = serde_json::json!("WARP Adapter");
    });
    push_mut("empty_browser_name", |v| {
        v["browser"]["name"] = serde_json::json!("")
    });
    push_mut("empty_browser_version", |v| {
        v["browser"]["version"] = serde_json::json!("  ")
    });
    push_mut("empty_platform_os", |v| {
        v["platform"]["os"] = serde_json::json!("")
    });
    push_mut("empty_platform_arch", |v| {
        v["platform"]["arch"] = serde_json::json!("unknown")
    });
    push_mut("empty_platform_release", |v| {
        v["platform"]["release"] = serde_json::json!("")
    });
    push_mut("missing_platform_xvfb", |v| {
        v["platform"].as_object_mut().unwrap().remove("xvfb");
    });
    push_mut("empty_node_version", |v| {
        v["node"]["version"] = serde_json::json!("")
    });
    push_mut("empty_launch_args", |v| {
        v["launchOptions"]["args"] = serde_json::json!([])
    });
    push_mut("missing_launch_headless", |v| {
        v["launchOptions"]
            .as_object_mut()
            .unwrap()
            .remove("headless");
    });
    push_mut("software_launch_flag", |v| {
        v["launchOptions"]["args"] = serde_json::json!(["--enable-unsafe-swiftshader"]);
    });

    for (label, raw) in cases {
        assert!(
            parse_and_validate_probe_output(&raw).is_err(),
            "probe validation must fail closed for case '{label}'"
        );
    }
}

#[cfg(unix)]
#[test]
fn browser_pass_receipts_write_hit_interruption_force_failure_invalidation_and_exclusions() {
    let env = MockXtaskEnv::new("receipts_lifecycle");
    let receipts_dir = env.ws.join("target/xtask-cache/browser-receipts");

    // 1. Cold run of W4 (closure: B2, W1, W4) under DISPLAY=:99: probe runs ONCE, W1 & W4 write receipts.
    let out1 = env.run_xtask_local(
        &["test", "--filter", "W4", "--no-rebuild"],
        &[("DISPLAY", ":99")],
    );
    assert_eq!(
        out1.status.code(),
        Some(0),
        "cold W4 failed: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    assert_eq!(env.read_log_lines("probe_calls.log").len(), 1);
    assert_eq!(env.read_log_lines("trunk_calls.log").len(), 0);
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 2);
    assert!(receipts_dir.join("W1.json").is_file());
    assert!(receipts_dir.join("W4.json").is_file());
    let r1 = env.read_results_json();
    assert_eq!(r1["receipt_reused_nodes"].as_u64(), Some(0));
    assert_eq!(r1["hardware_probe"]["schemaVersion"].as_u64(), Some(1));
    assert_eq!(r1["hardware_probe"]["status"].as_str(), Some("ok"));
    assert_eq!(
        r1["hardware_probe"]["marker"].as_str(),
        Some("HARDWARE_GPU_REQUIRED")
    );
    assert_eq!(
        r1["hardware_probe"]["platform"]["xvfb"].as_bool(),
        Some(true)
    );
    assert_eq!(
        r1["hardware_probe"]["launchOptions"]["headless"].as_bool(),
        Some(false)
    );
    assert!(r1["hardware_probe"]["platform"].get("display").is_none());
    assert!(r1["hardware_probe"]["launchOptions"]
        .get("envOverrides")
        .is_none());

    // 2. Warm second run under DIFFERENT DISPLAY=:100 AND noisy extra probe fields (display/envOverrides/userAgent):
    //    probe runs ONCE, ZERO browser launches, both W1 & W4 reuse receipts, report stays free of display/paths!
    env.clear_logs();
    env.set_probe_mode("ok_noisy");
    let out2 = env.run_xtask_local(
        &["test", "--filter", "W4", "--no-rebuild"],
        &[("DISPLAY", ":100")],
    );
    assert_eq!(out2.status.code(), Some(0));
    assert_eq!(env.read_log_lines("probe_calls.log").len(), 1);
    assert_eq!(
        env.read_log_lines("browser_calls.log").len(),
        0,
        "different DISPLAY (:99 vs :100) and ignored probe display/envOverrides must still hit receipt"
    );
    let stdout2 = String::from_utf8_lossy(&out2.stdout);
    assert!(stdout2.contains("PASS(REUSE)"));
    assert!(stdout2.contains("[receipt-reused]"));
    assert!(stdout2.contains("receipt_reused_nodes=2"));
    let r2 = env.read_results_json();
    assert_eq!(r2["receipt_reused_nodes"].as_u64(), Some(2));
    assert_eq!(r2["summary_counts"]["RECEIPT_REUSED"].as_u64(), Some(2));
    let r2_probe_str = r2["hardware_probe"].to_string();
    assert!(!r2_probe_str.contains("display"));
    assert!(!r2_probe_str.contains(":101"));
    assert!(!r2_probe_str.contains("envOverrides"));
    assert!(!r2_probe_str.contains("/tmp/ephemeral"));
    for n in r2["nodes"].as_array().unwrap() {
        let id = n["id"].as_str().unwrap();
        if id == "W1" || id == "W4" {
            assert_eq!(n["receipt_reused"].as_bool(), Some(true));
            assert!(n["receipt_key"].as_str().unwrap().len() == 64);
        }
    }
    let junit2 = env.read_junit_xml();
    assert!(junit2.contains("name=\"receipt_reused_nodes\" value=\"2\""));
    assert!(junit2.contains("name=\"execution_mode\" value=\"receipt_reused\""));
    assert!(junit2.contains("PASS (receipt-reused"));
    env.set_probe_mode("ok");

    // 3. Interruption / failure recovery across changing Xvfb DISPLAY IDs:
    //    W3 fails while W1 & W4 hit receipts; W3 writes NO receipt; fixing W3 resumes under
    //    DISPLAY=:102 with W1/W4 reused and ONLY W3 live, followed by full W1+W3+W4 hit!
    env.clear_logs();
    env.set_fail_pattern("picking");
    let out_fail = env.run_xtask_local(
        &["test", "--filter", "W3,W4", "--no-rebuild"],
        &[("DISPLAY", ":101")],
    );
    assert_eq!(out_fail.status.code(), Some(1));
    assert!(!receipts_dir.join("W3.json").exists());
    assert!(receipts_dir.join("W4.json").is_file());
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 1);

    env.clear_logs();
    env.set_fail_pattern("");
    let out_resume = env.run_xtask_local(
        &["test", "--filter", "W3,W4", "--no-rebuild"],
        &[("DISPLAY", ":102")],
    );
    assert_eq!(out_resume.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 1); // ONLY W3 ran live!
    assert!(receipts_dir.join("W3.json").is_file());

    env.clear_logs();
    let out_full_hit = env.run_xtask_local(
        &["test", "--filter", "W3,W4", "--no-rebuild"],
        &[("DISPLAY", ":103")],
    );
    assert_eq!(out_full_hit.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 0); // Full matching receipt hit!
    assert_eq!(
        env.read_results_json()["receipt_reused_nodes"].as_u64(),
        Some(3)
    );

    // 4. --force-rerun is independent of --no-rebuild (no trunk build!),
    //    invalidates old receipts BEFORE execution, so a forced failure leaves no stale pass!
    env.clear_logs();
    env.set_fail_pattern("orders");
    let out_force_fail = env.run_xtask_local(&["test", "--filter", "W4", "--force-rerun"], &[]);
    assert_eq!(out_force_fail.status.code(), Some(1));
    assert_eq!(
        env.read_log_lines("trunk_calls.log").len(),
        0,
        "--force-rerun must NOT force trunk rebuilds"
    );
    assert!(
        !receipts_dir.join("W4.json").exists(),
        "old W4 receipt must be invalidated before forced run and not retained after failure"
    );
    assert!(receipts_dir.join("W1.json").is_file()); // W1 succeeded on the forced run

    // Subsequent normal run MUST execute W4 live (no stale receipt reuse!)
    env.clear_logs();
    env.set_fail_pattern("");
    let out_after_fail = env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(out_after_fail.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 1); // W1 reused, W4 live

    // 5. Corrupt & non-PASS receipts are rejected and re-run live
    env.clear_logs();
    fs::write(receipts_dir.join("W4.json"), "{not-valid-json").unwrap();
    let out_corrupt = env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(out_corrupt.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 1);

    env.clear_logs();
    let mut non_pass: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(receipts_dir.join("W4.json")).unwrap()).unwrap();
    non_pass["status"] = serde_json::Value::String("FAIL".to_string());
    fs::write(
        receipts_dir.join("W4.json"),
        serde_json::to_string(&non_pass).unwrap(),
    )
    .unwrap();
    let out_non_pass = env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(out_non_pass.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 1);

    // 6. Fail-closed invalidation on:
    //    (a) dist bytes modified without updating sidecar
    env.clear_logs();
    fs::write(env.ws.join("apps/econ-rts/dist/app.wasm"), "tampered-bytes").unwrap();
    let out_dist = env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(out_dist.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 2); // Both W1 & W4 invalidated!

    //    (b) shared JS harness modified
    env.clear_logs();
    fs::write(
        env.ws.join("apps/level-editor/e2e/lib/harness.mjs"),
        "export const HARNESS_VERSION = 2;\n",
    )
    .unwrap();
    let out_harness = env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(out_harness.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 2);

    //    (c) fresh probe result changed (different GPU, or headless/xvfb switch)
    env.clear_logs();
    env.set_probe_mode("gpu2");
    let out_gpu2 = env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(out_gpu2.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 2);

    env.clear_logs();
    env.set_probe_mode("headless");
    let out_headless = env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(out_headless.status.code(), Some(0));
    assert_eq!(
        env.read_log_lines("browser_calls.log").len(),
        2,
        "headless/xvfb mode switch must invalidate receipt"
    );
    env.set_probe_mode("ok");

    //    (d) Playwright browsers.json version changed
    env.clear_logs();
    fs::write(
        env.ws
            .join("apps/level-editor/e2e/node_modules/playwright-core/browsers.json"),
        "{\"browsers\":[{\"name\":\"chromium\",\"revision\":\"1199\"}]}\n",
    )
    .unwrap();
    let out_pw =
        env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(out_pw.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 2);

    //    (e) legitimate GPU/E2E env vars invalidate receipts (E2E_HEADLESS, VK_ICD_FILENAMES)
    env.clear_logs();
    let out_env = env.run_xtask_local(
        &["test", "--filter", "W4", "--no-rebuild"],
        &[("E2E_HEADLESS", "0")],
    );
    assert_eq!(out_env.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 2);

    env.clear_logs();
    let out_vk = env.run_xtask_local(
        &["test", "--filter", "W4", "--no-rebuild"],
        &[(
            "VK_ICD_FILENAMES",
            "/usr/share/vulkan/icd.d/nvidia_icd.json",
        )],
    );
    assert_eq!(out_vk.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 2);

    //    (f) W2 host lockstep evidence change invalidates W2 receipt (and never runs duplicate cargo lockstep!)
    env.clear_logs();
    let out_w2_cold = env.run_xtask_local(&["test", "--filter", "W2", "--no-rebuild"], &[]);
    assert_eq!(out_w2_cold.status.code(), Some(0));
    assert!(receipts_dir.join("W2.json").is_file());
    assert!(
        !env.read_log_lines("cargo_calls.log")
            .iter()
            .any(|l| l.contains("cargo run") && l.contains("p0_lockstep_hash")),
        "warm T2 lockstep cache must prevent duplicate p0_lockstep_hash executions"
    );
    assert_eq!(
        env.read_results_json()["p0_lockstep_invocations"].as_u64(),
        Some(0)
    );

    env.clear_logs();
    let out_w2_hit = env.run_xtask_local(&["test", "--filter", "W2", "--no-rebuild"], &[]);
    assert_eq!(out_w2_hit.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 0); // W1 + W2 both reused

    env.clear_logs();
    env.prepare_lockstep_cache("hash_v2_changed");
    let out_w2_inv = env.run_xtask_local(&["test", "--filter", "W2", "--no-rebuild"], &[]);
    assert_eq!(out_w2_inv.status.code(), Some(0));
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 1); // W1 reused, W2 invalidated!

    //    (g) Stale dist fingerprint sidecar fails with exit 4 BEFORE receipt lookup!
    env.clear_logs();
    fs::write(
        env.ws.join("crates/ui-shell/src/gpu-policy.mjs"),
        "export const GPU_POLICY = 'v2-changed';\n",
    )
    .unwrap();
    let out_stale = env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(
        out_stale.status.code(),
        Some(4),
        "stale dist fingerprint must fail closed with exit 4 even with existing receipts"
    );
    assert_eq!(env.read_log_lines("browser_calls.log").len(), 0);
    // Re-warm dists for exclusion checks
    env.prepare_warm_dist("econ-rts");
    env.prepare_warm_dist("level-editor");

    // 7. Always-live exclusions: W7 (stress), L4 (visual), and --update NEVER write or reuse receipts!
    env.clear_logs();
    let out_w7_1 = env.run_xtask_local(&["test", "--filter", "W7", "--no-rebuild"], &[]);
    assert_eq!(out_w7_1.status.code(), Some(0));
    assert!(!receipts_dir.join("W7.json").exists());

    env.clear_logs();
    let out_w7_2 = env.run_xtask_local(&["test", "--filter", "W7", "--no-rebuild"], &[]);
    assert_eq!(out_w7_2.status.code(), Some(0));
    assert_eq!(
        env.read_log_lines("browser_calls.log").len(),
        1,
        "W7 must always execute live (W1 reused, W7 live)"
    );
    assert!(!receipts_dir.join("W7.json").exists());

    env.clear_logs();
    let out_l4_1 = env.run_xtask_local(&["test", "--filter", "L4", "--no-rebuild"], &[]);
    assert_eq!(out_l4_1.status.code(), Some(0));
    assert!(!receipts_dir.join("L4.json").exists());

    env.clear_logs();
    let out_l4_2 = env.run_xtask_local(&["test", "--filter", "L4", "--no-rebuild"], &[]);
    assert_eq!(out_l4_2.status.code(), Some(0));
    assert_eq!(
        env.read_log_lines("browser_calls.log").len(),
        1,
        "L4 must always execute live (L1 reused, L4 live)"
    );

    // --update must NOT reuse or write receipts even for L1
    env.clear_logs();
    let out_upd = env.run_xtask_local(&["test", "--filter", "L4", "--no-rebuild", "--update"], &[]);
    assert_eq!(out_upd.status.code(), Some(0));
    assert_eq!(
        env.read_log_lines("browser_calls.log").len(),
        2,
        "--update must run all selected browser nodes live without receipt reuse"
    );
}

#[cfg(unix)]
#[test]
fn missing_hardware_gpu_fails_closed_before_builds_even_when_valid_receipts_exist() {
    let env = MockXtaskEnv::new("missing_gpu_with_receipts");

    // First populate valid W1 and W4 receipts under working hardware probe
    let warm =
        env.run_xtask_local(&["test", "--filter", "W4", "--no-rebuild"], &[]);
    assert_eq!(warm.status.code(), Some(0));
    assert!(
        env.ws
            .join("target/xtask-cache/browser-receipts/W4.json")
            .is_file()
    );

    // Make econ-rts source stale so B2 WOULD invoke `trunk build` if builds ran!
    fs::write(
        env.ws.join("apps/econ-rts/src/main.rs"),
        "fn main() { /* stale */ }\n",
    )
    .unwrap();
    env.clear_logs();
    env.set_probe_mode("missing_gpu");

    // Probe must run ONCE before builds and before receipts, fail closed with exit 3!
    let fail = env.run_xtask_local(&["test", "--filter", "W4"], &[]);
    assert_eq!(
        fail.status.code(),
        Some(3),
        "missing hardware GPU must exit 3 (CapabilityUnavailable); stderr={}",
        String::from_utf8_lossy(&fail.stderr)
    );
    assert_eq!(env.read_log_lines("probe_calls.log").len(), 1);
    assert_eq!(
        env.read_log_lines("trunk_calls.log").len(),
        0,
        "expensive WASM builds MUST NOT run when hardware GPU probe fails"
    );
    assert_eq!(
        env.read_log_lines("browser_calls.log").len(),
        0,
        "browser nodes MUST NOT execute when hardware GPU probe fails"
    );
    let stderr = String::from_utf8_lossy(&fail.stderr);
    assert!(stderr.contains("HARDWARE_GPU_REQUIRED"));

    let results = env.read_results_json();
    let results_raw = serde_json::to_string(&results).unwrap();
    assert!(
        !results_raw.contains(&env.ws.display().to_string()),
        "results.json must not leak absolute workspace/home path"
    );
    assert_eq!(results["exit_code"].as_i64(), Some(3));
    assert_eq!(results["receipt_reused_nodes"].as_u64(), Some(0));
    assert_eq!(
        results["summary_counts"]
            .get("PASS")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        0,
        "no node may PASS via receipt reuse when hardware GPU is unavailable"
    );
    for n in results["nodes"].as_array().unwrap() {
        assert!(!n["receipt_reused"].as_bool().unwrap_or(false));
        let id = n["id"].as_str().unwrap();
        if id == "W1" || id == "W4" {
            assert_eq!(n["status"].as_str(), Some("UNAVAILABLE"));
        } else if id == "B2" {
            assert_eq!(n["status"].as_str(), Some("BLOCKED"));
            assert_eq!(n["root_cause_node_id"].as_str(), Some("hardware_gpu_probe"));
        }
    }
    let junit = env.read_junit_xml();
    assert!(junit.contains("<error "));
    assert!(junit.contains("HARDWARE_GPU_REQUIRED"));

    // Invalid / empty / unverified / legacy / incomplete / software probe JSON must ALSO fail closed with exit 3!
    for bad_mode in [
        "invalid_json",
        "empty",
        "unverified_obj",
        "legacy_json",
        "unverified_device",
        "incomplete_browser",
        "software",
    ] {
        env.clear_logs();
        env.set_probe_mode(bad_mode);
        let out = env.run_xtask_local(&["test", "--filter", "W4"], &[]);
        assert_eq!(
            out.status.code(),
            Some(3),
            "probe mode `{bad_mode}` must fail closed with exit 3"
        );
        assert_eq!(env.read_log_lines("trunk_calls.log").len(), 0);
        assert_eq!(env.read_log_lines("browser_calls.log").len(), 0);
    }

    // Probe watchdog timeout must fail closed with exit 5!
    env.clear_logs();
    env.set_probe_mode("timeout");
    let out_timeout = env.run_xtask_local(&["test", "--filter", "W4", "--timeout-secs", "1"], &[]);
    assert_eq!(
        out_timeout.status.code(),
        Some(5),
        "probe timeout must exit 5 (Timeout)"
    );
    assert_eq!(env.read_log_lines("trunk_calls.log").len(), 0);
}

#[test]
fn timing_deltas_never_treat_receipt_reuse_as_live() {
    use xtask::report::{
        compute_timing_deltas, ComparisonBaseline, HistoricalScopeBaseline, ResultsJson,
    };

    let mk_node = |id: &str, dur_ms: u64, reused: bool| xtask::dag::NodeReport {
        id: id.to_string(),
        aliases: vec![],
        description: id.to_string(),
        deps: vec![],
        status: NodeStatus::Pass,
        duration_ms: dur_ms,
        cache_hit: if reused {
            CacheFlag::Warm
        } else {
            CacheFlag::Cold
        },
        receipt_reused: reused,
        receipt_key: reused.then(|| "a".repeat(64)),
        build_fingerprint: None,
        root_cause_node_id: None,
        failure_reason: None,
        stdout_tail: String::new(),
        stderr_tail: String::new(),
        diagnostic_bundle_path: None,
        started_ms: Some(0),
        finished_ms: Some(dur_ms),
        failure_kind: None,
    };

    let current = ResultsJson {
        schema_version: 2,
        timestamp_epoch_secs: 1000,
        exit_code: 0,
        total_duration_ms: 105,
        build_fingerprints: BTreeMap::new(),
        p0_lockstep_invocations: 0,
        trunk_build_invocations: 0,
        receipt_reused_nodes: 1,
        hardware_probe: None,
        summary_counts: BTreeMap::new(),
        nodes: vec![mk_node("B2", 100, false), mk_node("W4", 5, true)],
        timing_deltas: vec![],
        isolation: None,
    };

    let prior = ResultsJson {
        schema_version: 2,
        timestamp_epoch_secs: 900,
        exit_code: 0,
        total_duration_ms: 5100,
        build_fingerprints: BTreeMap::new(),
        p0_lockstep_invocations: 0,
        trunk_build_invocations: 0,
        receipt_reused_nodes: 0,
        hardware_probe: None,
        summary_counts: BTreeMap::new(),
        nodes: vec![mk_node("B2", 100, false), mk_node("W4", 5000, false)],
        timing_deltas: vec![],
        isolation: None,
    };

    let prior_baseline = ComparisonBaseline::PriorResults(prior);
    let prior_deltas =
        compute_timing_deltas(&current, Some((Path::new("prior.json"), &prior_baseline)));
    assert_eq!(prior_deltas.len(), 1);
    let prior_cmp = &prior_deltas[0];
    assert!(!prior_cmp.comparable);
    assert_eq!(prior_cmp.delta_ms, None);
    assert!(prior_cmp
        .reason
        .as_deref()
        .unwrap_or("")
        .contains("receipt-reused"));
    assert_eq!(prior_cmp.node_deltas.len(), 1);
    assert_eq!(prior_cmp.node_deltas[0].id, "B2");

    let hist_baseline = ComparisonBaseline::HistoricalScope(HistoricalScopeBaseline {
        schema_version: 1,
        kind: "historical_scope_baseline".to_string(),
        baseline_source: "hist.json".to_string(),
        scope: "scope".to_string(),
        required_nodes: vec!["B2".to_string(), "W4".to_string()],
        wall_ms: 5100,
        note: None,
    });
    let hist_deltas =
        compute_timing_deltas(&current, Some((Path::new("hist.json"), &hist_baseline)));
    assert_eq!(hist_deltas.len(), 1);
    let hist_cmp = &hist_deltas[0];
    assert!(!hist_cmp.comparable);
    assert_eq!(hist_cmp.delta_ms, None);
    assert!(hist_cmp
        .reason
        .as_deref()
        .unwrap_or("")
        .contains("receipt-reused"));
}

#[test]
fn browser_backend_resolution_and_cli_parsing() {
    use xtask::{
        cli::build_cli,
        dag::{
            BrowserBackendArg,
            detect_wsl2,
            resolve_browser_backend_with,
        },
    };

    assert_eq!(
        resolve_browser_backend_with(BrowserBackendArg::Auto, true),
        BrowserBackend::Windows
    );
    assert_eq!(
        resolve_browser_backend_with(BrowserBackendArg::Auto, false),
        BrowserBackend::Local
    );
    assert_eq!(
        resolve_browser_backend_with(BrowserBackendArg::Local, true),
        BrowserBackend::Local
    );
    assert_eq!(
        resolve_browser_backend_with(BrowserBackendArg::Local, false),
        BrowserBackend::Local
    );
    assert_eq!(
        resolve_browser_backend_with(BrowserBackendArg::Windows, true),
        BrowserBackend::Windows
    );
    assert_eq!(
        resolve_browser_backend_with(BrowserBackendArg::Windows, false),
        BrowserBackend::Windows
    );

    let m_default =
        build_cli().try_get_matches_from(["xtask", "test"]).unwrap();
    assert_eq!(
        m_default
            .subcommand_matches("test")
            .unwrap()
            .get_one::<String>("browser-backend")
            .map(String::as_str),
        Some("auto")
    );

    for val in ["auto", "local", "windows"] {
        let m = build_cli()
            .try_get_matches_from(["xtask", "test", "--browser-backend", val])
            .unwrap();
        assert_eq!(
            m.subcommand_matches("test")
                .unwrap()
                .get_one::<String>("browser-backend")
                .map(String::as_str),
            Some(val)
        );
    }

    assert!(
        build_cli()
            .try_get_matches_from([
                "xtask",
                "test",
                "--browser-backend",
                "bogus"
            ])
            .is_err()
    );

    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let list_auto = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .current_dir(workspace_root)
        .args(["test", "--list"])
        .output()
        .unwrap();
    assert_eq!(list_auto.status.code(), Some(0));
    let expected_auto = if detect_wsl2() { "windows" } else { "local" };
    assert!(
        String::from_utf8_lossy(&list_auto.stdout).contains(&format!(
            "Browser backend: {expected_auto} (requested=auto)"
        )),
        "unexpected --list backend line: {}",
        String::from_utf8_lossy(&list_auto.stdout)
    );
}

#[test]
fn windows_probe_validation_and_capability_checks() {
    use xtask::{
        receipt::{
            HARDWARE_GPU_REQUIRED_MARKER,
            parse_and_validate_probe_output_for_backend,
        },
        workspace_dag::CapabilitySet,
    };

    let sha_upper = "ABCDEF0123456789".repeat(4);
    let sha_lower = sha_upper.to_ascii_lowercase();
    let valid_win = serde_json::json!({
        "schemaVersion": 1,
        "status": "ok",
        "marker": HARDWARE_GPU_REQUIRED_MARKER,
        "backend": "windows",
        "playwright": {
            "version": "1.50.0",
            "inputsSha256": sha_upper,
        },
        "gpu": {
            "vendor": "nvidia",
            "architecture": "ampere",
            "device": "0x2484",
            "description": "NVIDIA GeForce RTX 3070",
            "isFallbackAdapter": false,
            "deviceVerified": true
        },
        "browser": {
            "name": "chromium",
            "channel": "chromium",
            "version": "134.0.6998.35"
        },
        "platform": {
            "os": "win32",
            "arch": "x64",
            "release": "10.0.22631",
            "xvfb": false,
            "port": 54321,
            "profileDir": "C:\\Temp\\volatile-prof"
        },
        "node": {
            "version": "v22.10.0"
        },
        "launchOptions": {
            "headless": false,
            "channel": "chromium",
            "args": ["--enable-unsafe-webgpu"],
            "ignoreDefaultArgs": ["--enable-unsafe-swiftshader"]
        }
    });

    let parsed = parse_and_validate_probe_output_for_backend(
        &valid_win.to_string(),
        BrowserBackend::Windows,
    )
    .unwrap();
    assert_eq!(parsed.report.backend.as_deref(), Some("windows"));
    assert_eq!(parsed.report.playwright.as_ref().unwrap().version, "1.50.0");
    assert_eq!(
        parsed.report.playwright.as_ref().unwrap().inputs_sha256,
        sha_lower
    );
    assert_eq!(parsed.report.platform.os, "win32");
    assert!(!parsed.report.platform.xvfb);
    let serialized = serde_json::to_string(&parsed.report).unwrap();
    assert!(!serialized.contains("54321"));
    assert!(!serialized.contains("volatile-prof"));

    // Local probe validation rejects Windows backend tag
    assert!(
        parse_and_validate_probe_output_for_backend(
            &valid_win.to_string(),
            BrowserBackend::Local
        )
        .is_err()
    );

    // Windows probe fail-closed cases
    let mut bad_cases: Vec<(&str, serde_json::Value)> = Vec::new();
    let mut push_win_mut =
        |label: &'static str, mutate: fn(&mut serde_json::Value)| {
            let mut v = valid_win.clone();
            mutate(&mut v);
            bad_cases.push((label, v));
        };
    push_win_mut("missing_backend", |v| {
        v.as_object_mut().unwrap().remove("backend");
    });
    push_win_mut("wrong_backend", |v| {
        v["backend"] = serde_json::json!("local");
    });
    push_win_mut("missing_playwright", |v| {
        v.as_object_mut().unwrap().remove("playwright");
    });
    push_win_mut("empty_playwright_version", |v| {
        v["playwright"]["version"] = serde_json::json!("  ");
    });
    push_win_mut("bad_playwright_sha", |v| {
        v["playwright"]["inputsSha256"] = serde_json::json!("not-64-hex");
    });
    push_win_mut("non_win32_os", |v| {
        v["platform"]["os"] = serde_json::json!("linux");
    });
    push_win_mut("xvfb_true", |v| {
        v["platform"]["xvfb"] = serde_json::json!(true);
    });
    push_win_mut("software_gpu", |v| {
        v["gpu"]["isFallbackAdapter"] = serde_json::json!(true);
    });

    for (label, val) in bad_cases {
        assert!(
            parse_and_validate_probe_output_for_backend(
                &val.to_string(),
                BrowserBackend::Windows
            )
            .is_err(),
            "Windows probe validation must fail closed for '{label}'"
        );
    }

    // Windows capabilities require Linux node + wsl-win-runner.mjs, NOT Linux node_modules or xvfb
    let tmp = TempDir::new("win_caps");
    let needed: BTreeSet<Capability> = [
        Capability::Node,
        Capability::Playwright,
        Capability::WebGpu,
        Capability::Xvfb,
    ]
    .into_iter()
    .collect();
    let caps_missing = CapabilitySet::probe_for_backend(
        &tmp.path,
        &needed,
        BrowserBackend::Windows,
    );
    assert!(!caps_missing.available.contains(&Capability::Playwright));
    assert!(
        caps_missing
            .reasons
            .get(&Capability::Playwright)
            .unwrap()
            .contains("WIN_TOOLING_REQUIRED")
    );
    assert!(caps_missing.available.contains(&Capability::Xvfb));

    let runner = tmp.path.join("apps/level-editor/e2e/wsl-win-runner.mjs");
    fs::create_dir_all(runner.parent().unwrap()).unwrap();
    fs::write(&runner, "// wrapper\n").unwrap();
    let caps_ok = CapabilitySet::probe_for_backend(
        &tmp.path,
        &needed,
        BrowserBackend::Windows,
    );
    assert!(caps_ok.available.contains(&Capability::Playwright));
    assert!(caps_ok.available.contains(&Capability::WebGpu));
    assert!(caps_ok.available.contains(&Capability::Xvfb));
}

#[cfg(unix)]
#[test]
fn windows_backend_routing_env_receipts_scenarios_and_fail_closed_exits() {
    let env = MockXtaskEnv::new("windows_backend");
    // Remove Linux node_modules completely so we prove Windows backend never depends on it!
    fs::remove_dir_all(env.ws.join("apps/level-editor/e2e/node_modules"))
        .unwrap();
    fs::write(
        env.ws.join("apps/level-editor/e2e/wsl-win-runner.mjs"),
        "// wsl-win-runner v1\n",
    )
    .unwrap();

    // Override `node` stub to behave as `wsl-win-runner.mjs` when routed through it,
    // recording exact CLI args and forwarded env vars (`CTX_EXPECTED_BUILD_FINGERPRINT`, `CTX_LOCKSTEP_CACHE_FILE`).
    write_executable_script(
        &env.bin_dir.join("node"),
        r#"#!/bin/sh
if [ "$1" = "--version" ]; then
  echo "v22.10.0-mock"
  exit 0
fi
if [ "$1" != "apps/level-editor/e2e/wsl-win-runner.mjs" ]; then
  echo "UNEXPECTED_DIRECT_NODE_CALL: $*" >&2
  exit 99
fi
if [ "$2" = "--mode" ] && [ "$3" = "probe" ]; then
  echo "$*" >> "$MOCK_STATE_DIR/win_probe_calls.log"
  MODE="ok"
  if [ -f "$MOCK_STATE_DIR/probe_mode" ]; then
    MODE="$(cat "$MOCK_STATE_DIR/probe_mode")"
  fi
  case "$MODE" in
    ok)
      echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","backend":"windows","playwright":{"version":"1.50.0","inputsSha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"gpu":{"vendor":"nvidia","architecture":"ampere","device":"0x2484","description":"NVIDIA GeForce RTX 3070","isFallbackAdapter":false,"deviceVerified":true},"browser":{"name":"chromium","channel":"chromium","version":"134.0.6998.35"},"platform":{"os":"win32","arch":"x64","release":"10.0.22631","xvfb":false,"port":49152},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"channel":"chromium","args":["--enable-unsafe-webgpu"],"ignoreDefaultArgs":["--enable-unsafe-swiftshader"]}}'
      exit 0
      ;;
    pw_v2)
      echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","backend":"windows","playwright":{"version":"1.50.0","inputsSha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},"gpu":{"vendor":"nvidia","architecture":"ampere","device":"0x2484","description":"NVIDIA GeForce RTX 3070","isFallbackAdapter":false,"deviceVerified":true},"browser":{"name":"chromium","channel":"chromium","version":"134.0.6998.35"},"platform":{"os":"win32","arch":"x64","release":"10.0.22631","xvfb":false},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"channel":"chromium","args":["--enable-unsafe-webgpu"],"ignoreDefaultArgs":["--enable-unsafe-swiftshader"]}}'
      exit 0
      ;;
    win_tooling)
      echo 'WIN_TOOLING_REQUIRED: isolated Windows Playwright not installed' >&2
      exit 3
      ;;
    loopback)
      echo 'LOOPBACK_UNREACHABLE: Windows Chromium cannot reach WSL2 127.0.0.1' >&2
      exit 3
      ;;
    gpu)
      echo 'HARDWARE_GPU_REQUIRED: Windows adapter is WARP software fallback' >&2
      exit 3
      ;;
    timeout)
      sleep 5
      exit 0
      ;;
  esac
fi

echo "$*" >> "$MOCK_STATE_DIR/win_test_calls.log"
echo "ARGS=$*|FP=${CTX_EXPECTED_BUILD_FINGERPRINT:-NONE}|LS=${CTX_LOCKSTEP_CACHE_FILE:-NONE}" >> "$MOCK_STATE_DIR/win_env_calls.log"
exit 0
"#,
    );

    let out = env.run_xtask(
        &[
            "test",
            "--browser-backend",
            "windows",
            "--filter",
            "W2,W3,L1,L4",
            "--no-rebuild",
        ],
        &[],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "Windows backend W2,W3,L1,L4 failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    let probe_calls = env.read_log_lines("win_probe_calls.log");
    assert_eq!(probe_calls.len(), 1);
    assert_eq!(
        probe_calls[0],
        "apps/level-editor/e2e/wsl-win-runner.mjs --mode probe --script apps/level-editor/e2e/probe-hardware.mjs"
    );

    let test_calls = env.read_log_lines("win_test_calls.log");
    assert!(test_calls.iter().any(|l| {
        l == "apps/level-editor/e2e/wsl-win-runner.mjs --mode test --app econ-rts --script apps/econ-rts/e2e/verify-boot.mjs --"
    }));
    assert!(test_calls.iter().any(|l| {
        l == "apps/level-editor/e2e/wsl-win-runner.mjs --mode test --app econ-rts --script apps/econ-rts/e2e/verify-behavioral.mjs --"
    }));
    assert!(test_calls.iter().any(|l| {
        l == "apps/level-editor/e2e/wsl-win-runner.mjs --mode test --app econ-rts --script apps/econ-rts/e2e/verify-behavioral.mjs -- --group picking"
    }));
    assert!(test_calls.iter().any(|l| {
        l == "apps/level-editor/e2e/wsl-win-runner.mjs --mode test --app level-editor --script apps/level-editor/e2e/verify-behavioral.mjs -- --only T1"
    }));
    assert!(test_calls.iter().any(|l| {
        l == "apps/level-editor/e2e/wsl-win-runner.mjs --mode test --app level-editor --script apps/level-editor/e2e/verify-visual-baseline.mjs --"
    }));
    assert!(!test_calls.iter().any(|l| l.contains("--build")));

    // Verify strict W2 CTX_LOCKSTEP_CACHE_FILE (Linux path) and CTX_EXPECTED_BUILD_FINGERPRINT
    let env_calls = env.read_log_lines("win_env_calls.log");
    let w2_line = env_calls
        .iter()
        .find(|l| l.contains("verify-behavioral.mjs --|"))
        .expect("W2 call recorded");
    assert!(w2_line.contains("FP=") && !w2_line.contains("FP=NONE"));
    assert!(w2_line.contains("target/xtask-cache/lockstep/"));
    let w3_line = env_calls
        .iter()
        .find(|l| l.contains("--group picking"))
        .expect("W3 call recorded");
    assert!(
        w3_line.contains("LS=NONE"),
        "only W2 receives CTX_LOCKSTEP_CACHE_FILE"
    );

    // Verify results.json hardware_probe includes mandatory Windows fields & strips volatile port
    let res = env.read_results_json();
    assert_eq!(res["hardware_probe"]["backend"].as_str(), Some("windows"));
    assert_eq!(
        res["hardware_probe"]["playwright"]["version"].as_str(),
        Some("1.50.0")
    );
    assert_eq!(
        res["hardware_probe"]["playwright"]["inputsSha256"].as_str(),
        Some(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        )
    );
    assert_eq!(
        res["hardware_probe"]["platform"]["os"].as_str(),
        Some("win32")
    );
    assert_eq!(
        res["hardware_probe"]["platform"]["xvfb"].as_bool(),
        Some(false)
    );
    assert!(res["hardware_probe"]["platform"].get("port").is_none());

    // Warm repeat: W1, W2, W3, L1 reuse receipts; ONLY L4 runs live!
    env.clear_logs();
    let _ = fs::remove_file(env.state_dir.join("win_probe_calls.log"));
    let _ = fs::remove_file(env.state_dir.join("win_test_calls.log"));
    let out_warm = env.run_xtask(
        &[
            "test",
            "--browser-backend",
            "windows",
            "--filter",
            "W2,W3,L1,L4",
            "--no-rebuild",
        ],
        &[
            ("DISPLAY", ":999"),
            ("QA_SCREENSHOT_DIR", "/tmp/qa-volatile"),
        ],
    );
    assert_eq!(out_warm.status.code(), Some(0));
    assert_eq!(env.read_log_lines("win_probe_calls.log").len(), 1);
    let warm_tests = env.read_log_lines("win_test_calls.log");
    assert_eq!(warm_tests.len(), 1);
    assert!(warm_tests[0].contains("verify-visual-baseline.mjs"));
    assert_eq!(
        env.read_results_json()["receipt_reused_nodes"].as_u64(),
        Some(4)
    );

    // Changing Windows playwright inputsSha256 invalidates Windows receipts!
    let _ = fs::remove_file(env.state_dir.join("win_test_calls.log"));
    env.set_probe_mode("pw_v2");
    let out_pw2 = env.run_xtask(
        &[
            "test",
            "--browser-backend",
            "windows",
            "--filter",
            "W3",
            "--no-rebuild",
        ],
        &[],
    );
    assert_eq!(out_pw2.status.code(), Some(0));
    assert_eq!(env.read_log_lines("win_test_calls.log").len(), 2); // W1 + W3 live

    // Changing wsl-win-runner.mjs invalidates W1/W3 receipts without forcing WASM rebuild
    let _ = fs::remove_file(env.state_dir.join("win_test_calls.log"));
    fs::write(
        env.ws.join("apps/level-editor/e2e/wsl-win-runner.mjs"),
        "// wsl-win-runner v2\n",
    )
    .unwrap();
    let out_wrap_edit = env.run_xtask(
        &[
            "test",
            "--browser-backend",
            "windows",
            "--filter",
            "W3",
            "--no-rebuild",
        ],
        &[],
    );
    assert_eq!(out_wrap_edit.status.code(), Some(0));
    assert_eq!(env.read_log_lines("trunk_calls.log").len(), 0);
    assert_eq!(env.read_log_lines("win_test_calls.log").len(), 2); // W1 + W3 invalidated!

    // --force-rerun runs Windows nodes live without running trunk build
    let _ = fs::remove_file(env.state_dir.join("win_test_calls.log"));
    let out_force = env.run_xtask(
        &[
            "test",
            "--browser-backend",
            "windows",
            "--filter",
            "W3",
            "--force-rerun",
        ],
        &[],
    );
    assert_eq!(out_force.status.code(), Some(0));
    assert_eq!(env.read_log_lines("trunk_calls.log").len(), 0);
    assert_eq!(env.read_log_lines("win_test_calls.log").len(), 2);

    // L4 --update forwards -- --update
    let _ = fs::remove_file(env.state_dir.join("win_test_calls.log"));
    let out_l4_upd = env.run_xtask(
        &[
            "test",
            "--browser-backend",
            "windows",
            "--filter",
            "L4",
            "--no-rebuild",
            "--update",
        ],
        &[],
    );
    assert_eq!(out_l4_upd.status.code(), Some(0));
    let l4_upd_calls = env.read_log_lines("win_test_calls.log");
    assert!(l4_upd_calls.iter().any(|l| {
        l == "apps/level-editor/e2e/wsl-win-runner.mjs --mode test --app level-editor --script apps/level-editor/e2e/verify-visual-baseline.mjs -- --update"
    }));

    // Fail-closed capability exit 3 markers (WIN_TOOLING_REQUIRED, LOOPBACK_UNREACHABLE, HARDWARE_GPU_REQUIRED)
    for (mode, expected_marker) in [
        ("win_tooling", "WIN_TOOLING_REQUIRED"),
        ("loopback", "LOOPBACK_UNREACHABLE"),
        ("gpu", "HARDWARE_GPU_REQUIRED"),
    ] {
        let _ = fs::remove_file(env.state_dir.join("win_test_calls.log"));
        env.clear_logs();
        env.set_probe_mode(mode);
        let fail_out = env.run_xtask(
            &["test", "--browser-backend", "windows", "--filter", "W3"],
            &[],
        );
        assert_eq!(fail_out.status.code(), Some(3), "mode {mode} must exit 3");
        assert_eq!(env.read_log_lines("trunk_calls.log").len(), 0);
        assert_eq!(env.read_log_lines("win_test_calls.log").len(), 0);
        assert!(
            String::from_utf8_lossy(&fail_out.stderr).contains(expected_marker)
        );
    }

    // Probe timeout -> exit 5
    env.set_probe_mode("timeout");
    let timeout_out = env.run_xtask(
        &[
            "test",
            "--browser-backend",
            "windows",
            "--filter",
            "W3",
            "--timeout-secs",
            "1",
        ],
        &[],
    );
    assert_eq!(timeout_out.status.code(), Some(5));

    // Stale dist -> exit 4
    env.set_probe_mode("ok");
    fs::write(
        env.ws.join("apps/econ-rts/src/main.rs"),
        "fn main() { /* stale */ }\n",
    )
    .unwrap();
    let stale_out = env.run_xtask(
        &[
            "test",
            "--browser-backend",
            "windows",
            "--filter",
            "W3",
            "--no-rebuild",
        ],
        &[],
    );
    assert_eq!(stale_out.status.code(), Some(4));

    // Direct browser ScenarioCommand routing through Windows wrapper via run_single_scenario_with_backend
    let scenario_log = env.state_dir.join("scenario_wrapper.json");
    fs::write(
        env.ws.join("apps/level-editor/e2e/wsl-win-runner.mjs"),
        format!(
            "import fs from 'node:fs';\nfs.writeFileSync({}, JSON.stringify({{ argv: process.argv.slice(2), fp: process.env.CTX_EXPECTED_BUILD_FINGERPRINT }}));\n",
            serde_json::to_string(&scenario_log.display().to_string()).unwrap()
        ),
    )
    .unwrap();
    let browser_sc = xtask::workspace_dag::ScenarioCommand {
        canonical_id: "mock_browser_scenario",
        aliases: &[],
        description: "mock browser scenario",
        program: "node",
        args: &[
            "apps/econ-rts/e2e/verify-behavioral.mjs",
            "--group",
            "picking",
        ],
        cwd_rel: ".",
        required_capabilities: &[
            Capability::Node,
            Capability::Playwright,
            Capability::WebGpu,
        ],
        app_target: Some("econ-rts"),
    };
    let sc_caps: BTreeSet<Capability> =
        browser_sc.required_capabilities.iter().copied().collect();
    let caps = xtask::workspace_dag::CapabilitySet::probe_for_backend(
        &env.ws,
        &sc_caps,
        BrowserBackend::Windows,
    );
    let (sc_res, _) = xtask::isolation::run_single_scenario_with_backend(
        &env.ws,
        &caps,
        &browser_sc,
        Duration::from_secs(5),
        Some("deadbeef".to_string()),
        BrowserBackend::Windows,
    );
    assert_eq!(
        sc_res.status,
        NodeStatus::Pass,
        "browser scenario failed: {:?}",
        sc_res.failure_reason
    );
    let recorded: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&scenario_log).unwrap())
            .unwrap();
    assert_eq!(
        recorded["argv"],
        serde_json::json!([
            "--mode",
            "test",
            "--app",
            "econ-rts",
            "--script",
            "apps/econ-rts/e2e/verify-behavioral.mjs",
            "--",
            "--group",
            "picking"
        ])
    );
    assert_eq!(recorded["fp"].as_str(), Some("deadbeef"));
}

#[cfg(unix)]
#[test]
fn windows_wrapper_sigterm_grace_and_xtask_signal_propagation() {
    let env = MockXtaskEnv::new("win_sigterm_grace");
    fs::remove_dir_all(env.ws.join("apps/level-editor/e2e/node_modules"))
        .unwrap();
    fs::write(
        env.ws.join("apps/level-editor/e2e/wsl-win-runner.mjs"),
        "// wsl-win-runner v1\n",
    )
    .unwrap();

    // 1. Watchdog timeout gives Windows wrapper 3s SIGTERM grace (vs 80ms normal) so a 250ms cleanup finishes before SIGKILL.
    write_executable_script(
        &env.bin_dir.join("node"),
        r#"#!/bin/sh
if [ "$1" = "apps/level-editor/e2e/wsl-win-runner.mjs" ] && [ "$2" = "--mode" ] && [ "$3" = "probe" ]; then
  echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","backend":"windows","playwright":{"version":"1.50.0","inputsSha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"gpu":{"vendor":"nvidia","architecture":"ampere","device":"0x2484","description":"NVIDIA GeForce RTX 3070","isFallbackAdapter":false,"deviceVerified":true},"browser":{"name":"chromium","channel":"chromium","version":"134.0.6998.35"},"platform":{"os":"win32","arch":"x64","release":"10.0.22631","xvfb":false},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"channel":"chromium","args":["--enable-unsafe-webgpu"],"ignoreDefaultArgs":["--enable-unsafe-swiftshader"]}}'
  exit 0
fi
trap 'sleep 0.25; echo "GRACEFUL_CLEANUP_OK" > "$MOCK_STATE_DIR/grace_cleanup.txt"; exit 0' TERM
echo "$$" > "$MOCK_STATE_DIR/child.pid"
while true; do sleep 0.05; done
"#,
    );

    let out_grace = env.run_xtask(
        &[
            "test",
            "--browser-backend",
            "windows",
            "--filter",
            "W1",
            "--no-rebuild",
            "--timeout-secs",
            "1",
        ],
        &[],
    );
    assert_eq!(out_grace.status.code(), Some(5));
    assert_eq!(
        fs::read_to_string(env.state_dir.join("grace_cleanup.txt"))
            .unwrap()
            .trim(),
        "GRACEFUL_CLEANUP_OK",
        "Windows wrapper must receive >80ms (3s) SIGTERM grace to complete cleanup before SIGKILL"
    );

    // 2. SIGTERM and SIGINT sent directly to xtask propagate to its isolated child process group cleanly.
    for (sig, expected_code, tag) in [
        (libc::SIGTERM, 143, "sigterm"),
        (libc::SIGINT, 130, "sigint"),
    ] {
        let _ = fs::remove_file(env.state_dir.join("child.pid"));
        let _ = fs::remove_file(env.state_dir.join("prop_cleanup.txt"));
        write_executable_script(
            &env.bin_dir.join("node"),
            r#"#!/bin/sh
if [ "$1" = "apps/level-editor/e2e/wsl-win-runner.mjs" ] && [ "$2" = "--mode" ] && [ "$3" = "probe" ]; then
  echo '{"schemaVersion":1,"status":"ok","marker":"HARDWARE_GPU_REQUIRED","backend":"windows","playwright":{"version":"1.50.0","inputsSha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"gpu":{"vendor":"nvidia","architecture":"ampere","device":"0x2484","description":"NVIDIA GeForce RTX 3070","isFallbackAdapter":false,"deviceVerified":true},"browser":{"name":"chromium","channel":"chromium","version":"134.0.6998.35"},"platform":{"os":"win32","arch":"x64","release":"10.0.22631","xvfb":false},"node":{"version":"v22.10.0"},"launchOptions":{"headless":false,"channel":"chromium","args":["--enable-unsafe-webgpu"],"ignoreDefaultArgs":["--enable-unsafe-swiftshader"]}}'
  exit 0
fi
trap 'sleep 0.15; echo "PROPAGATED_OK" > "$MOCK_STATE_DIR/prop_cleanup.txt"; exit 0' TERM
echo "$$" > "$MOCK_STATE_DIR/child.pid"
while true; do sleep 0.05; done
"#,
        );

        let orig_path = std::env::var("PATH").unwrap_or_default();
        let path_env = format!("{}:{orig_path}", env.bin_dir.display());
        let mut child = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .current_dir(&env.ws)
            .args([
                "test",
                "--browser-backend",
                "windows",
                "--filter",
                "W1",
                "--no-rebuild",
            ])
            .env("PATH", path_env)
            .env("MOCK_STATE_DIR", &env.state_dir)
            .spawn()
            .unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let wrapper_pid: i32 = loop {
            if let Ok(raw) = fs::read_to_string(env.state_dir.join("child.pid"))
            {
                if let Ok(pid) = raw.trim().parse::<i32>() {
                    break pid;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{tag}: timed out waiting for child wrapper pid"
            );
            std::thread::sleep(Duration::from_millis(10));
        };

        unsafe {
            libc::kill(child.id() as libc::pid_t, sig);
        }

        let status = child.wait().unwrap();
        assert_eq!(
            status.code(),
            Some(expected_code),
            "{tag}: expected xtask exit {expected_code}"
        );
        assert_eq!(
            fs::read_to_string(env.state_dir.join("prop_cleanup.txt"))
                .unwrap()
                .trim(),
            "PROPAGATED_OK",
            "{tag}: xtask must propagate termination to its isolated child process group"
        );
        // Ensure child wrapper process is dead (reaped, no orphan).
        let alive = unsafe { libc::kill(wrapper_pid as libc::pid_t, 0) } == 0;
        assert!(
            !alive,
            "{tag}: wrapper process {wrapper_pid} must not remain orphaned"
        );
    }
}
