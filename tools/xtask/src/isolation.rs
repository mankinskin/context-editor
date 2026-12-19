//! Automated finite-sample isolation verifier (`--check-isolation`):
//! - 1 A–B–A equivalence sequence (3 runs)
//! - 5 orderings: [forward, reverse, 0xA11CE, 0xB0B0, 0xCAFE]
//! - Focused single-scenario runs (`worker_harvest_proof`, `valley_pointer_suite`, `level_editor_gizmo_undo`)
//! - Strictly `retries = 0`

use std::{
    collections::BTreeMap,
    path::Path,
    time::{
        Duration,
        Instant,
    },
};

use crate::{
    dag::{
        BrowserBackend,
        CacheFlag,
        Capability,
        ExitCode,
        NodeExecutionResult,
        NodeFailureKind,
        NodeReport,
        NodeStatus,
    },
    process::{
        CommandSpec,
        DEFAULT_SIGTERM_GRACE,
        WINDOWS_WRAPPER_SIGTERM_GRACE,
        interrupted_signal,
        run_command_with_watchdog,
        run_command_with_watchdog_grace,
        tail_lines,
    },
    receipt::{
        HARDWARE_GPU_REQUIRED_MARKER,
        LOOPBACK_UNREACHABLE_MARKER,
        WIN_TOOLING_REQUIRED_MARKER,
    },
    report::{
        IsolationOrderingEntry,
        IsolationRunEntry,
        IsolationSummary,
    },
    workspace_dag::{
        CapabilitySet,
        ScenarioCommand,
        resolve_isolated_scenario,
        windows_test_args,
    },
};

pub const ISOLATION_SEEDS: [u64; 3] = [0xA11CE, 0xB0B0, 0xCAFE];

/// Deterministic SplitMix64 PRNG for seeded scenario orderings.
fn splitmix64_next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

pub fn deterministic_shuffle<T: Clone>(items: &[T], seed: u64) -> Vec<T> {
    let mut out = items.to_vec();
    let mut rng = seed;
    for i in (1..out.len()).rev() {
        let j = (splitmix64_next(&mut rng) as usize) % (i + 1);
        out.swap(i, j);
    }
    out
}

