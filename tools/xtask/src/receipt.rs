//! Hardware GPU probe runner and fail-closed per-node browser pass receipts.
//!
//! Routine browser nodes (`W1`..`W6`, `L1`..`L3`) may reuse a pass receipt only after:
//! 1. A fresh `node apps/level-editor/e2e/probe-hardware.mjs` run succeeded in this
//!    invocation and passed strict typed schema, launch-flag, and obvious-software checks.
//! 2. The app's WASM fingerprint and `dist/.build-fingerprint.json` sidecar match.
//! 3. The versioned SHA-256 receipt key matches across `dist/`, runner/Playwright inputs,
//!    invocation args/timeout/config, GPU/E2E env vars, validated probe digest, and (for
//!    `W2`) host `sim-core` fingerprint + verified lockstep hashes.
//!
//! `W7`, `L4`, `--update`, `--scenario`, and `--check-isolation` never use receipts.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::{
    dag::{
        BrowserBackend,
        NodeFailureKind,
        NodeStatus,
    },
    fingerprint::normalize_rel_path,
    process::{
        CommandSpec,
        DEFAULT_SIGTERM_GRACE,
        WINDOWS_WRAPPER_SIGTERM_GRACE,
        run_command_with_watchdog_grace,
    },
    sha256::{
        Sha256,
        sha256_hex,
    },
    workspace_dag::{
        LockstepCachePayload,
        windows_probe_args,
    },
};

pub const HARDWARE_PROBE_SCRIPT_REL: &str =
    "apps/level-editor/e2e/probe-hardware.mjs";
pub const WSL_WIN_RUNNER_SCRIPT_REL: &str =
    "apps/level-editor/e2e/wsl-win-runner.mjs";
pub const HARDWARE_PROBE_MAX_TIMEOUT_SECS: u64 = 60;
pub const HARDWARE_PROBE_SCHEMA_VERSION: u32 = 1;
pub const HARDWARE_GPU_REQUIRED_MARKER: &str = "HARDWARE_GPU_REQUIRED";
pub const WIN_TOOLING_REQUIRED_MARKER: &str = "WIN_TOOLING_REQUIRED";
pub const LOOPBACK_UNREACHABLE_MARKER: &str = "LOOPBACK_UNREACHABLE";
pub const RECEIPT_SCHEMA_VERSION: u32 = 1;
pub const RECEIPT_KEY_VERSION: &str = "CTX_BROWSER_PASS_RECEIPT_V3";

