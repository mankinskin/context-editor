//! Clap CLI definition and top-level dispatch for `cargo xtask`.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};

use clap::{
    parser::ValueSource,
    Arg,
    ArgAction,
    Command,
};

use crate::{
    dag::{
        BrowserBackend,
        BrowserBackendArg,
        CacheFlag,
        Capability,
        DagGraph,
        DagRunSummary,
        ExitCode,
        NodeFailureKind,
        NodeReport,
        NodeStatus,
        ResourceBudget,
        SelectionMode,
        compute_exit_code,
        execute_dag,
        resolve_browser_backend,
    },
    fingerprint::{
        FingerprintConfig,
        compute_build_fingerprint,
        verify_dist_fingerprint,
    },
    isolation::{
        run_isolation_suite,
        run_single_scenario_with_backend,
    },
    receipt::{
        HARDWARE_GPU_REQUIRED_MARKER,
        HardwareProbeReport,
        WIN_TOOLING_REQUIRED_MARKER,
        invalidate_receipt,
        is_receipt_eligible_node,
        run_hardware_gpu_probe_for_backend,
    },
    report::{
        load_comparison_baseline, print_terminal_summary_with_deltas, write_reports_full,
        ComparisonBaseline, IsolationSummary,
    },
    workspace_dag::{
        build_workspace_dag_nodes,
        resolve_isolated_scenario,
        CapabilitySet,
        RunnerOptions,
        ScenarioCommand,
        WorkspaceExecutor,
        ISOLATED_SCENARIOS,
    },
};

pub fn build_cli() -> Command {
    Command::new("xtask")
        .about("Context Editor fingerprinted build cache, DAG test runner, and isolation verifier")
        .subcommand_required(false)
        .arg_required_else_help(true)
        .subcommand(test_subcommand())
        .subcommand(
            Command::new("fingerprint")
                .about("Compute or verify content-addressed SHA-256 build fingerprint")
                .arg(
                    Arg::new("target")
                        .long("target-app")
                        .default_value("econ-rts")
                        .help("Target app or crate (econ-rts, level-editor, sim-core, workspace)"),
                )
                .arg(
                    Arg::new("profile")
                        .long("profile")
                        .default_value("dev"),
                )
                .arg(
                    Arg::new("target-triple")
                        .long("target")
                        .default_value("wasm32-unknown-unknown"),
                )
                .arg(
                    Arg::new("verify")
                        .long("verify")
                        .action(ArgAction::SetTrue)
                        .help("Verify apps/<target>/dist/.build-fingerprint.json (exits 4 on stale/mismatch)"),
                ),
        )
}

