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

use crate::dag::{
    CacheFlag,
    DagRunSummary,
    NodeReport,
    NodeStatus,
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
pub struct ResultsJson {
    pub schema_version: u32,
    pub timestamp_epoch_secs: u64,
    pub exit_code: i32,
    pub total_duration_ms: u64,
    pub build_fingerprints: BTreeMap<String, String>,
    pub p0_lockstep_invocations: usize,
    pub trunk_build_invocations: usize,
    pub summary_counts: BTreeMap<String, usize>,
    pub nodes: Vec<NodeReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolation: Option<IsolationSummary>,
}

pub fn write_reports(
    report_dir: &Path,
    summary: &DagRunSummary,
    build_fingerprints: BTreeMap<String, String>,
    p0_lockstep_invocations: usize,
    trunk_build_invocations: usize,
    isolation: Option<IsolationSummary>,
) -> anyhow::Result<()> {
    fs::create_dir_all(report_dir)?;

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for status in ["PASS", "FAIL", "BLOCKED", "SKIPPED", "UNAVAILABLE"] {
        counts.insert(status.to_string(), 0);
    }
    for r in &summary.reports {
        let key = match r.status {
            NodeStatus::Pass => "PASS",
            NodeStatus::Fail => "FAIL",
            NodeStatus::Blocked => "BLOCKED",
            NodeStatus::Skipped => "SKIPPED",
            NodeStatus::Unavailable => "UNAVAILABLE",
        };
        *counts.entry(key.to_string()).or_insert(0) += 1;
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let results = ResultsJson {
        schema_version: 1,
        timestamp_epoch_secs: now,
        exit_code: summary.exit_code.as_i32(),
        total_duration_ms: summary.total_duration.as_millis() as u64,
        build_fingerprints,
        p0_lockstep_invocations,
        trunk_build_invocations,
        summary_counts: counts,
        nodes: summary.reports.clone(),
        isolation,
    };

    let json_path = report_dir.join("results.json");
    fs::write(&json_path, format!("{}\n", serde_json::to_string_pretty(&results)?))?;

    let junit_path = report_dir.join("junit.xml");
    let junit_xml = render_junit_xml(&results);
    fs::write(&junit_path, junit_xml)?;

    Ok(())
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

    for n in &results.nodes {
        let time_s = (n.duration_ms as f64) / 1000.0;
        let _ = writeln!(
            xml,
            "    <testcase classname=\"xtask.dag\" name=\"{}\" time=\"{time_s:.3}\">",
            xml_escape(&n.id)
        );
        match n.status {
            NodeStatus::Pass => {}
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

pub fn print_terminal_summary(
    summary: &DagRunSummary,
    report_dir: &Path,
    p0_lockstep_invocations: usize,
    trunk_build_invocations: usize,
) {
    println!("\n=== xtask DAG summary ({:.2}s) ===", summary.total_duration.as_secs_f64());
    for r in &summary.reports {
        if r.status == NodeStatus::Skipped {
            continue;
        }
        let cache = match r.cache_hit {
            CacheFlag::Cold => " [cold]",
            CacheFlag::Warm => " [warm]",
            CacheFlag::None => "",
        };
        let extra = match (&r.root_cause_node_id, &r.failure_reason) {
            (Some(rc), _) => format!(" (root_cause={rc})"),
            (None, Some(reason)) => format!(" — {reason}"),
            _ => String::new(),
        };
        println!(
            "  {:<11} {:<6} {:>6}ms{}{}",
            format!("{:?}", r.status).to_uppercase(),
            r.id,
            r.duration_ms,
            cache,
            extra
        );
    }
    println!(
        "Counters: p0_lockstep_invocations={}, trunk_build_invocations={}",
        p0_lockstep_invocations, trunk_build_invocations
    );
    println!(
        "Reports:  {}, {}",
        report_dir.join("results.json").display(),
        report_dir.join("junit.xml").display()
    );
    println!("Exit code: {} ({:?})", summary.exit_code.as_i32(), summary.exit_code);
}