// Authoritative adapter classification lives in `crates/ui-shell/src/gpu-policy.mjs`.
// Rust only enforces strict typed probe schema, launch-flag safety, and obvious
// software/empty rejection (including for mocked probe output).
const OBVIOUS_SOFTWARE_SUBSTRINGS: &[&str] = &[
    "llvmpipe",
    "lavapipe",
    "softpipe",
    "swrast",
    "swiftshader",
    "basic render",
    "software",
    "osmesa",
    "null adapter",
    "dummy adapter",
];
const OBVIOUS_SOFTWARE_WORDS: &[&str] = &["warp", "cpu", "noop", "emulated", "emulator"];
const GENERIC_UNKNOWN_TOKENS: &[&str] = &[
    "",
    "unknown",
    "unavailable",
    "none",
    "n/a",
    "na",
    "generic",
    "default",
    "anonymous",
    "redacted",
    "hidden",
    "null",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeGpuInfo {
    pub vendor: String,
    pub architecture: String,
    pub device: String,
    pub description: String,
    pub is_fallback_adapter: bool,
    pub device_verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeBrowserInfo {
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbePlatformInfo {
    pub os: String,
    pub arch: String,
    pub release: String,
    pub xvfb: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeNodeInfo {
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeLaunchOptions {
    pub headless: bool,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_default_args: Option<Vec<String>>,
}

/// Typed hardware GPU probe report matching `apps/level-editor/e2e/probe-hardware.mjs`.
/// Serde ignores extra unstable/local fields (`display`, `envOverrides`, `userAgent`, etc.)
/// so neither receipt keys nor `results.json` store or disclose display IDs or local paths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbePlaywrightInfo {
    pub version: String,
    pub inputs_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProbeReport {
    pub schema_version: u32,
    pub status: String,
    pub marker: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playwright: Option<ProbePlaywrightInfo>,
    pub gpu: ProbeGpuInfo,
    pub browser: ProbeBrowserInfo,
    pub platform: ProbePlatformInfo,
    pub node: ProbeNodeInfo,
    pub launch_options: ProbeLaunchOptions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HardwareProbeResult {
    pub report: HardwareProbeReport,
    pub digest: String,
}

#[derive(Clone, Debug)]
pub struct HardwareProbeFailure {
    pub kind: NodeFailureKind,
    pub reason: String,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserPassReceipt {
    pub schema_version: u32,
    pub key_version: String,
    pub node_id: String,
    pub app: String,
    pub status: NodeStatus,
    pub receipt_key: String,
    pub build_fingerprint: String,
    pub dist_content_sha256: String,
    pub probe_digest: String,
    pub passed_at_epoch_secs: u64,
    pub original_duration_ms: u64,
}

#[derive(Clone, Debug)]
pub struct ReceiptKeyInputs<'a> {
    pub node_id: &'a str,
    pub app: &'a str,
    pub browser_backend: BrowserBackend,
    pub program: &'a str,
    pub args: &'a [String],
    pub inline_script: Option<&'a str>,
    pub profile: &'a str,
    pub features: &'a [String],
    pub host_target_triple: &'a str,
    pub node_timeout_ms: u64,
    pub build_fingerprint: &'a str,
    pub dist_content_sha256: &'a str,
    pub runner_inputs_sha256: &'a str,
    pub node_env: &'a BTreeMap<String, String>,
    pub probe: &'a HardwareProbeResult,
    pub w2_lockstep_evidence: Option<(&'a str, &'a LockstepCachePayload)>,
}

#[derive(Clone, Debug)]
pub struct ComputedReceiptKey {
    pub node_id: String,
    pub app: String,
    pub receipt_key: String,
    pub build_fingerprint: String,
    pub dist_content_sha256: String,
    pub probe_digest: String,
}

/// Routine browser DAG nodes eligible for pass receipts (`W1`..`W6`, `L1`..`L3`).
/// `W7` (stress) and `L4` (visual) are explicitly excluded and always run live.
pub fn is_receipt_eligible_node(node_id: &str) -> bool {
    matches!(
        node_id,
        "W1" | "W2" | "W3" | "W4" | "W5" | "W6" | "L1" | "L2" | "L3"
    )
}

fn receipt_dir(workspace_root: &Path) -> PathBuf {
    workspace_root.join("target/xtask-cache/browser-receipts")
}

fn receipt_path(workspace_root: &Path, node_id: &str) -> PathBuf {
    receipt_dir(workspace_root).join(format!("{node_id}.json"))
}

fn probe_err(msg: impl std::fmt::Display) -> String {
    format!("{HARDWARE_GPU_REQUIRED_MARKER}: {msg}")
}

fn win_tooling_err(msg: impl std::fmt::Display) -> String {
    format!("{WIN_TOOLING_REQUIRED_MARKER}: {msg}")
}

/// Parse and strictly validate stdout from local `node apps/level-editor/e2e/probe-hardware.mjs`.
pub fn parse_and_validate_probe_output(
    stdout: &str
) -> Result<HardwareProbeResult, String> {
    parse_and_validate_probe_output_for_backend(stdout, BrowserBackend::Local)
}

/// Parse and strictly validate stdout from either the local hardware probe or the
/// Windows wrapper probe (`wsl-win-runner.mjs --mode probe ...`).
pub fn parse_and_validate_probe_output_for_backend(
    stdout: &str,
    backend: BrowserBackend,
) -> Result<HardwareProbeResult, String> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Err(probe_err(
            "probe-hardware.mjs returned empty stdout (expected JSON object)",
        ));
    }
    let mut report: HardwareProbeReport = serde_json::from_str(trimmed).map_err(|e| {
        probe_err(format!(
            "probe-hardware.mjs JSON failed typed schema validation: {e}"
        ))
    })?;

    validate_and_normalize_probe_report(&mut report, backend)?;

    let canonical_json = serde_json::to_string(&report)
        .map_err(|e| probe_err(format!("failed to serialize validated probe report: {e}")))?;
    let digest = sha256_hex(canonical_json.as_bytes());
    Ok(HardwareProbeResult { report, digest })
}

fn validate_and_normalize_probe_report(
    report: &mut HardwareProbeReport,
    backend: BrowserBackend,
) -> Result<(), String> {
    if report.schema_version != HARDWARE_PROBE_SCHEMA_VERSION {
        return Err(probe_err(format!(
            "unsupported probe schemaVersion {} (expected {HARDWARE_PROBE_SCHEMA_VERSION})",
            report.schema_version
        )));
    }
    report.status = report.status.trim().to_string();
    if report.status != "ok" {
        return Err(probe_err(format!(
            "probe status '{}' is not 'ok'",
            report.status
        )));
    }
    report.marker = report.marker.trim().to_string();
    if report.marker != HARDWARE_GPU_REQUIRED_MARKER {
        return Err(probe_err(format!(
            "probe marker '{}' must equal '{HARDWARE_GPU_REQUIRED_MARKER}'",
            report.marker
        )));
    }

    report.backend = normalize_opt_nonempty(report.backend.take());
    match backend {
        BrowserBackend::Local =>
            if let Some(ref b) = report.backend {
                if b != "local" {
                    return Err(probe_err(format!(
                        "local probe reported unexpected backend '{b}'"
                    )));
                }
            },
        BrowserBackend::Windows => {
            if report.backend.as_deref() != Some("windows") {
                return Err(win_tooling_err(format!(
                    "Windows probe JSON must report backend='windows' (got {:?})",
                    report.backend
                )));
            }
            let Some(ref mut pw) = report.playwright else {
                return Err(win_tooling_err(
                    "Windows probe JSON missing mandatory 'playwright' object",
                ));
            };
            pw.version =
                require_identifying_field("playwright.version", &pw.version)
                    .map_err(win_tooling_err)?;
            let digest = pw.inputs_sha256.trim().to_ascii_lowercase();
            if digest.len() != 64
                || !digest.chars().all(|c| c.is_ascii_hexdigit())
            {
                return Err(win_tooling_err(format!(
                    "Windows probe playwright.inputsSha256 must be a 64-character hex digest (got '{}')",
                    pw.inputs_sha256
                )));
            }
            pw.inputs_sha256 = digest;
        },
    }

    report.gpu.vendor = report.gpu.vendor.trim().to_string();
    report.gpu.architecture = report.gpu.architecture.trim().to_string();
    report.gpu.device = report.gpu.device.trim().to_string();
    report.gpu.description = report.gpu.description.trim().to_string();

    if report.gpu.is_fallback_adapter {
        return Err(probe_err(
            "probe reported gpu.isFallbackAdapter=true (software fallback)",
        ));
    }
    if !report.gpu.device_verified {
        return Err(probe_err(
            "probe reported gpu.deviceVerified=false (unverified device)",
        ));
    }
    let gpu_fields = [
        report.gpu.vendor.as_str(),
        report.gpu.architecture.as_str(),
        report.gpu.device.as_str(),
        report.gpu.description.as_str(),
    ];
    if let Some(needle) = find_obvious_software_gpu(&gpu_fields) {
        return Err(probe_err(format!(
            "probe GPU metadata matched software indicator '{needle}'"
        )));
    }
    if !gpu_fields.iter().any(|f| is_identifying_text(f)) {
        return Err(probe_err(
            "probe GPU metadata lacks meaningful hardware evidence",
        ));
    }

    report.browser.name = require_identifying_field("browser.name", &report.browser.name)?;
    report.browser.version = require_identifying_field("browser.version", &report.browser.version)?;
    report.browser.channel = normalize_opt_nonempty(report.browser.channel.take());
    report.platform.os = require_identifying_field("platform.os", &report.platform.os)?;
    report.platform.arch = require_identifying_field("platform.arch", &report.platform.arch)?;
    report.platform.release =
        require_identifying_field("platform.release", &report.platform.release)?;
    if backend == BrowserBackend::Windows {
        if report.platform.os != "win32" {
            return Err(win_tooling_err(format!(
                "Windows probe platform.os must be 'win32' (got '{}')",
                report.platform.os
            )));
        }
        if report.platform.xvfb {
            return Err(win_tooling_err(
                "Windows probe platform.xvfb must be false",
            ));
        }
    }
    report.node.version = require_identifying_field("node.version", &report.node.version)?;
    report.launch_options.channel = normalize_opt_nonempty(report.launch_options.channel.take());

    if report.launch_options.args.is_empty() {
        return Err(probe_err("probe launchOptions.args must be non-empty"));
    }
    for arg in &mut report.launch_options.args {
        *arg = arg.trim().to_string();
        if arg.is_empty() {
            return Err(probe_err(
                "probe launchOptions.args contains an empty entry",
            ));
        }
        if is_software_launch_arg(arg) {
            return Err(probe_err(format!(
                "probe launchOptions.args includes software/disabled-GPU flag '{arg}'"
            )));
        }
    }
    // `ignoreDefaultArgs` excludes Playwright defaults (e.g. `--enable-unsafe-swiftshader`),
    // so software flags here are exclusions rather than enablements; only reject empty entries.
    if let Some(ref mut ignored) = report.launch_options.ignore_default_args {
        for item in ignored.iter_mut() {
            *item = item.trim().to_string();
            if item.is_empty() {
                return Err(probe_err(
                    "probe launchOptions.ignoreDefaultArgs contains an empty entry",
                ));
            }
        }
    }
    Ok(())
}

fn is_identifying_text(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().any(|c| c.is_ascii_alphanumeric())
        && !GENERIC_UNKNOWN_TOKENS.contains(&trimmed.to_ascii_lowercase().as_str())
}

fn require_identifying_field(field: &str, value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if !is_identifying_text(trimmed) {
        return Err(probe_err(format!(
            "probe field '{field}' must be non-empty identifying text"
        )));
    }
    Ok(trimmed.to_string())
}

fn normalize_opt_nonempty(opt: Option<String>) -> Option<String> {
    opt.and_then(|s| {
        let t = s.trim();
        (!t.is_empty()).then(|| t.to_string())
    })
}

fn find_obvious_software_gpu(fields: &[&str]) -> Option<&'static str> {
    for field in fields {
        let lower = field.trim().to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        if let Some(&needle) = OBVIOUS_SOFTWARE_SUBSTRINGS
            .iter()
            .find(|&&s| lower.contains(s))
        {
            return Some(needle);
        }
        for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
            if let Some(&word) = OBVIOUS_SOFTWARE_WORDS.iter().find(|&&w| w == token) {
                return Some(word);
            }
        }
    }
    None
}

fn is_software_launch_arg(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    [
        "swiftshader",
        "llvmpipe",
        "lavapipe",
        "osmesa",
        "softpipe",
        "swrast",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
        || lower == "--disable-gpu"
        || lower == "--disable-gpu-compositing"
}

/// Run `node apps/level-editor/e2e/probe-hardware.mjs` once from `workspace_root`
/// with a strictly bounded watchdog timeout.
pub fn run_hardware_gpu_probe(
    workspace_root: &Path,
    timeout: Duration,
) -> Result<HardwareProbeResult, HardwareProbeFailure> {
    run_hardware_gpu_probe_for_backend(workspace_root, timeout, BrowserBackend::Local)
}

/// Run the upfront browser preflight probe for the resolved backend (`local` or `windows`).
pub fn run_hardware_gpu_probe_for_backend(
    workspace_root: &Path,
    timeout: Duration,
    backend: BrowserBackend,
) -> Result<HardwareProbeResult, HardwareProbeFailure> {
    let fail = |kind, reason, stdout, stderr| HardwareProbeFailure {
        kind,
        reason,
        stdout,
        stderr,
    };
    if !workspace_root.join(HARDWARE_PROBE_SCRIPT_REL).is_file() {
        return Err(fail(
            NodeFailureKind::Unavailable,
            probe_err(format!(
                "missing hardware GPU probe script {HARDWARE_PROBE_SCRIPT_REL}"
            )),
            String::new(),
            String::new(),
        ));
    }
    if backend == BrowserBackend::Windows
        && !workspace_root.join(WSL_WIN_RUNNER_SCRIPT_REL).is_file()
    {
        return Err(fail(
            NodeFailureKind::Unavailable,
            win_tooling_err(format!(
                "missing WSL Windows browser wrapper {WSL_WIN_RUNNER_SCRIPT_REL}"
            )),
            String::new(),
            String::new(),
        ));
    }

    let bounded =
        timeout.min(Duration::from_secs(HARDWARE_PROBE_MAX_TIMEOUT_SECS));
    let (args, sigterm_grace, label) = match backend {
        BrowserBackend::Local => (
            vec![HARDWARE_PROBE_SCRIPT_REL.to_string()],
            DEFAULT_SIGTERM_GRACE,
            format!("node {HARDWARE_PROBE_SCRIPT_REL}"),
        ),
        BrowserBackend::Windows => (
            windows_probe_args(HARDWARE_PROBE_SCRIPT_REL),
            WINDOWS_WRAPPER_SIGTERM_GRACE,
            format!(
                "node {WSL_WIN_RUNNER_SCRIPT_REL} --mode probe --script {HARDWARE_PROBE_SCRIPT_REL}"
            ),
        ),
    };
    let spec = CommandSpec {
        program: "node".to_string(),
        args,
        cwd: workspace_root.to_path_buf(),
        env: BTreeMap::new(),
        timeout: bounded,
    };

    match run_command_with_watchdog_grace(&spec, sigterm_grace) {
        Ok(out) if out.interrupted => Err(fail(
            NodeFailureKind::Fail,
            format!(
                "hardware GPU probe (`{label}`) interrupted by termination signal"
            ),
            out.stdout,
            out.stderr,
        )),
        Ok(out) if out.timed_out => Err(fail(
            NodeFailureKind::WatchdogTimeout,
            format!(
                "hardware GPU probe (`{label}`) timed out after {}ms",
                bounded.as_millis()
            ),
            out.stdout,
            out.stderr,
        )),
        Ok(out) if out.success() =>
            parse_and_validate_probe_output_for_backend(&out.stdout, backend)
                .map_err(|reason| {
                    fail(
                        NodeFailureKind::Unavailable,
                        reason,
                        out.stdout,
                        out.stderr,
                    )
                }),
        Ok(out) => {
            let marker_line = find_capability_marker_line(&out.stderr)
                .or_else(|| find_capability_marker_line(&out.stdout));
            let detail = marker_line
                .or_else(|| first_nonempty_line(&out.stderr))
                .or_else(|| first_nonempty_line(&out.stdout))
                .unwrap_or_else(|| "no diagnostic output".to_string());
            let has_marker = detail.contains(HARDWARE_GPU_REQUIRED_MARKER)
                || detail.contains(WIN_TOOLING_REQUIRED_MARKER)
                || detail.contains(LOOPBACK_UNREACHABLE_MARKER);
            let reason = if has_marker {
                format!(
                    "browser probe failed (exit {:?}): {detail}",
                    out.exit_code
                )
            } else if backend == BrowserBackend::Windows {
                win_tooling_err(format!(
                    "Windows browser probe (`{label}`) failed with exit {:?}: {detail}",
                    out.exit_code
                ))
            } else {
                probe_err(format!(
                    "hardware GPU probe (`{label}`) failed with exit {:?}: {detail}",
                    out.exit_code
                ))
            };
            Err(fail(
                NodeFailureKind::Unavailable,
                reason,
                out.stdout,
                out.stderr,
            ))
        }
        Err(err) => Err(fail(
            NodeFailureKind::Unavailable,
            probe_err(format!("failed to execute hardware GPU probe: {err}")),
            String::new(),
            String::new(),
        )),
    }
}

fn find_capability_marker_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| {
            l.contains(WIN_TOOLING_REQUIRED_MARKER)
                || l.contains(LOOPBACK_UNREACHABLE_MARKER)
                || l.contains(HARDWARE_GPU_REQUIRED_MARKER)
        })
        .map(str::to_string)
}

fn first_nonempty_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

fn hash_files(
    root: &Path,
    header: &[u8],
    tag: &[u8],
    rel_paths: &BTreeSet<String>,
    allow_missing: bool,
) -> anyhow::Result<String> {
    let mut hasher = Sha256::new();
    hasher.update(header);
    for rel in rel_paths {
        hasher.update(tag);
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        match fs::read(root.join(rel)) {
            Ok(bytes) => {
                hasher.update(b"L:");
                hasher.update(&(bytes.len() as u64).to_le_bytes());
                hasher.update(&bytes);
                hasher.update(b"\0");
            }
            Err(err) if allow_missing && err.kind() == std::io::ErrorKind::NotFound => {
                hasher.update(b"MISSING\0");
            }
            Err(err) => {
                anyhow::bail!("failed to read receipt input {rel}: {err}");
            }
        }
    }
    Ok(hasher.finalize_hex())
}

/// Hash the built `apps/<app>/dist/` artifact tree deterministically.
pub fn compute_dist_content_sha256(app_dir: &Path) -> anyhow::Result<String> {
    let dist_dir = app_dir.join("dist");
    let app_label = app_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("app");
    if !dist_dir.is_dir() {
        anyhow::bail!("missing dist directory for {app_label}");
    }
    let mut rel_paths = BTreeSet::new();
    for entry in WalkDir::new(&dist_dir).follow_links(false) {
        let entry = entry?;
        if entry.file_type().is_file() {
            let rel = entry.path().strip_prefix(&dist_dir)?;
            rel_paths.insert(normalize_rel_path(rel));
        }
    }
    if rel_paths.is_empty() {
        anyhow::bail!("empty dist directory for {app_label}");
    }
    hash_files(
        &dist_dir,
        b"CTX_DIST_CONTENT_V1\0",
        b"D:",
        &rel_paths,
        false,
    )
}

/// Hash shared E2E harness, app E2E scripts, GPU policy/probe, and local Playwright manifests.
/// Safe to cache per `(app, allow_missing_app_e2e)` within a single `xtask` invocation.
pub fn compute_runner_inputs_sha256(
    workspace_root: &Path,
    app: &str,
    allow_missing_app_e2e: bool,
) -> anyhow::Result<String> {
    compute_runner_inputs_sha256_for_backend(
        workspace_root,
        app,
        allow_missing_app_e2e,
        BrowserBackend::Local,
    )
}

/// Hash shared E2E harness, app E2E scripts, GPU policy/probe, and backend-appropriate
/// runner inputs (excluding Linux `node_modules` on the Windows backend, where actual
/// Windows Playwright identity is bound via `probe.digest`).
pub fn compute_runner_inputs_sha256_for_backend(
    workspace_root: &Path,
    app: &str,
    allow_missing_app_e2e: bool,
    backend: BrowserBackend,
) -> anyhow::Result<String> {
    if !workspace_root.join(HARDWARE_PROBE_SCRIPT_REL).is_file() {
        anyhow::bail!("missing {HARDWARE_PROBE_SCRIPT_REL}");
    }
    let mut files = BTreeSet::new();
    for rel in [
        HARDWARE_PROBE_SCRIPT_REL,
        "crates/ui-shell/src/gpu-policy.mjs",
        "apps/level-editor/e2e/package.json",
        "apps/level-editor/e2e/package-lock.json",
    ] {
        files.insert(rel.to_string());
    }
    match backend {
        BrowserBackend::Local => {
            for rel in [
                "apps/level-editor/e2e/node_modules/@playwright/test/package.json",
                "apps/level-editor/e2e/node_modules/playwright/package.json",
                "apps/level-editor/e2e/node_modules/playwright-core/package.json",
                "apps/level-editor/e2e/node_modules/playwright-core/browsers.json",
            ] {
                files.insert(rel.to_string());
            }
        },
        BrowserBackend::Windows => {
            if !workspace_root.join(WSL_WIN_RUNNER_SCRIPT_REL).is_file() {
                anyhow::bail!("missing {WSL_WIN_RUNNER_SCRIPT_REL}");
            }
            files.insert(WSL_WIN_RUNNER_SCRIPT_REL.to_string());
        },
    }

    let shared_lib = workspace_root.join("apps/level-editor/e2e/lib");
    if !shared_lib.is_dir() {
        anyhow::bail!("missing shared E2E harness dir apps/level-editor/e2e/lib");
    }
    collect_e2e_tree_files(workspace_root, &shared_lib, &mut files)?;

    let app_e2e = workspace_root.join("apps").join(app).join("e2e");
    if app_e2e.is_dir() {
        collect_e2e_tree_files(workspace_root, &app_e2e, &mut files)?;
    } else if !allow_missing_app_e2e {
        anyhow::bail!("missing app E2E dir apps/{app}/e2e");
    }

    hash_files(
        workspace_root,
        b"CTX_RUNNER_INPUTS_V1\0",
        b"RF:",
        &files,
        true,
    )
}

fn collect_e2e_tree_files(
    workspace_root: &Path,
    dir: &Path,
    out: &mut BTreeSet<String>,
) -> anyhow::Result<()> {
    for entry in WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            !matches!(
                e.file_name().to_string_lossy().as_ref(),
                "node_modules" | "baselines" | "dist" | ".git"
            )
        })
    {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel_path) = entry.path().strip_prefix(workspace_root) else {
            continue;
        };
        let rel = normalize_rel_path(rel_path);
        if !rel.ends_with(".actual.png") && !rel.ends_with(".diff.png") && !rel.ends_with(".log") {
            out.insert(rel);
        }
    }
    Ok(())
}