fn test_subcommand() -> Command {
    Command::new("test")
        .about("Run the interaction testing DAG (default: headless Rust B1,T1..T10; pass --browser for non-opt-in browser nodes, --all for everything)")
        .arg(
            Arg::new("filter")
                .long("filter")
                .action(ArgAction::Append)
                .help("Comma-separated or repeated node IDs/aliases (exact transitive prerequisite closure; never broadened)"),
        )
        .arg(
            Arg::new("scenario")
                .long("scenario")
                .help("Run one isolated scenario with zero prior state"),
        )
        .arg(
            Arg::new("check-isolation")
                .long("check-isolation")
                .action(ArgAction::SetTrue)
                .help("Run 1 A-B-A (3 runs), 5 orderings, and focused single-scenario runs (retries=0)"),
        )
        .arg(
            Arg::new("update")
                .long("update")
                .action(ArgAction::SetTrue)
                .help("Forward --update to verify-visual-baseline.mjs, allow missing baseline creation, and disable receipts"),
        )
        .arg(
            Arg::new("report-dir")
                .long("report-dir")
                .default_value("target/xtask-reports")
                .help("Directory for results.json and junit.xml"),
        )
        .arg(
            Arg::new("compare-results")
                .long("compare-results")
                .value_name("PATH")
                .help("Compare measured live wall-clock timing against an explicit prior results.json or historical scope baseline JSON"),
        )
        .arg(
            Arg::new("no-rebuild")
                .long("no-rebuild")
                .visible_alias("require-fresh-fingerprint")
                .action(ArgAction::SetTrue)
                .help("Do not run trunk build; verify dist/.build-fingerprint.json matches source sha256 (exits 4 on mismatch; independent of --force-rerun)"),
        )
        .arg(
            Arg::new("force-rerun")
                .long("force-rerun")
                .action(ArgAction::SetTrue)
                .help("Invalidate and bypass browser pass receipts so selected browser nodes execute live (independent of --no-rebuild)"),
        )
        .arg(
            Arg::new("profile")
                .long("profile")
                .default_value("dev"),
        )
        .arg(
            Arg::new("features")
                .long("features")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("target")
                .long("target")
                .default_value("host"),
        )
        .arg(
            Arg::new("jobs")
                .long("jobs")
                .short('j')
                .value_parser(clap::value_parser!(usize)),
        )
        .arg(
            Arg::new("browser")
                .long("browser")
                .action(ArgAction::SetTrue)
                .conflicts_with("headless-only")
                .help("Include non-opt-in browser DAG nodes (B1,T1..T10,B2,W1..W4,B3,L1..L3,B4,G1,B5,R1,B6,S1); requires hardware WebGPU"),
        )
        .arg(
            Arg::new("all")
                .long("all")
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["headless-only", "filter", "scenario", "check-isolation"])
                .help("Run all DAG nodes including browser and opt-in L4 (equivalent to --browser --include-opt-in)"),
        )
        .arg(
            Arg::new("include-opt-in")
                .long("include-opt-in")
                .action(ArgAction::SetTrue)
                .help("Include opt-in DAG nodes (L4); alone selects all non-opt-in + opt-in nodes (explicit --filter still narrows)"),
        )
        .arg(
            Arg::new("headless-only")
                .long("headless-only")
                .visible_alias("rust-only")
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["browser", "all"])
                .help("Select only headless Rust L1/in-process DAG nodes (B1,T1..T10; same as bare `cargo xtask test`)"),
        )
        .arg(
            Arg::new("timeout-secs")
                .long("timeout-secs")
                .default_value("300")
                .value_parser(clap::value_parser!(u64))
                .help("Per-node watchdog timeout in seconds (default 300; W2 defaults to 600 unless explicitly set)"),
        )
        .arg(
            Arg::new("browser-backend")
                .long("browser-backend")
                .default_value("auto")
                .value_parser(["auto", "local", "windows"])
                .help("Browser execution backend (auto selects windows on WSL2, otherwise local)"),
        )
        .arg(
            Arg::new("list")
                .long("list")
                .action(ArgAction::SetTrue)
                .help("List DAG nodes, selection modes, and isolated scenarios (no probes or builds)"),
        )
}

pub fn find_workspace_root() -> anyhow::Result<PathBuf> {
    let mut cur = std::env::current_dir()?;
    loop {
        let cargo_toml = cur.join("Cargo.toml");
        if cargo_toml.is_file() {
            if let Ok(text) = std::fs::read_to_string(&cargo_toml) {
                if text.contains("[workspace]") {
                    return Ok(cur);
                }
            }
        }
        if !cur.pop() {
            return Err(anyhow::anyhow!(
                "could not locate workspace root Cargo.toml from current directory"
            ));
        }
    }
}

