//! Clap CLI definition and top-level dispatch for `cargo xtask`.

use std::{
    collections::BTreeMap,
    path::{
        Path,
        PathBuf,
    },
    sync::{
        atomic::Ordering,
        Arc,
    },
    time::Duration,
};

use clap::{
    parser::ValueSource,
    Arg,
    ArgAction,
    Command,
};

use crate::{
    dag::{
        execute_dag,
        CacheFlag,
        Capability,
        DagGraph,
        DagRunSummary,
        ExitCode,
        NodeReport,
        NodeStatus,
        ResourceBudget,
    },
    fingerprint::{
        compute_build_fingerprint,
        verify_dist_fingerprint,
        FingerprintConfig,
    },
    isolation::{
        run_isolation_suite,
        run_single_scenario,
    },
    report::{
        load_comparison_baseline,
        print_terminal_summary_with_deltas,
        write_reports_with_comparison,
    },
    workspace_dag::{
        build_workspace_dag_nodes,
        resolve_isolated_scenario,
        CapabilitySet,
        RunnerOptions,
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
        .about("Run the interaction testing DAG, single isolated scenario, or isolation verifier")
        .arg(
            Arg::new("filter")
                .long("filter")
                .action(ArgAction::Append)
                .help("Comma-separated or repeated node IDs/aliases (expands transitive prerequisite closure)"),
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
                .help("Forward --update to verify-visual-baseline.mjs and allow missing baseline creation"),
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
                .help("Compare measured wall-clock timing against an explicit prior results.json or historical scope baseline JSON"),
        )
        .arg(
            Arg::new("no-rebuild")
                .long("no-rebuild")
                .visible_alias("require-fresh-fingerprint")
                .action(ArgAction::SetTrue)
                .help("Do not run trunk build; verify dist/.build-fingerprint.json matches source sha256 (exits 4 on mismatch)"),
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
            Arg::new("include-opt-in")
                .long("include-opt-in")
                .action(ArgAction::SetTrue)
                .help("Include opt-in DAG nodes (W7, L4)"),
        )
        .arg(
            Arg::new("headless-only")
                .long("headless-only")
                .visible_alias("rust-only")
                .action(ArgAction::SetTrue)
                .help("Select only headless Rust L1/in-process DAG nodes"),
        )
        .arg(
            Arg::new("timeout-secs")
                .long("timeout-secs")
                .default_value("300")
                .value_parser(clap::value_parser!(u64))
                .help("Per-node watchdog timeout in seconds (default 300; W2 and W7 default to 600 unless explicitly set)"),
        )
        .arg(
            Arg::new("list")
                .long("list")
                .action(ArgAction::SetTrue)
                .help("List DAG nodes and isolated scenarios"),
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

fn run_test_subcommand(workspace_root: &Path, sub: &clap::ArgMatches) -> ExitCode {
    let nodes = build_workspace_dag_nodes(workspace_root);
    let graph = match DagGraph::validate_and_build(nodes) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("DAG validation error: {e}");
            return ExitCode::InvalidCliOrDag;
        }
    };

    if sub.get_flag("list") {
        println!("DAG Nodes:");
        for n in &graph.nodes {
            let opt = if n.opt_in { " [opt-in]" } else { "" };
            println!(
                "  {:<4} {:<30} deps={:?}{}  — {}",
                n.id,
                n.aliases.first().map(String::as_str).unwrap_or(""),
                n.deps,
                opt,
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
    let update = sub.get_flag("update");
    let include_opt_in = sub.get_flag("include-opt-in");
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
            match load_comparison_baseline(&resolved) {
                Ok(parsed) => Some((resolved, parsed)),
                Err(e) => {
                    eprintln!("compare-results error: {e}");
                    return ExitCode::InvalidCliOrDag;
                }
            }
        }
        None => None,
    };
    let prior_ref = prior_results.as_ref().map(|(p, r)| (p.as_path(), r));

    let capabilities = CapabilitySet::probe(workspace_root);

    // 1. `--check-isolation` mode
    if check_isolation {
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
        let deltas = match write_reports_with_comparison(
            &report_dir,
            &summary,
            fps,
            0,
            0,
            Some(iso_summary),
            prior_ref,
        ) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("failed to write reports: {e}");
                Vec::new()
            }
        };
        print_terminal_summary_with_deltas(&summary, &report_dir, 0, 0, &deltas);
        return exit_code;
    }

    // 2. `--scenario <id>` isolated single-scenario mode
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

        let is_browser_scenario = sc.required_capabilities.iter().any(|c| {
            matches!(
                c,
                Capability::Wasm32Target | Capability::Playwright | Capability::WebGpu
            )
        });
        let sc_triple = if is_browser_scenario {
            "wasm32-unknown-unknown"
        } else {
            target_triple.as_str()
        };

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
        // Headless host scenarios must not depend on browser dist artifacts under --no-rebuild.
        if no_rebuild && is_browser_scenario {
            if let (Some(target), Some(ref wasm_fp)) = (sc.app_target, &fp) {
                let app_dir = workspace_root.join("apps").join(target);
                if let Err(e) = verify_dist_fingerprint(&app_dir, wasm_fp) {
                    eprintln!("STALE_FINGERPRINT: {e}");
                    let report = NodeReport {
                        id: sc.canonical_id.to_string(),
                        aliases: sc.aliases.iter().map(|s| s.to_string()).collect(),
                        description: sc.description.to_string(),
                        deps: vec![],
                        status: NodeStatus::Fail,
                        duration_ms: 0,
                        cache_hit: CacheFlag::None,
                        build_fingerprint: Some(wasm_fp.hex.clone()),
                        root_cause_node_id: None,
                        failure_reason: Some(e.to_string()),
                        stdout_tail: String::new(),
                        stderr_tail: String::new(),
                        diagnostic_bundle_path: None,
                        started_ms: None,
                        finished_ms: None,
                        failure_kind: Some(crate::dag::NodeFailureKind::StaleFingerprint),
                    };
                    let summary = DagRunSummary {
                        exit_code: ExitCode::StaleFingerprint,
                        total_duration: Duration::ZERO,
                        reports: vec![report],
                    };
                    let deltas = write_reports_with_comparison(
                        &report_dir,
                        &summary,
                        fps,
                        0,
                        0,
                        None,
                        prior_ref,
                    )
                    .unwrap_or_default();
                    print_terminal_summary_with_deltas(&summary, &report_dir, 0, 0, &deltas);
                    return ExitCode::StaleFingerprint;
                }
            }
        }

        let (res, dur) = run_single_scenario(
            workspace_root,
            &capabilities,
            sc,
            timeout,
            fp.as_ref().map(|f| f.hex.clone()),
        );
        let exit_code = match res.failure_kind {
            Some(crate::dag::NodeFailureKind::StaleFingerprint) => ExitCode::StaleFingerprint,
            Some(crate::dag::NodeFailureKind::WatchdogTimeout) => ExitCode::WatchdogTimeout,
            Some(crate::dag::NodeFailureKind::Unavailable) => ExitCode::CapabilityUnavailable,
            Some(crate::dag::NodeFailureKind::Fail) => ExitCode::TestFailed,
            None => ExitCode::AllPassed,
        };
        let dur_ms = dur.as_millis() as u64;
        let report = NodeReport {
            id: sc.canonical_id.to_string(),
            aliases: sc.aliases.iter().map(|s| s.to_string()).collect(),
            description: sc.description.to_string(),
            deps: vec![],
            status: res.status,
            duration_ms: dur_ms,
            cache_hit: CacheFlag::None,
            build_fingerprint: res.build_fingerprint,
            root_cause_node_id: None,
            failure_reason: res.failure_reason,
            stdout_tail: crate::process::tail_lines(&res.stdout, 40),
            stderr_tail: crate::process::tail_lines(&res.stderr, 40),
            diagnostic_bundle_path: None,
            started_ms: Some(0),
            finished_ms: Some(dur_ms),
            failure_kind: res.failure_kind,
        };
        let summary = DagRunSummary {
            exit_code,
            total_duration: dur,
            reports: vec![report],
        };
        let deltas = match write_reports_with_comparison(
            &report_dir,
            &summary,
            fps,
            0,
            0,
            None,
            prior_ref,
        ) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("failed to write reports: {e}");
                Vec::new()
            }
        };
        print_terminal_summary_with_deltas(&summary, &report_dir, 0, 0, &deltas);
        return exit_code;
    }

    // 3. Full or `--filter` DAG mode with static pre-flight checks BEFORE launching any browser/build
    let selected = match graph.select_closure(&filters, include_opt_in, headless_only) {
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

    let opts = RunnerOptions {
        workspace_root: workspace_root.to_path_buf(),
        profile,
        features,
        target_triple,
        no_rebuild,
        update_baselines: update,
        timeout,
        timeout_explicit,
    };
    let executor = Arc::new(WorkspaceExecutor::new(opts, capabilities));
    let budget = match sub.get_one::<usize>("jobs") {
        Some(&n) => ResourceBudget::with_cpus(n),
        None => ResourceBudget::default(),
    };
    let diag_dir = report_dir.join("diagnostics");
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

    let deltas = match write_reports_with_comparison(
        &report_dir,
        &summary,
        fps,
        p0_count,
        trunk_count,
        None,
        prior_ref,
    ) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("failed to write reports: {e}");
            Vec::new()
        }
    };
    print_terminal_summary_with_deltas(&summary, &report_dir, p0_count, trunk_count, &deltas);
    if summary.exit_code == ExitCode::AllPassed && summary.reports.iter().any(|r| r.status == NodeStatus::Fail) {
        return ExitCode::TestFailed;
    }
    summary.exit_code
}