fn is_receipt_affecting_env(key: &str) -> bool {
    if matches!(
        key,
        "DISPLAY"
            | "WAYLAND_DISPLAY"
            | "XDG_RUNTIME_DIR"
            | "QA_SCREENSHOT_DIR"
            | "CTX_LOCKSTEP_CACHE_FILE"
    ) {
        return false;
    }
    matches!(
        key,
        "VK_ICD_FILENAMES"
            | "VK_DRIVER_FILES"
            | "VK_LAYER_PATH"
            | "LIBGL_ALWAYS_SOFTWARE"
            | "MESA_LOADER_DRIVER_OVERRIDE"
            | "MESA_D3D12_DEFAULT_ADAPTER_NAME"
            | "GALLIUM_DRIVER"
            | "WGPU_BACKEND"
            | "WGPU_POWER_PREF"
            | "CHROME_PATH"
            | "CHROMIUM_PATH"
    ) || key.starts_with("E2E_")
        || key.starts_with("PLAYWRIGHT_")
        || key.starts_with("CTX_")
        || key.starts_with("GPU_")
}

/// Compute the versioned fail-closed receipt key for a routine browser node (`W1`..`W6`, `L1`..`L3`).
pub fn compute_browser_receipt_key(
    inputs: &ReceiptKeyInputs<'_>,
) -> anyhow::Result<ComputedReceiptKey> {
    if !is_receipt_eligible_node(inputs.node_id) {
        anyhow::bail!(
            "node '{}' is not eligible for browser pass receipts",
            inputs.node_id
        );
    }

    let mut hasher = Sha256::new();
    hasher.update(RECEIPT_KEY_VERSION.as_bytes());
    hasher.update(b"\0");
    hasher.update(&RECEIPT_SCHEMA_VERSION.to_le_bytes());
    hasher.update(b"\0");

    hash_kv(&mut hasher, "node_id", inputs.node_id);
    hash_kv(&mut hasher, "app", inputs.app);
    hash_kv(
        &mut hasher,
        "browser_backend",
        inputs.browser_backend.as_str(),
    );
    hash_kv(&mut hasher, "program", inputs.program);
    for arg in inputs.args {
        hash_kv(&mut hasher, "arg", arg);
    }
    if let Some(script) = inputs.inline_script {
        hash_kv(&mut hasher, "inline_script", script);
    }
    hash_kv(&mut hasher, "profile", inputs.profile);
    hash_kv(&mut hasher, "host_target_triple", inputs.host_target_triple);
    hash_kv(
        &mut hasher,
        "node_timeout_ms",
        &inputs.node_timeout_ms.to_string(),
    );
    let mut feats = inputs.features.to_vec();
    feats.sort();
    feats.dedup();
    for f in &feats {
        hash_kv(&mut hasher, "feature", f);
    }

    hash_kv(&mut hasher, "build_fingerprint", inputs.build_fingerprint);
    hash_kv(
        &mut hasher,
        "dist_content_sha256",
        inputs.dist_content_sha256,
    );
    hash_kv(
        &mut hasher,
        "runner_inputs_sha256",
        inputs.runner_inputs_sha256,
    );
    hash_kv(&mut hasher, "probe_digest", &inputs.probe.digest);

    let ambient: BTreeMap<String, String> = std::env::vars()
        .filter(|(k, _)| is_receipt_affecting_env(k))
        .collect();
    for (k, v) in ambient {
        hash_kv(&mut hasher, &format!("AENV:{k}"), &v);
    }
    for (k, v) in inputs.node_env {
        if k != "CTX_LOCKSTEP_CACHE_FILE" {
            hash_kv(&mut hasher, &format!("NENV:{k}"), v);
        }
    }

    if inputs.node_id == "W2" {
        let Some((sim_fp, payload)) = inputs.w2_lockstep_evidence else {
            anyhow::bail!("W2 receipt requires verified host sim-core lockstep evidence");
        };
        if payload.schema_version != 1
            || payload.fingerprint != sim_fp
            || payload.scenarios.len() < 3
        {
            anyhow::bail!("W2 lockstep cache evidence is invalid or stale");
        }
        hash_kv(&mut hasher, "w2_sim_core_fp", sim_fp);
        for (sc, hash) in &payload.scenarios {
            hash_kv(&mut hasher, &format!("W2LS:{sc}"), hash);
        }
    }

    Ok(ComputedReceiptKey {
        node_id: inputs.node_id.to_string(),
        app: inputs.app.to_string(),
        receipt_key: hasher.finalize_hex(),
        build_fingerprint: inputs.build_fingerprint.to_string(),
        dist_content_sha256: inputs.dist_content_sha256.to_string(),
        probe_digest: inputs.probe.digest.clone(),
    })
}