pub fn run_from_args<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let mut raw_args: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
    if let Some(first) = raw_args.get(1).and_then(|s| s.to_str()) {
        if first.starts_with('-') && first != "-h" && first != "--help" && first != "-V" && first != "--version" {
            raw_args.insert(1, std::ffi::OsString::from("test"));
        }
    }
    let cli = build_cli();
    let matches = match cli.try_get_matches_from(raw_args) {
        Ok(m) => m,
        Err(err) => {
            let code = if matches!(
                err.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) {
                let _ = err.print();
                ExitCode::AllPassed
            } else {
                let _ = err.print();
                ExitCode::InvalidCliOrDag
            };
            return code;
        }
    };

    let workspace_root = match find_workspace_root() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("xtask error: {e}");
            return ExitCode::InvalidCliOrDag;
        }
    };

    if let Some(sub) = matches.subcommand_matches("fingerprint") {
        let target = sub.get_one::<String>("target").unwrap();
        let profile = sub.get_one::<String>("profile").unwrap();
        let target_triple = sub.get_one::<String>("target-triple").unwrap();
        let verify = sub.get_flag("verify");
        let cfg = FingerprintConfig::for_target(target, profile, &[], target_triple);
        let computed = match compute_build_fingerprint(&workspace_root, &cfg) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("fingerprint error: {e}");
                return ExitCode::InvalidCliOrDag;
            }
        };
        println!("{}  ({} files, target={})", computed.hex, computed.file_count, target);
        if verify {
            let app_dir = workspace_root.join("apps").join(target);
            if let Err(e) = verify_dist_fingerprint(&app_dir, &computed) {
                eprintln!("STALE_FINGERPRINT: {e}");
                return ExitCode::StaleFingerprint;
            }
            println!("Verified dist/.build-fingerprint.json matches {}", computed.hex);
        }
        return ExitCode::AllPassed;
    }

    let Some(sub) = matches.subcommand_matches("test") else {
        return ExitCode::InvalidCliOrDag;
    };

    run_test_subcommand(&workspace_root, sub)
}

