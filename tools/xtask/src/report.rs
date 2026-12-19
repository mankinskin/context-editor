//! Machine-readable `results.json`, `junit.xml`, and concise terminal summary output.

use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    time::{
        SystemTime,
        UNIX_EPOCH,
    },
};

use serde::{
    Deserialize,
    Serialize,
};

use crate::{
    dag::{CacheFlag, DagRunSummary, NodeReport, NodeStatus},
    receipt::HardwareProbeReport,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IsolationSummary {
    pub aba_runs: Vec<IsolationRunEntry>,
    pub orderings: Vec<IsolationOrderingEntry>,
    pub focused_runs: Vec<IsolationRunEntry>,
    pub failures: usize,
    pub total_runs: usize,
    pub seeds: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IsolationRunEntry {
    pub label: String,
    pub scenario: String,
    pub status: NodeStatus,
    pub duration_ms: u64,
    pub state_hash: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IsolationOrderingEntry {
    pub name: String,
    pub seed: String,
    pub scenarios: Vec<String>,
    pub status: NodeStatus,
    pub duration_ms: u64,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NodeTimingDelta {
    pub id: String,
    pub current_ms: u64,
    pub baseline_ms: u64,
    pub delta_ms: i64,
    pub delta_pct: Option<f64>,
    pub current_cache_hit: CacheFlag,
    pub baseline_cache_hit: CacheFlag,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimingDeltaSummary {
    pub baseline_source: String,
    pub scope: String,
    pub comparable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_wall_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_wall_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub node_deltas: Vec<NodeTimingDelta>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoricalScopeBaseline {
    pub schema_version: u32,
    pub kind: String,
    pub baseline_source: String,
    pub scope: String,
    pub required_nodes: Vec<String>,
    pub wall_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ComparisonBaseline {
    PriorResults(ResultsJson),
    HistoricalScope(HistoricalScopeBaseline),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResultsJson {
    pub schema_version: u32,
    pub timestamp_epoch_secs: u64,
    pub exit_code: i32,
    pub total_duration_ms: u64,
    pub build_fingerprints: BTreeMap<String, String>,
    pub p0_lockstep_invocations: usize,
    pub trunk_build_invocations: usize,
    #[serde(default)]
    pub receipt_reused_nodes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware_probe: Option<HardwareProbeReport>,
    pub summary_counts: BTreeMap<String, usize>,
    pub nodes: Vec<NodeReport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timing_deltas: Vec<TimingDeltaSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolation: Option<IsolationSummary>,
}

pub fn load_comparison_baseline(path: &Path) -> anyhow::Result<ComparisonBaseline> {
    let raw = fs::read_to_string(path).map_err(|e| {
        anyhow::anyhow!("failed to read comparison file {}: {e}", path.display())
    })?;
    let val: serde_json::Value = serde_json::from_str(&raw).map_err(|e| {
        anyhow::anyhow!("invalid JSON in comparison file {}: {e}", path.display())
    })?;
    if val.get("kind").and_then(|v| v.as_str()) == Some("historical_scope_baseline") {
        let hist: HistoricalScopeBaseline = serde_json::from_value(val).map_err(|e| {
            anyhow::anyhow!(
                "invalid historical_scope_baseline in {}: {e}",
                path.display()
            )
        })?;
        if hist.required_nodes.is_empty() {
            anyhow::bail!(
                "historical_scope_baseline {} must declare non-empty required_nodes",
                path.display()
            );
        }
        if hist.baseline_source.trim().is_empty() || hist.scope.trim().is_empty() {
            anyhow::bail!(
                "historical_scope_baseline {} must declare non-empty baseline_source and scope",
                path.display()
            );
        }
        return Ok(ComparisonBaseline::HistoricalScope(hist));
    }
    let parsed: ResultsJson = serde_json::from_value(val).map_err(|e| {
        anyhow::anyhow!("invalid prior results.json in {}: {e}", path.display())
    })?;
    Ok(ComparisonBaseline::PriorResults(parsed))
}

fn pct_change(delta_ms: i64, baseline_ms: u64) -> Option<f64> {
    if baseline_ms == 0 {
        return None;
    }
    let raw = (delta_ms as f64) / (baseline_ms as f64) * 100.0;
    Some((raw * 100.0).round() / 100.0)
}

fn merged_intervals_ms(intervals: &[(u64, u64)]) -> u64 {
    if intervals.is_empty() {
        return 0;
    }
    let mut sorted = intervals.to_vec();
    sorted.sort_unstable();
    let mut total = 0u64;
    let (mut cur_start, mut cur_end) = sorted[0];
    for &(s, e) in &sorted[1..] {
        let end = e.max(s);
        if s <= cur_end {
            cur_end = cur_end.max(end);
        } else {
            total = total.saturating_add(cur_end.saturating_sub(cur_start));
            cur_start = s;
            cur_end = end;
        }
    }
    total.saturating_add(cur_end.saturating_sub(cur_start))
}

pub fn compute_timing_deltas(
    current: &ResultsJson,
    prior: Option<(&Path, &ComparisonBaseline)>,
) -> Vec<TimingDeltaSummary> {
    let Some((prior_path, baseline)) = prior else {
        return Vec::new();
    };

    match baseline {
        ComparisonBaseline::PriorResults(prior_res) => {
            let mut cur_exec: Vec<&str> = current
                .nodes
                .iter()
                .filter(|n| n.status != NodeStatus::Skipped)
                .map(|n| n.id.as_str())
                .collect();
            cur_exec.sort_unstable();

            let mut pri_exec: Vec<&str> = prior_res
                .nodes
                .iter()
                .filter(|n| n.status != NodeStatus::Skipped)
                .map(|n| n.id.as_str())
                .collect();
            pri_exec.sort_unstable();

            let mut node_deltas = Vec::new();
            for cur_n in &current.nodes {
                if cur_n.status != NodeStatus::Pass || cur_n.receipt_reused {
                    continue;
                }
                if let Some(pri_n) = prior_res
                    .nodes
                    .iter()
                    .find(|p| p.id == cur_n.id && p.status == NodeStatus::Pass && !p.receipt_reused)
                {
                    let d = cur_n.duration_ms as i64 - pri_n.duration_ms as i64;
                    node_deltas.push(NodeTimingDelta {
                        id: cur_n.id.clone(),
                        current_ms: cur_n.duration_ms,
                        baseline_ms: pri_n.duration_ms,
                        delta_ms: d,
                        delta_pct: pct_change(d, pri_n.duration_ms),
                        current_cache_hit: cur_n.cache_hit,
                        baseline_cache_hit: pri_n.cache_hit,
                    });
                }
            }

            let cur_reused: Vec<&str> = current
                .nodes
                .iter()
                .filter(|n| n.status != NodeStatus::Skipped && n.receipt_reused)
                .map(|n| n.id.as_str())
                .collect();
            let pri_reused: Vec<&str> = prior_res
                .nodes
                .iter()
                .filter(|n| n.status != NodeStatus::Skipped && n.receipt_reused)
                .map(|n| n.id.as_str())
                .collect();

            let cur_all_pass = !cur_exec.is_empty()
                && current.exit_code == 0
                && current
                    .nodes
                    .iter()
                    .filter(|n| n.status != NodeStatus::Skipped)
                    .all(|n| n.status == NodeStatus::Pass);
            let pri_all_pass = !pri_exec.is_empty()
                && prior_res.exit_code == 0
                && prior_res
                    .nodes
                    .iter()
                    .filter(|n| n.status != NodeStatus::Skipped)
                    .all(|n| n.status == NodeStatus::Pass);
            let no_receipt_reuse = cur_reused.is_empty() && pri_reused.is_empty();
            let comparable =
                cur_exec == pri_exec && cur_all_pass && pri_all_pass && no_receipt_reuse;

            if comparable {
                let d = current.total_duration_ms as i64 - prior_res.total_duration_ms as i64;
                vec![TimingDeltaSummary {
                    baseline_source: format!("results_json:{}", prior_path.display()),
                    scope: format!("exact_scope:[{}]", cur_exec.join(",")),
                    comparable: true,
                    reason: None,
                    current_wall_ms: Some(current.total_duration_ms),
                    baseline_wall_ms: Some(prior_res.total_duration_ms),
                    delta_ms: Some(d),
                    delta_pct: pct_change(d, prior_res.total_duration_ms),
                    node_deltas,
                }]
            } else {
                let reason = if cur_exec != pri_exec {
                    format!(
                        "executed node sets differ: current=[{}] vs baseline=[{}]",
                        cur_exec.join(","),
                        pri_exec.join(",")
                    )
                } else if !no_receipt_reuse {
                    format!(
                        "whole-run live timing comparison excludes receipt-reused browser node(s) (current=[{}], baseline=[{}]); re-run with --force-rerun for live timing",
                        cur_reused.join(","),
                        pri_reused.join(",")
                    )
                } else {
                    "whole-run wall-clock comparison requires all executed nodes PASS (exit_code=0) in both runs".to_string()
                };
                vec![TimingDeltaSummary {
                    baseline_source: format!("results_json:{}", prior_path.display()),
                    scope: if cur_exec == pri_exec {
                        format!("exact_scope:[{}]", cur_exec.join(","))
                    } else {
                        "non_comparable_scope".to_string()
                    },
                    comparable: false,
                    reason: Some(reason),
                    current_wall_ms: None,
                    baseline_wall_ms: None,
                    delta_ms: None,
                    delta_pct: None,
                    node_deltas,
                }]
            }
        }
        ComparisonBaseline::HistoricalScope(hist) => {
            let mut unique_req: Vec<&str> = Vec::with_capacity(hist.required_nodes.len());
            for id in &hist.required_nodes {
                if !unique_req.contains(&id.as_str()) {
                    unique_req.push(id.as_str());
                }
            }

            let mut matched_nodes: Vec<&NodeReport> = Vec::with_capacity(unique_req.len());
            let mut missing_or_non_pass: Vec<&str> = Vec::new();
            let mut receipt_reused_req: Vec<&str> = Vec::new();
            for req_id in &unique_req {
                match current
                    .nodes
                    .iter()
                    .find(|n| n.id == *req_id && n.status == NodeStatus::Pass)
                {
                    Some(node) => {
                        if node.receipt_reused {
                            receipt_reused_req.push(*req_id);
                        }
                        matched_nodes.push(node);
                    }
                    None => missing_or_non_pass.push(*req_id),
                }
            }

            if missing_or_non_pass.is_empty() && receipt_reused_req.is_empty() {
                let intervals: Option<Vec<(u64, u64)>> = matched_nodes
                    .iter()
                    .map(|n| match (n.started_ms, n.finished_ms) {
                        (Some(s), Some(f)) => Some((s, f)),
                        _ => None,
                    })
                    .collect();
                let measured_wall_ms = match intervals {
                    Some(iv) => merged_intervals_ms(&iv),
                    None => matched_nodes.iter().map(|n| n.duration_ms).sum(),
                };
                let d = measured_wall_ms as i64 - hist.wall_ms as i64;
                vec![TimingDeltaSummary {
                    baseline_source: hist.baseline_source.clone(),
                    scope: hist.scope.clone(),
                    comparable: true,
                    reason: None,
                    current_wall_ms: Some(measured_wall_ms),
                    baseline_wall_ms: Some(hist.wall_ms),
                    delta_ms: Some(d),
                    delta_pct: pct_change(d, hist.wall_ms),
                    node_deltas: Vec::new(),
                }]
            } else {
                let reason = if !missing_or_non_pass.is_empty() {
                    format!(
                        "required nodes not all PASS in current run (missing/non-PASS: [{}])",
                        missing_or_non_pass.join(",")
                    )
                } else {
                    format!(
                        "required nodes include receipt-reused browser pass(es) (not live): [{}]; re-run with --force-rerun for live timing comparison",
                        receipt_reused_req.join(",")
                    )
                };
                vec![TimingDeltaSummary {
                    baseline_source: hist.baseline_source.clone(),
                    scope: hist.scope.clone(),
                    comparable: false,
                    reason: Some(reason),
                    current_wall_ms: None,
                    baseline_wall_ms: None,
                    delta_ms: None,
                    delta_pct: None,
                    node_deltas: Vec::new(),
                }]
            }
        }
    }
}

pub fn write_reports(
    report_dir: &Path,
    summary: &DagRunSummary,
    build_fingerprints: BTreeMap<String, String>,
    p0_lockstep_invocations: usize,
    trunk_build_invocations: usize,
    isolation: Option<IsolationSummary>,
) -> anyhow::Result<()> {
    write_reports_full(
        report_dir,
        summary,
        build_fingerprints,
        p0_lockstep_invocations,
        trunk_build_invocations,
        isolation,
        None,
        None,
    )
    .map(|_| ())
}

pub fn write_reports_with_comparison(
    report_dir: &Path,
    summary: &DagRunSummary,
    build_fingerprints: BTreeMap<String, String>,
    p0_lockstep_invocations: usize,
    trunk_build_invocations: usize,
    isolation: Option<IsolationSummary>,
    prior: Option<(&Path, &ComparisonBaseline)>,
) -> anyhow::Result<Vec<TimingDeltaSummary>> {
    write_reports_full(
        report_dir,
        summary,
        build_fingerprints,
        p0_lockstep_invocations,
        trunk_build_invocations,
        isolation,
        prior,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn write_reports_full(
    report_dir: &Path,
    summary: &DagRunSummary,
    build_fingerprints: BTreeMap<String, String>,
    p0_lockstep_invocations: usize,
    trunk_build_invocations: usize,
    isolation: Option<IsolationSummary>,
    prior: Option<(&Path, &ComparisonBaseline)>,
    hardware_probe: Option<HardwareProbeReport>,
) -> anyhow::Result<Vec<TimingDeltaSummary>> {
    fs::create_dir_all(report_dir)?;

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for status in [
        "PASS",
        "FAIL",
        "BLOCKED",
        "SKIPPED",
        "UNAVAILABLE",
        "RECEIPT_REUSED",
    ] {
        counts.insert(status.to_string(), 0);
    }
    let mut receipt_reused_nodes = 0usize;
    for r in &summary.reports {
        let key = match r.status {
            NodeStatus::Pass => "PASS",
            NodeStatus::Fail => "FAIL",
            NodeStatus::Blocked => "BLOCKED",
            NodeStatus::Skipped => "SKIPPED",
            NodeStatus::Unavailable => "UNAVAILABLE",
        };
        *counts.entry(key.to_string()).or_insert(0) += 1;
        if r.status == NodeStatus::Pass && r.receipt_reused {
            receipt_reused_nodes += 1;
            *counts.entry("RECEIPT_REUSED".to_string()).or_insert(0) += 1;
        }
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let mut results = ResultsJson {
        schema_version: 1,
        timestamp_epoch_secs: now,
        exit_code: summary.exit_code.as_i32(),
        total_duration_ms: summary.total_duration.as_millis() as u64,
        build_fingerprints,
        p0_lockstep_invocations,
        trunk_build_invocations,
        receipt_reused_nodes,
        hardware_probe,
        summary_counts: counts,
        nodes: summary.reports.clone(),
        timing_deltas: Vec::new(),
        isolation,
    };
    results.timing_deltas = compute_timing_deltas(&results, prior);

    let json_path = report_dir.join("results.json");
    fs::write(&json_path, format!("{}\n", serde_json::to_string_pretty(&results)?))?;

    let junit_path = report_dir.join("junit.xml");
    let junit_xml = render_junit_xml(&results);
    fs::write(&junit_path, junit_xml)?;

    Ok(results.timing_deltas)
}

pub fn render_junit_xml(results: &ResultsJson) -> String {
    use std::fmt::Write;
    let total = results.nodes.len();
    let failures = results
        .nodes
        .iter()
        .filter(|n| n.status == NodeStatus::Fail)
        .count();
    let errors = results
        .nodes
        .iter()
        .filter(|n| n.status == NodeStatus::Unavailable)
        .count();
    let skipped = results
        .nodes
        .iter()
        .filter(|n| matches!(n.status, NodeStatus::Skipped | NodeStatus::Blocked))
        .count();

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        xml,
        "<testsuites tests=\"{total}\" failures=\"{failures}\" errors=\"{errors}\" skipped=\"{skipped}\" time=\"{:.3}\">",
        (results.total_duration_ms as f64) / 1000.0
    );
    let _ = writeln!(
        xml,
        "  <testsuite name=\"xtask\" tests=\"{total}\" failures=\"{failures}\" errors=\"{errors}\" skipped=\"{skipped}\" time=\"{:.3}\">",
        (results.total_duration_ms as f64) / 1000.0
    );
    if results.receipt_reused_nodes > 0 {
        let _ = writeln!(xml, "    <properties>");
        let _ = writeln!(
            xml,
            "      <property name=\"receipt_reused_nodes\" value=\"{}\"/>",
            results.receipt_reused_nodes
        );
        let _ = writeln!(xml, "    </properties>");
    }

    for n in &results.nodes {
        let time_s = (n.duration_ms as f64) / 1000.0;
        let _ = writeln!(
            xml,
            "    <testcase classname=\"xtask.dag\" name=\"{}\" time=\"{time_s:.3}\">",
            xml_escape(&n.id)
        );
        match n.status {
            NodeStatus::Pass => {
                if n.receipt_reused {
                    xml.push_str("      <properties>\n");
                    xml.push_str(
                        "        <property name=\"execution_mode\" value=\"receipt_reused\"/>\n",
                    );
                    xml.push_str("        <property name=\"receipt_reused\" value=\"true\"/>\n");
                    if let Some(ref key) = n.receipt_key {
                        let _ = writeln!(
                            xml,
                            "        <property name=\"receipt_key\" value=\"{}\"/>",
                            xml_escape(key)
                        );
                    }
                    xml.push_str("      </properties>\n");
                    let note = match n.receipt_key.as_deref() {
                        Some(k) => format!("PASS (receipt-reused; key={k})"),
                        None => "PASS (receipt-reused)".to_string(),
                    };
                    let _ = writeln!(xml, "      <system-out>{}</system-out>", xml_escape(&note));
                }
            }
            NodeStatus::Skipped => {
                xml.push_str("      <skipped message=\"excluded by filter or opt-in tag\"/>\n");
            }
            NodeStatus::Blocked => {
                let msg = n
                    .root_cause_node_id
                    .as_deref()
                    .map(|rc| format!("blocked by upstream failure in {rc}"))
                    .unwrap_or_else(|| "blocked by upstream failure".to_string());
                let _ = writeln!(
                    xml,
                    "      <skipped message=\"{}\"/>",
                    xml_escape(&msg)
                );
            }
            NodeStatus::Fail => {
                let msg = n
                    .failure_reason
                    .as_deref()
                    .unwrap_or("node failed");
                let body = format!(
                    "{msg}\n\nSTDOUT TAIL:\n{}\n\nSTDERR TAIL:\n{}",
                    n.stdout_tail, n.stderr_tail
                );
                let _ = writeln!(
                    xml,
                    "      <failure message=\"{}\">{}</failure>",
                    xml_escape(msg),
                    xml_escape(&body)
                );
            }
            NodeStatus::Unavailable => {
                let msg = n
                    .failure_reason
                    .as_deref()
                    .unwrap_or("required capability unavailable");
                let _ = writeln!(
                    xml,
                    "      <error message=\"{}\">{}</error>",
                    xml_escape(msg),
                    xml_escape(msg)
                );
            }
        }
        xml.push_str("    </testcase>\n");
    }

    if let Some(iso) = &results.isolation {
        for r in iso.aba_runs.iter().chain(iso.focused_runs.iter()) {
            let time_s = (r.duration_ms as f64) / 1000.0;
            let _ = writeln!(
                xml,
                "    <testcase classname=\"xtask.isolation\" name=\"{}\" time=\"{time_s:.3}\">",
                xml_escape(&r.label)
            );
            if r.status != NodeStatus::Pass {
                let msg = r.detail.as_deref().unwrap_or("isolation failure");
                let _ = writeln!(
                    xml,
                    "      <failure message=\"{}\">{}</failure>",
                    xml_escape(msg),
                    xml_escape(msg)
                );
            }
            xml.push_str("    </testcase>\n");
        }
        for o in &iso.orderings {
            let time_s = (o.duration_ms as f64) / 1000.0;
            let _ = writeln!(
                xml,
                "    <testcase classname=\"xtask.isolation.ordering\" name=\"{}\" time=\"{time_s:.3}\">",
                xml_escape(&o.name)
            );
            if o.status != NodeStatus::Pass {
                let msg = o.detail.as_deref().unwrap_or("ordering failure");
                let _ = writeln!(
                    xml,
                    "      <failure message=\"{}\">{}</failure>",
                    xml_escape(msg),
                    xml_escape(msg)
                );
            }
            xml.push_str("    </testcase>\n");
        }
    }

    xml.push_str("  </testsuite>\n</testsuites>\n");
    xml
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\n' && c != '\r' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn print_terminal_summary_with_deltas(
    summary: &DagRunSummary,
    report_dir: &Path,
    p0_lockstep_invocations: usize,
    trunk_build_invocations: usize,
    timing_deltas: &[TimingDeltaSummary],
) {
    println!(
        "\n=== xtask DAG summary ({:.2}s) ===",
        summary.total_duration.as_secs_f64()
    );
    let mut receipt_reused_nodes = 0usize;
    for r in &summary.reports {
        if r.status == NodeStatus::Skipped {
            continue;
        }
        if r.status == NodeStatus::Pass && r.receipt_reused {
            receipt_reused_nodes += 1;
        }
        let status_label = if r.status == NodeStatus::Pass && r.receipt_reused {
            "PASS(REUSE)".to_string()
        } else {
            format!("{:?}", r.status).to_uppercase()
        };
        let cache = if r.receipt_reused {
            " [receipt-reused]"
        } else {
            match r.cache_hit {
                CacheFlag::Cold => " [cold]",
                CacheFlag::Warm => " [warm]",
                CacheFlag::None => "",
            }
        };
        let extra = match (&r.root_cause_node_id, &r.failure_reason) {
            (Some(rc), _) => format!(" (root_cause={rc})"),
            (None, Some(reason)) => format!(" — {reason}"),
            _ => String::new(),
        };
        println!(
            "  {:<11} {:<6} {:>6}ms{}{}",
            status_label, r.id, r.duration_ms, cache, extra
        );
    }
    println!(
        "Counters: p0_lockstep_invocations={}, trunk_build_invocations={}, receipt_reused_nodes={}",
        p0_lockstep_invocations, trunk_build_invocations, receipt_reused_nodes
    );
    for td in timing_deltas {
        if let (Some(cur), Some(base), Some(d)) = (td.current_wall_ms, td.baseline_wall_ms, td.delta_ms) {
            let pct = td
                .delta_pct
                .map(|p| format!(" ({p:+.2}%)"))
                .unwrap_or_default();
            println!(
                "Timing delta [{} vs {}]: {}ms -> {}ms (delta {:+}ms{})",
                td.scope, td.baseline_source, base, cur, d, pct
            );
        } else if let Some(ref reason) = td.reason {
            if td.node_deltas.is_empty() {
                println!(
                    "Timing delta [{}]: not comparable ({})",
                    td.baseline_source, reason
                );
            } else {
                println!(
                    "Timing delta [{}]: not comparable ({}; shared_pass_nodes={})",
                    td.baseline_source,
                    reason,
                    td.node_deltas.len()
                );
            }
        }
    }
    println!(
        "Reports:  {}, {}",
        report_dir.join("results.json").display(),
        report_dir.join("junit.xml").display()
    );
    println!("Exit code: {} ({:?})", summary.exit_code.as_i32(), summary.exit_code);
}