fn hash_kv(hasher: &mut Sha256, key: &str, value: &str) {
    hasher.update(key.as_bytes());
    hasher.update(b"=");
    hasher.update(value.as_bytes());
    hasher.update(b"\0");
}

/// Fail-closed lookup of a per-node browser pass receipt.
pub fn lookup_valid_receipt(
    workspace_root: &Path,
    expected: &ComputedReceiptKey,
) -> Option<BrowserPassReceipt> {
    if !is_receipt_eligible_node(&expected.node_id) {
        return None;
    }
    let raw = fs::read_to_string(receipt_path(workspace_root, &expected.node_id)).ok()?;
    let parsed: BrowserPassReceipt = serde_json::from_str(&raw).ok()?;
    if parsed.schema_version != RECEIPT_SCHEMA_VERSION
        || parsed.key_version != RECEIPT_KEY_VERSION
        || parsed.node_id != expected.node_id
        || parsed.app != expected.app
        || parsed.status != NodeStatus::Pass
        || parsed.receipt_key != expected.receipt_key
        || parsed.build_fingerprint != expected.build_fingerprint
        || parsed.dist_content_sha256 != expected.dist_content_sha256
        || parsed.probe_digest != expected.probe_digest
    {
        return None;
    }
    Some(parsed)
}