fn run_test_subcommand(
    workspace_root: &Path,
    sub: &clap::ArgMatches,
) -> ExitCode {
    let browser_backend_arg =
        match sub.get_one::<String>("browser-backend").map(String::as_str) {
            Some("auto") | None => BrowserBackendArg::Auto,
            Some("local") => BrowserBackendArg::Local,
            Some("windows") => BrowserBackendArg::Windows,
            Some(other) => {
                eprintln!("Invalid --browser-backend '{other}'");
                return ExitCode::InvalidCliOrDag;
            },
        };
    let browser_backend = resolve_browser_backend(browser_backend_arg);

    let nodes = build_workspace_dag_nodes(workspace_root);
    let graph = match DagGraph::validate_and_build(nodes) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("DAG validation error: {e}");
            return ExitCode::InvalidCliOrDag;
        }
    };

    if sub.get_flag("list") {
        let all = sub.get_flag("all");
        let browser = sub.get_flag("browser") || all;
        let include_opt_in = sub.get_flag("include-opt-in") || all;
        let headless_only = sub.get_flag("headless-only");
        let filters: Vec<String> = sub
            .get_many::<String>("filter")
            .map(|vals| vals.cloned().collect())
            .unwrap_or_default();
        let selected = match graph.select_nodes(
            &filters,
            SelectionMode {
                browser,
                include_opt_in,
                headless_only,
            },
        ) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Invalid CLI/DAG selection: {e}");
                return ExitCode::InvalidCliOrDag;
            }
        };
        let ordered_selected: Vec<&str> = graph
            .nodes
            .iter()
            .filter(|n| selected.contains(&n.id))
            .map(|n| n.id.as_str())
            .collect();

        println!("Selection modes: (bare)/--headless-only = headless Rust; --browser = +WASM/browser; --all/--include-opt-in = +L4; --filter = exact closure; --force-rerun = bypass receipts");
        println!(
            "Browser backend: {} (requested={})",
            browser_backend.as_str(),
            sub.get_one::<String>("browser-backend")
                .map(String::as_str)
                .unwrap_or("auto")
        );
        println!(
            "Selected for current flags ({}): {}",
            ordered_selected.len(),
            ordered_selected.join(", ")
        );
        println!("\nDAG Nodes:");
        for n in &graph.nodes {
            let tag = if n.headless_rust {
                "default/headless"
            } else if n.is_browser_execution() {
                match (n.opt_in, is_receipt_eligible_node(&n.id)) {
                    (false, true) => "browser, receipt",
                    (false, false) => "browser, always-live",
                    (true, true) => "browser, opt-in, receipt",
                    (true, false) => "browser, opt-in, always-live",
                }
            } else {
                "wasm-build"
            };
            println!(
                "  {:<4} {:<30} deps={:<16} [{}]  — {}",
                n.id,
                n.aliases.first().map(String::as_str).unwrap_or(""),
                format!("{:?}", n.deps),
                tag,
                n.description
            );
        }
        println!("\nIsolated Scenarios (--scenario):");
        for s in ISOLATED_SCENARIOS {
            println!("  {:<25} aliases={:?}  — {}", s.canonical_id, s.aliases, s.description);
        }
        return ExitCode::AllPassed;
    }

    let report_dir_raw = sub.get_one::<String>("report-dir").unwrap();
    let report_dir = if Path::new(report_dir_raw).is_absolute() {
        PathBuf::from(report_dir_raw)
    } else {
        workspace_root.join(report_dir_raw)
    };
    let timeout = Duration::from_secs(*sub.get_one::<u64>("timeout-secs").unwrap());
    let timeout_explicit = sub.value_source("timeout-secs") == Some(ValueSource::CommandLine);
    let profile = sub.get_one::<String>("profile").unwrap().clone();
    let target_triple = sub.get_one::<String>("target").unwrap().clone();
    let features: Vec<String> = sub
        .get_many::<String>("features")
        .map(|vals| {
            vals.flat_map(|v| v.split(','))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let no_rebuild = sub.get_flag("no-rebuild");
    let force_rerun = sub.get_flag("force-rerun");
    let update = sub.get_flag("update");
    let all = sub.get_flag("all");
    let browser = sub.get_flag("browser") || all;
    let include_opt_in = sub.get_flag("include-opt-in") || all;
    let headless_only = sub.get_flag("headless-only");
    let check_isolation = sub.get_flag("check-isolation");
    let scenario_opt = sub.get_one::<String>("scenario");
    let compare_results_opt = sub.get_one::<String>("compare-results");
    let filters: Vec<String> = sub
        .get_many::<String>("filter")
        .map(|vals| vals.cloned().collect())
        .unwrap_or_default();

    let prior_results = match compare_results_opt {
        Some(raw) => {
            let p = Path::new(raw);
            let resolved = if p.is_absolute() || p.exists() {
                p.to_path_buf()
            } else {
                workspace_root.join(p)
            };
            let display_path = relative_display_path(workspace_root, &resolved);
            match load_comparison_baseline(&resolved) {
                Ok(parsed) => Some((display_path, parsed)),
                Err(e) => {
                    eprintln!("compare-results error: {e}");
                    return ExitCode::InvalidCliOrDag;
                }
            }
        }
        None => None,
    };
    let prior_ref = prior_results.as_ref().map(|(p, r)| (p.as_path(), r));

    // 1. `--check-isolation` mode (headless Rust only; zero Playwright/GPU probe, zero receipts)
    if check_isolation {
        let iso_caps: BTreeSet<Capability> = [Capability::Cargo].into_iter().collect();
        let capabilities = CapabilitySet::probe_for(workspace_root, &iso_caps);
        let (exit_code, total_duration, reports, iso_summary) =
            run_isolation_suite(workspace_root, &capabilities, timeout);
        let summary = DagRunSummary {
            exit_code,
            total_duration,
            reports,
        };
        let mut fps = BTreeMap::new();
        for target in ["econ-rts", "level-editor"] {
            let cfg = FingerprintConfig::for_target(target, &profile, &features, &target_triple);
            if let Ok(f) = compute_build_fingerprint(workspace_root, &cfg) {
                fps.insert(format!("{target}@{target_triple}"), f.hex);
            }
        }
        println!(
            "\nIsolation Proof: failures={}/{}, seeds={:?}",
            iso_summary.failures, iso_summary.total_runs, iso_summary.seeds
        );
        emit_reports(
            &report_dir,
            &summary,
            fps,
            0,
            0,
            Some(iso_summary),
            prior_ref,
            None,
        );
        return exit_code;
    }

    // 2. `--scenario <id>` isolated single-scenario mode (never uses browser pass receipts)
    if let Some(sc_id) = scenario_opt {
        let Some(sc) = resolve_isolated_scenario(sc_id) else {
            eprintln!(
                "unknown --scenario '{sc_id}'. Available: {}",
                ISOLATED_SCENARIOS
                    .iter()
                    .map(|s| s.canonical_id)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            return ExitCode::InvalidCliOrDag;
        };

        let sc_caps: BTreeSet<Capability> =
            sc.required_capabilities.iter().copied().collect();
        let capabilities = CapabilitySet::probe_for_backend(
            workspace_root,
            &sc_caps,
            browser_backend,
        );

        let is_browser_scenario = sc.required_capabilities.iter().any(|c| {
            matches!(
                c,
                Capability::Wasm32Target
                    | Capability::Playwright
                    | Capability::WebGpu
            )
        });
        let sc_triple = if is_browser_scenario {
            "wasm32-unknown-unknown"
        } else {
            target_triple.as_str()
        };

        let mut hardware_probe_report = None;
        if is_browser_scenario {
            let probe_prereqs: &[Capability] = match browser_backend {
                BrowserBackend::Local => &[
                    Capability::Node,
                    Capability::Playwright,
                    Capability::Xvfb,
                ],
                BrowserBackend::Windows =>
                    &[Capability::Node, Capability::Playwright],
            };
            let missing = capabilities.missing_for(probe_prereqs);
            if !missing.is_empty() {
                let marker = match browser_backend {
                    BrowserBackend::Local => HARDWARE_GPU_REQUIRED_MARKER,
                    BrowserBackend::Windows => WIN_TOOLING_REQUIRED_MARKER,
                };
                let reason = format!(
                    "{marker}: missing required browser runtime capability before hardware GPU probe: {}",
                    missing
                        .iter()
                        .map(|(c, r)| format!("{}: {r}", c.label()))
                        .collect::<Vec<_>>()
                        .join("; ")
                );
                eprintln!("{reason}");
                let report = scenario_report(
                    sc,
                    NodeStatus::Unavailable,
                    Some(Duration::ZERO),
                    None,
                    Some(reason),
                    "",
                    "",
                    Some(NodeFailureKind::Unavailable),
                );
                let summary = DagRunSummary {
                    exit_code: ExitCode::CapabilityUnavailable,
                    total_duration: Duration::ZERO,
                    reports: vec![report],
                };
                emit_reports(
                    &report_dir,
                    &summary,
                    BTreeMap::new(),
                    0,
                    0,
                    None,
                    prior_ref,
                    None,
                );
                return ExitCode::CapabilityUnavailable;
            }

            let probe_start = Instant::now();
            match run_hardware_gpu_probe_for_backend(
                workspace_root,
                timeout,
                browser_backend,
            ) {
                Ok(p) => hardware_probe_report = Some(p.report),
                Err(fail) => {
                    let dur = probe_start.elapsed();
                    eprintln!("{}", fail.reason);
                    let status = match fail.kind {
                        NodeFailureKind::Unavailable => NodeStatus::Unavailable,
                        _ => NodeStatus::Fail,
                    };
                    let report = scenario_report(
                        sc,
                        status,
                        Some(dur),
                        None,
                        Some(fail.reason),
                        &fail.stdout,
                        &fail.stderr,
                        Some(fail.kind),
                    );
                    let exit_code = compute_exit_code(&[report.clone()]);
                    let summary = DagRunSummary {
                        exit_code,
                        total_duration: dur,
                        reports: vec![report],
                    };
                    emit_reports(
                        &report_dir,
                        &summary,
                        BTreeMap::new(),
                        0,
                        0,
                        None,
                        prior_ref,
                        None,
                    );
                    return exit_code;
                }
            }
        }

        let mut fps = BTreeMap::new();
        let fp = match sc.app_target {
            Some(target) => {
                let cfg = FingerprintConfig::for_target(target, &profile, &features, sc_triple);
                match compute_build_fingerprint(workspace_root, &cfg) {
                    Ok(c) => {
                        fps.insert(format!("{target}@{sc_triple}"), c.hex.clone());
                        Some(c)
                    }
                    Err(e) => {
                        eprintln!("fingerprint error: {e}");
                        return ExitCode::InvalidCliOrDag;
                    }
                }
            }
            None => None,
        };

        // Only browser/WASM scenarios consume apps/<target>/dist/.build-fingerprint.json.
        if no_rebuild && is_browser_scenario {
            if let (Some(target), Some(ref wasm_fp)) = (sc.app_target, &fp) {
                let app_dir = workspace_root.join("apps").join(target);
                if let Err(e) = verify_dist_fingerprint(&app_dir, wasm_fp) {
                    eprintln!("STALE_FINGERPRINT: {e}");
                    let report = scenario_report(
                        sc,
                        NodeStatus::Fail,
                        None,
                        Some(wasm_fp.hex.clone()),
                        Some(e.to_string()),
                        "",
                        "",
                        Some(NodeFailureKind::StaleFingerprint),
                    );
                    let summary = DagRunSummary {
                        exit_code: ExitCode::StaleFingerprint,
                        total_duration: Duration::ZERO,
                        reports: vec![report],
                    };
                    emit_reports(
                        &report_dir,
                        &summary,
                        fps,
                        0,
                        0,
                        None,
                        prior_ref,
                        hardware_probe_report,
                    );
                    return ExitCode::StaleFingerprint;
                }
            }
        }

        let (res, dur) = run_single_scenario_with_backend(
            workspace_root,
            &capabilities,
            sc,
            timeout,
            fp.as_ref().map(|f| f.hex.clone()),
            browser_backend,
        );
        let exit_code = match res.failure_kind {
            Some(NodeFailureKind::StaleFingerprint) => ExitCode::StaleFingerprint,
            Some(NodeFailureKind::WatchdogTimeout) => ExitCode::WatchdogTimeout,
            Some(NodeFailureKind::Unavailable) => ExitCode::CapabilityUnavailable,
            Some(NodeFailureKind::Fail) => ExitCode::TestFailed,
            None => ExitCode::AllPassed,
        };
        let report = scenario_report(
            sc,
            res.status,
            Some(dur),
            res.build_fingerprint,
            res.failure_reason,
            &res.stdout,
            &res.stderr,
            res.failure_kind,
        );
        let summary = DagRunSummary {
            exit_code,
            total_duration: dur,
            reports: vec![report],
        };
        emit_reports(
            &report_dir,
            &summary,
            fps,
            0,
            0,
            None,
            prior_ref,
            hardware_probe_report,
        );
        return exit_code;
    }

    // 3. DAG mode with static pre-flight checks BEFORE probing/building/launching browsers
    let selection_mode = SelectionMode {
        browser,
        include_opt_in,
        headless_only,
    };
    let selected = match graph.select_nodes(&filters, selection_mode) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("DAG selection error: {e}");
            return ExitCode::InvalidCliOrDag;
        }
    };

    if let Err(e) = graph.validate_selected_baselines(&selected, update) {
        eprintln!("Pre-flight baseline check failed:\n{e}");
        return ExitCode::InvalidCliOrDag;
    }

    // Probe ONLY capabilities required by the selected nodes (headless runs never touch Playwright/GPU/Trunk).
    let needed_caps = graph.required_capabilities_for(&selected);
    let capabilities = CapabilitySet::probe_for_backend(
        workspace_root,
        &needed_caps,
        browser_backend,
    );
    let diag_dir = report_dir.join("diagnostics");

    // 4. Hardware GPU probe ONCE before any expensive builds or receipt lookups when browser execution is selected.
    let hardware_probe = if graph.selected_requires_browser(&selected) {
        let probe_prereqs: &[Capability] = match browser_backend {
            BrowserBackend::Local =>
                &[Capability::Node, Capability::Playwright, Capability::Xvfb],
            BrowserBackend::Windows =>
                &[Capability::Node, Capability::Playwright],
        };
        let missing = capabilities.missing_for(probe_prereqs);
        if !missing.is_empty() {
            let marker = match browser_backend {
                BrowserBackend::Local => HARDWARE_GPU_REQUIRED_MARKER,
                BrowserBackend::Windows => WIN_TOOLING_REQUIRED_MARKER,
            };
            let reason = format!(
                "{marker}: missing required browser runtime capability before hardware GPU probe: {}",
                missing
                    .iter()
                    .map(|(c, r)| format!("{}: {r}", c.label()))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            return fail_fast_browser_probe(
                workspace_root,
                &graph,
                &selected,
                &report_dir,
                &diag_dir,
                prior_ref,
                NodeFailureKind::Unavailable,
                reason,
                String::new(),
                String::new(),
                Duration::ZERO,
            );
        }

        let probe_start = Instant::now();
        match run_hardware_gpu_probe_for_backend(
            workspace_root,
            timeout,
            browser_backend,
        ) {
            Ok(probe) => Some(probe),
            Err(fail) => {
                return fail_fast_browser_probe(
                    workspace_root,
                    &graph,
                    &selected,
                    &report_dir,
                    &diag_dir,
                    prior_ref,
                    fail.kind,
                    fail.reason,
                    fail.stdout,
                    fail.stderr,
                    probe_start.elapsed(),
                );
            }
        }
    } else {
        None
    };

    // Under `--force-rerun` (after hardware probe succeeds), invalidate prior receipts for all selected
    // receipt-eligible nodes up front so an interruption or upstream failure cannot leave stale hits.
    if force_rerun && !update {
        for id in &selected {
            if is_receipt_eligible_node(id) {
                invalidate_receipt(workspace_root, id);
            }
        }
    }

    let hardware_probe_report = hardware_probe.as_ref().map(|p| p.report.clone());

    let opts = RunnerOptions {
        workspace_root: workspace_root.to_path_buf(),
        profile,
        features,
        target_triple,
        no_rebuild,
        force_rerun,
        update_baselines: update,
        timeout,
        timeout_explicit,
        browser_backend,
        hardware_probe,
    };
    let executor = Arc::new(WorkspaceExecutor::new(opts, capabilities));
    let budget = match sub.get_one::<usize>("jobs") {
        Some(&n) => ResourceBudget::with_cpus(n),
        None => ResourceBudget::default(),
    };
    let summary = execute_dag(
        &graph,
        &selected,
        budget,
        Arc::clone(&executor) as Arc<dyn crate::dag::NodeExecutor>,
        Some(&diag_dir),
    );

    let p0_count = executor.p0_lockstep_invocations.load(Ordering::SeqCst);
    let trunk_count = executor.trunk_build_invocations.load(Ordering::SeqCst);
    let fps = executor.fingerprint_map();

    emit_reports(
        &report_dir,
        &summary,
        fps,
        p0_count,
        trunk_count,
        None,
        prior_ref,
        hardware_probe_report,
    );
    summary.exit_code
}

fn relative_display_path(workspace_root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(workspace_root)
        .map(Path::to_path_buf)
        .unwrap_or_else(|_| {
            path.file_name()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("unknown"))
        })
}

