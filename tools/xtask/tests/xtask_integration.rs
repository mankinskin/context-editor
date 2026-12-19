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
        Arc,
        Mutex,
    },
    time::{
        Duration,
        SystemTime,
        UNIX_EPOCH,
    },
};

use xtask::{
    dag::{
        execute_dag,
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

#[test]
fn dag_static_validation_rejects_cycles_duplicates_unknown_deps_and_missing_baselines() {
    let base_node = |id: &str, deps: Vec<&str>| NodeSpec {
        id: id.to_string(),
        aliases: vec![],
        description: id.to_string(),
        deps: deps.into_iter().map(String::from).collect(),
        resources: ResourceRequest::default(),
        required_capabilities: vec![],
        opt_in: false,
        headless_rust: true,
        required_baseline_files: vec![],
    };

    // Cycle
    let err_cycle = DagGraph::validate_and_build(vec![
        base_node("A", vec!["B"]),
        base_node("B", vec!["A"]),
    ])
    .unwrap_err();
    assert!(err_cycle.to_string().contains("cycle"));

    // Duplicate ID
    let err_dup = DagGraph::validate_and_build(vec![
        base_node("A", vec![]),
        base_node("A", vec![]),
    ])
    .unwrap_err();
    assert!(err_dup.to_string().contains("duplicate"));

    // Unknown dep
    let err_dep = DagGraph::validate_and_build(vec![base_node("A", vec!["NOPE"])]).unwrap_err();
    assert!(err_dep.to_string().contains("unknown prerequisite"));

    // Missing visual baseline without --update
    let tmp = TempDir::new("baselines");
    let missing_png = tmp.path.join("missing.png");
    let mut vis_node = base_node("L4", vec![]);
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
    let node = |id: &str, deps: Vec<&str>| NodeSpec {
        id: id.to_string(),
        aliases: vec![],
        description: id.to_string(),
        deps: deps.into_iter().map(String::from).collect(),
        resources: ResourceRequest::default(),
        required_capabilities: vec![],
        opt_in: false,
        headless_rust: true,
        required_baseline_files: vec![],
    };

    let graph = DagGraph::validate_and_build(vec![
        node("A_root", vec![]),
        node("A_mid", vec!["A_root"]),
        node("A_leaf", vec!["A_mid"]),
        node("B_root", vec![]),
        node("B_leaf", vec!["B_root"]),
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
    let node = |id: &str, deps: Vec<&str>| NodeSpec {
        id: id.to_string(),
        aliases: vec![],
        description: id.to_string(),
        deps: deps.into_iter().map(String::from).collect(),
        resources: ResourceRequest::default(),
        required_capabilities: vec![],
        opt_in: false,
        headless_rust: true,
        required_baseline_files: vec![],
    };
    let graph = DagGraph::validate_and_build(vec![
        node("B1", vec![]),
        node("T1", vec!["B1"]),
    ])
    .unwrap();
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
    let e2e_dir = tmp.path.join("e2e");
    let lib_dir = e2e_dir.join("lib");
    let baselines_dir = e2e_dir.join("baselines");
    fs::create_dir_all(&lib_dir).unwrap();
    fs::create_dir_all(&baselines_dir).unwrap();

    fs::copy(
        workspace_root.join("apps/level-editor/e2e/verify-visual-baseline.mjs"),
        e2e_dir.join("verify-visual-baseline.mjs"),
    )
    .unwrap();
    fs::copy(
        workspace_root.join("apps/level-editor/e2e/lib/harness.mjs"),
        lib_dir.join("harness.mjs"),
    )
    .unwrap();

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
    let _ = AtomicUsize::new(0).load(Ordering::SeqCst);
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
            update_baselines: false,
            timeout: Duration::from_secs(30),
            timeout_explicit: false,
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
    use xtask::dag::{
        DagRunSummary,
        NodeReport,
    };
    use xtask::report::{
        load_comparison_baseline,
        write_reports_with_comparison,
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
    use xtask::cli::build_cli;
    use xtask::workspace_dag::{
        CapabilitySet,
        RunnerOptions,
        WorkspaceExecutor,
        W2_DEFAULT_TIMEOUT_SECS,
        W7_DEFAULT_TIMEOUT_SECS,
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
            update_baselines: false,
            timeout: Duration::from_secs(300),
            timeout_explicit: false,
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
            update_baselines: false,
            timeout: Duration::from_secs(900),
            timeout_explicit: true,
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
            update_baselines: false,
            timeout: Duration::from_secs(15),
            timeout_explicit: true,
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