/// Remove any existing receipt for `node_id` before executing live.
pub fn invalidate_receipt(workspace_root: &Path, node_id: &str) {
    let path = receipt_path(workspace_root, node_id);
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
}

/// Persist a verified pass receipt atomically (write temp + fsync + rename).
pub fn persist_pass_receipt_atomic(
    workspace_root: &Path,
    key: &ComputedReceiptKey,
    duration_ms: u64,
) -> anyhow::Result<PathBuf> {
    if !is_receipt_eligible_node(&key.node_id) {
        anyhow::bail!(
            "refusing to persist browser pass receipt for non-eligible node '{}'",
            key.node_id
        );
    }

    let dir = receipt_dir(workspace_root);
    fs::create_dir_all(&dir)?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let payload = BrowserPassReceipt {
        schema_version: RECEIPT_SCHEMA_VERSION,
        key_version: RECEIPT_KEY_VERSION.to_string(),
        node_id: key.node_id.clone(),
        app: key.app.clone(),
        status: NodeStatus::Pass,
        receipt_key: key.receipt_key.clone(),
        build_fingerprint: key.build_fingerprint.clone(),
        dist_content_sha256: key.dist_content_sha256.clone(),
        probe_digest: key.probe_digest.clone(),
        passed_at_epoch_secs: now.as_secs(),
        original_duration_ms: duration_ms,
    };
    let json = format!("{}\n", serde_json::to_string_pretty(&payload)?);

    let final_path = receipt_path(workspace_root, &key.node_id);
    let tmp_path = dir.join(format!(
        "{}.json.tmp.{}.{}",
        key.node_id,
        std::process::id(),
        now.as_nanos()
    ));

    let write_res = (|| -> anyhow::Result<()> {
        let mut f = File::create(&tmp_path)?;
        f.write_all(json.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp_path, &final_path)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res?;
    Ok(final_path)
}