#[allow(clippy::too_many_arguments)]
fn scenario_report(
    sc: &ScenarioCommand,
    status: NodeStatus,
    dur: Option<Duration>,
    build_fingerprint: Option<String>,
    failure_reason: Option<String>,
    stdout: &str,
    stderr: &str,
    failure_kind: Option<NodeFailureKind>,
) -> NodeReport {
    let dur_ms = dur.map(|d| d.as_millis() as u64);
    NodeReport {
        id: sc.canonical_id.to_string(),
        aliases: sc.aliases.iter().map(|s| s.to_string()).collect(),
        description: sc.description.to_string(),
        deps: vec![],
        status,
        duration_ms: dur_ms.unwrap_or(0),
        cache_hit: CacheFlag::None,
        receipt_reused: false,
        receipt_key: None,
        build_fingerprint,
        root_cause_node_id: None,
        failure_reason,
        stdout_tail: crate::process::tail_lines(stdout, 40),
        stderr_tail: crate::process::tail_lines(stderr, 40),
        diagnostic_bundle_path: None,
        started_ms: dur_ms.map(|_| 0),
        finished_ms: dur_ms,
        failure_kind,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_reports(
    report_dir: &Path,
    summary: &DagRunSummary,
    build_fingerprints: BTreeMap<String, String>,
    p0_lockstep_invocations: usize,
    trunk_build_invocations: usize,
    isolation: Option<IsolationSummary>,
    prior_ref: Option<(&Path, &ComparisonBaseline)>,
    hardware_probe: Option<HardwareProbeReport>,
) {
    let deltas = match write_reports_full(
        report_dir,
        summary,
        build_fingerprints,
        p0_lockstep_invocations,
        trunk_build_invocations,
        isolation,
        prior_ref,
        hardware_probe,
    ) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("failed to write reports: {e}");
            Vec::new()
        }
    };
    print_terminal_summary_with_deltas(
        summary,
        report_dir,
        p0_lockstep_invocations,
        trunk_build_invocations,
        &deltas,
    );
}