pub fn build_five_orderings(scenarios: &[&'static str]) -> Vec<(String, String, Vec<&'static str>)> {
    let forward = scenarios.to_vec();
    let mut reverse = scenarios.to_vec();
    reverse.reverse();

    let mut orderings = vec![
        ("forward".to_string(), "forward".to_string(), forward),
        ("reverse".to_string(), "reverse".to_string(), reverse),
    ];
    for seed in ISOLATION_SEEDS {
        let shuffled = deterministic_shuffle(scenarios, seed);
        orderings.push((
            format!("seed_0x{seed:X}"),
            format!("0x{seed:X}"),
            shuffled,
        ));
    }
    orderings
}

pub fn run_single_scenario(
    workspace_root: &Path,
    capabilities: &CapabilitySet,
    scenario: &ScenarioCommand,
    timeout: Duration,
    fingerprint: Option<String>,
) -> (NodeExecutionResult, Duration) {
    run_single_scenario_with_backend(
        workspace_root,
        capabilities,
        scenario,
        timeout,
        fingerprint,
        BrowserBackend::Local,
    )
}

pub fn run_single_scenario_with_backend(
    workspace_root: &Path,
    capabilities: &CapabilitySet,
    scenario: &ScenarioCommand,
    timeout: Duration,
    fingerprint: Option<String>,
    backend: BrowserBackend,
) -> (NodeExecutionResult, Duration) {
    let missing = capabilities.missing_for(scenario.required_capabilities);
    if !missing.is_empty() {
        let msg = missing
            .iter()
            .map(|(c, r)| format!("{}: {r}", c.label()))
            .collect::<Vec<_>>()
            .join("; ");
        return (
            NodeExecutionResult::fail(
                NodeFailureKind::Unavailable,
                format!("missing required capability: {msg}"),
                fingerprint,
                String::new(),
                String::new(),
            ),
            Duration::ZERO,
        );
    }

    let is_browser_scenario = scenario.required_capabilities.iter().any(|c| {
        matches!(
            c,
            Capability::Wasm32Target
                | Capability::Playwright
                | Capability::WebGpu
        )
    });

    let mut env = BTreeMap::new();
    if is_browser_scenario {
        if let Some(ref hex) = fingerprint {
            env.insert(
                "CTX_EXPECTED_BUILD_FINGERPRINT".to_string(),
                hex.clone(),
            );
        }
    }

    let (program, args, cwd, sigterm_grace) = if is_browser_scenario
        && backend == BrowserBackend::Windows
        && scenario.program == "node"
        && !scenario.args.is_empty()
    {
        let app = scenario.app_target.unwrap_or("level-editor");
        let leaf_script = scenario.args[0];
        let leaf_args: Vec<String> =
            scenario.args[1..].iter().map(|s| s.to_string()).collect();
        (
            "node".to_string(),
            windows_test_args(app, leaf_script, &leaf_args),
            workspace_root.to_path_buf(),
            WINDOWS_WRAPPER_SIGTERM_GRACE,
        )
    } else {
        (
            scenario.program.to_string(),
            scenario.args.iter().map(|s| s.to_string()).collect(),
            workspace_root.join(scenario.cwd_rel),
            DEFAULT_SIGTERM_GRACE,
        )
    };

    let spec = CommandSpec {
        program,
        args,
        cwd,
        env,
        timeout,
    };
    let t0 = Instant::now();
    match run_command_with_watchdog_grace(&spec, sigterm_grace) {
        Ok(out) if out.interrupted => (
            NodeExecutionResult::fail(
                NodeFailureKind::Fail,
                format!(
                    "scenario '{}' interrupted by termination signal",
                    scenario.canonical_id
                ),
                fingerprint,
                out.stdout,
                out.stderr,
            ),
            t0.elapsed(),
        ),
        Ok(out) if out.timed_out => (
            NodeExecutionResult::fail(
                NodeFailureKind::WatchdogTimeout,
                format!(
                    "scenario '{}' timed out after {}ms",
                    scenario.canonical_id,
                    timeout.as_millis()
                ),
                fingerprint,
                out.stdout,
                out.stderr,
            ),
            t0.elapsed(),
        ),
        Ok(out) if out.success() => (
            NodeExecutionResult {
                status: NodeStatus::Pass,
                cache_hit: CacheFlag::None,
                receipt_reused: false,
                receipt_key: None,
                build_fingerprint: fingerprint,
                failure_reason: None,
                stdout: out.stdout,
                stderr: out.stderr,
                failure_kind: None,
            },
            out.duration,
        ),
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
            (
                NodeExecutionResult::fail(
                    kind,
                    format!(
                        "scenario '{}' exited with code {:?}",
                        scenario.canonical_id, out.exit_code
                    ),
                    fingerprint,
                    out.stdout,
                    out.stderr,
                ),
                out.duration,
            )
        }
        Err(e) => (
            NodeExecutionResult::fail(
                NodeFailureKind::Fail,
                e.to_string(),
                fingerprint,
                String::new(),
                String::new(),
            ),
            t0.elapsed(),
        ),
    }
}

