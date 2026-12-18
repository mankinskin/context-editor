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