#[allow(clippy::too_many_arguments)]
fn fail_fast_browser_probe(
    workspace_root: &Path,
    graph: &DagGraph,
    selected: &BTreeSet<String>,
    report_dir: &Path,
    diag_dir: &Path,
    prior_ref: Option<(&Path, &ComparisonBaseline)>,
    kind: NodeFailureKind,
    reason: String,
    stdout: String,
    stderr: String,
    elapsed: Duration,
) -> ExitCode {
    eprintln!("{reason}");
    let _ = std::fs::create_dir_all(diag_dir);
    let diag_file = diag_dir.join("hardware_gpu_probe.log");
    let diag_body = format!(
        "PROBE: hardware_gpu_probe\nKIND: {:?}\nREASON: {}\n\n--- STDOUT ---\n{}\n\n--- STDERR ---\n{}\n",
        kind, reason, stdout, stderr
    );
    let diag_path = std::fs::write(&diag_file, diag_body).ok().map(|()| {
        relative_display_path(workspace_root, &diag_file)
            .display()
            .to_string()
    });

    let browser_status = match kind {
        NodeFailureKind::Unavailable => NodeStatus::Unavailable,
        _ => NodeStatus::Fail,
    };
    let stdout_tail = crate::process::tail_lines(&stdout, 40);
    let stderr_tail = crate::process::tail_lines(&stderr, 40);

    let reports: Vec<NodeReport> = graph
        .nodes
        .iter()
        .map(|node| {
            if !selected.contains(&node.id) {
                NodeReport::for_node(node, NodeStatus::Skipped)
            } else if node.is_browser_execution() {
                let mut rep = NodeReport::for_node(node, browser_status);
                rep.failure_reason = Some(reason.clone());
                rep.stdout_tail = stdout_tail.clone();
                rep.stderr_tail = stderr_tail.clone();
                rep.diagnostic_bundle_path = diag_path.clone();
                rep.failure_kind = Some(kind);
                rep
            } else {
                let mut rep = NodeReport::for_node(node, NodeStatus::Blocked);
                rep.root_cause_node_id = Some("hardware_gpu_probe".to_string());
                rep.failure_reason = Some(format!("aborted before builds/receipts: {reason}"));
                rep.diagnostic_bundle_path = diag_path.clone();
                rep
            }
        })
        .collect();

    let exit_code = compute_exit_code(&reports);
    let summary = DagRunSummary {
        exit_code,
        total_duration: elapsed,
        reports,
    };
    emit_reports(
        report_dir,
        &summary,
        BTreeMap::new(),
        0,
        0,
        None,
        prior_ref,
        None,
    );
    exit_code
}