pub fn run_isolation_suite(
    workspace_root: &Path,
    capabilities: &CapabilitySet,
    timeout: Duration,
) -> (ExitCode, Duration, Vec<NodeReport>, IsolationSummary) {
    let suite_start = Instant::now();
    let scenario_ids = [
        "worker_harvest_proof",
        "valley_pointer_suite",
        "level_editor_gizmo_undo",
    ];
    let scenarios: Vec<&'static ScenarioCommand> = scenario_ids
        .iter()
        .map(|id| resolve_isolated_scenario(id).expect("known scenario"))
        .collect();

    let mut reports = Vec::new();
    let mut aba_runs = Vec::new();
    let mut orderings_out = Vec::new();
    let mut focused_runs = Vec::new();
    let mut failures = 0usize;
    let mut total_runs = 0usize;
    let mut worst_exit = ExitCode::AllPassed;

    // Pre-compile the 3 test binaries once so isolation timings measure execution cleanly.
    let prebuild = CommandSpec {
        program: "cargo".to_string(),
        args: vec![
            "test", "--no-run",
            "-p", "econ-rts", "--test", "worker_harvest_proof", "--test", "valley_pointer_suite",
            "-p", "level-editor", "--test", "level_editor_gizmo_undo",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        cwd: workspace_root.to_path_buf(),
        env: BTreeMap::new(),
        timeout,
    };
    let _ = run_command_with_watchdog(&prebuild);

    // 1. A-B-A Equivalence (3 runs): worker_harvest_proof -> level_editor_gizmo_undo -> worker_harvest_proof
    let aba_plan = [
        ("aba_1_A", scenarios[0]),
        ("aba_2_B", scenarios[2]),
        ("aba_3_A", scenarios[0]),
    ];
    let mut aba_pass_lines: Vec<String> = Vec::new();
    for (label, sc) in aba_plan {
        if interrupted_signal().is_some() {
            break;
        }
        total_runs += 1;
        let (res, dur) = run_single_scenario(workspace_root, capabilities, sc, timeout, None);
        record_failure(&res, &mut failures, &mut worst_exit);
        let passed_summary = extract_test_result_line(&res.stdout);
        if label != "aba_2_B" {
            aba_pass_lines.push(passed_summary.clone());
        }
        aba_runs.push(IsolationRunEntry {
            label: label.to_string(),
            scenario: sc.canonical_id.to_string(),
            status: res.status,
            duration_ms: dur.as_millis() as u64,
            state_hash: Some(passed_summary),
            detail: res.failure_reason.clone(),
        });
        reports.push(to_node_report(label, sc.description, &res, dur));
    }
    if aba_pass_lines.len() == 2 && aba_pass_lines[0] != aba_pass_lines[1] {
        failures += 1;
        if worst_exit == ExitCode::AllPassed {
            worst_exit = ExitCode::TestFailed;
        }
    }

    // 2. 5 Orderings: [forward, reverse, 0xA11CE, 0xB0B0, 0xCAFE]
    let orderings = build_five_orderings(&scenario_ids);
    for (name, seed_str, ordered_ids) in orderings {
        if interrupted_signal().is_some() {
            break;
        }
        let ord_start = Instant::now();
        let mut ord_status = NodeStatus::Pass;
        let mut ord_detail: Option<String> = None;
        let mut ord_kind = None;
        let mut stdout_acc = String::new();
        let mut stderr_acc = String::new();

        for id in &ordered_ids {
            total_runs += 1;
            let sc = resolve_isolated_scenario(id).expect("known scenario");
            let (res, _) = run_single_scenario(workspace_root, capabilities, sc, timeout, None);
            stdout_acc.push_str(&format!("[{id}]\n{}\n", tail_lines(&res.stdout, 10)));
            stderr_acc.push_str(&format!("[{id}]\n{}\n", tail_lines(&res.stderr, 10)));
            if res.status != NodeStatus::Pass {
                record_failure(&res, &mut failures, &mut worst_exit);
                ord_status = res.status;
                ord_kind = res.failure_kind;
                ord_detail = Some(format!(
                    "ordering '{name}' failed at '{id}': {}",
                    res.failure_reason.unwrap_or_default()
                ));
                break;
            }
        }
        let dur = ord_start.elapsed();
        orderings_out.push(IsolationOrderingEntry {
            name: name.clone(),
            seed: seed_str,
            scenarios: ordered_ids.iter().map(|s| s.to_string()).collect(),
            status: ord_status,
            duration_ms: dur.as_millis() as u64,
            detail: ord_detail.clone(),
        });
        reports.push(NodeReport {
            id: format!("iso_{name}"),
            aliases: vec![],
            description: format!("Isolation ordering {name}: {}", ordered_ids.join(" -> ")),
            deps: vec![],
            status: ord_status,
            duration_ms: dur.as_millis() as u64,
            cache_hit: CacheFlag::None,
            receipt_reused: false,
            receipt_key: None,
            build_fingerprint: None,
            root_cause_node_id: None,
            failure_reason: ord_detail,
            stdout_tail: tail_lines(&stdout_acc, 40),
            stderr_tail: tail_lines(&stderr_acc, 40),
            diagnostic_bundle_path: None,
            started_ms: None,
            finished_ms: None,
            failure_kind: ord_kind,
        });
    }

    // 3. Focused single-scenario runs (1 isolated run per scenario, retries = 0)
    for sc in scenarios {
        if interrupted_signal().is_some() {
            break;
        }
        total_runs += 1;
        let label = format!("focused_{}", sc.canonical_id);
        let (res, dur) = run_single_scenario(workspace_root, capabilities, sc, timeout, None);
        record_failure(&res, &mut failures, &mut worst_exit);
        focused_runs.push(IsolationRunEntry {
            label: label.clone(),
            scenario: sc.canonical_id.to_string(),
            status: res.status,
            duration_ms: dur.as_millis() as u64,
            state_hash: Some(extract_test_result_line(&res.stdout)),
            detail: res.failure_reason.clone(),
        });
        reports.push(to_node_report(&label, sc.description, &res, dur));
    }

    let summary = IsolationSummary {
        aba_runs,
        orderings: orderings_out,
        focused_runs,
        failures,
        total_runs,
        seeds: vec![
            "forward".to_string(),
            "reverse".to_string(),
            "0xA11CE".to_string(),
            "0xB0B0".to_string(),
            "0xCAFE".to_string(),
        ],
    };

    (worst_exit, suite_start.elapsed(), reports, summary)
}

fn record_failure(
    res: &NodeExecutionResult,
    failures: &mut usize,
    worst_exit: &mut ExitCode,
) {
    if res.status == NodeStatus::Pass {
        return;
    }
    *failures += 1;
    let code = match res.failure_kind {
        Some(NodeFailureKind::StaleFingerprint) => ExitCode::StaleFingerprint,
        Some(NodeFailureKind::WatchdogTimeout) => ExitCode::WatchdogTimeout,
        Some(NodeFailureKind::Unavailable) => ExitCode::CapabilityUnavailable,
        _ => ExitCode::TestFailed,
    };
    if (code as i32) > (*worst_exit as i32) {
        *worst_exit = code;
    }
}

fn to_node_report(
    id: &str,
    desc: &str,
    res: &NodeExecutionResult,
    dur: Duration,
) -> NodeReport {
    NodeReport {
        id: id.to_string(),
        aliases: vec![],
        description: desc.to_string(),
        deps: vec![],
        status: res.status,
        duration_ms: dur.as_millis() as u64,
        cache_hit: res.cache_hit,
        receipt_reused: res.receipt_reused,
        receipt_key: res.receipt_key.clone(),
        build_fingerprint: res.build_fingerprint.clone(),
        root_cause_node_id: None,
        failure_reason: res.failure_reason.clone(),
        stdout_tail: tail_lines(&res.stdout, 40),
        stderr_tail: tail_lines(&res.stderr, 40),
        diagnostic_bundle_path: None,
        started_ms: None,
        finished_ms: None,
        failure_kind: res.failure_kind,
    }
}

fn extract_test_result_line(stdout: &str) -> String {
    stdout
        .lines()
        .find(|l| l.contains("test result:"))
        .map(|l| {
            // Strip "; finished in X.XXs" so A1 vs A2 comparison is deterministic.
            l.split("; finished in")
                .next()
                .unwrap_or(l)
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}
