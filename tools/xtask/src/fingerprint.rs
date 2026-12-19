//! Content-addressed SHA-256 build input fingerprinting and sidecar verification.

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
    time::{
        SystemTime,
        UNIX_EPOCH,
    },
};

use serde::{
    Deserialize,
    Serialize,
};
use walkdir::WalkDir;

use crate::sha256::Sha256;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FingerprintConfig {
    pub target: String,
    pub profile: String,
    pub features: Vec<String>,
    pub target_triple: String,
    pub rustc_version: String,
    pub env_vars: BTreeMap<String, String>,
}

impl FingerprintConfig {
    pub fn for_target(
        target: &str,
        profile: &str,
        features: &[String],
        target_triple: &str,
    ) -> Self {
        let mut sorted_features = features.to_vec();
        sorted_features.sort();
        sorted_features.dedup();

        let rustc_version = detect_rustc_version();
        let env_vars = collect_build_env_vars();

        Self {
            target: target.to_string(),
            profile: profile.to_string(),
            features: sorted_features,
            target_triple: target_triple.to_string(),
            rustc_version,
            env_vars,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BuildFingerprintSidecar {
    pub schema_version: u32,
    pub app: String,
    pub build_fingerprint: String,
    pub target: String,
    pub profile: String,
    pub rustc_version: String,
    pub file_count: usize,
    pub built_at_epoch_secs: u64,
}

#[derive(Clone, Debug)]
pub struct ComputedFingerprint {
    pub hex: String,
    pub file_count: usize,
    pub config: FingerprintConfig,
}

#[derive(Debug)]
pub enum FingerprintError {
    #[allow(dead_code)]
    Io(String),
    Stale(String),
}

impl std::fmt::Display for FingerprintError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "{msg}"),
            Self::Stale(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for FingerprintError {}

pub fn detect_rustc_version() -> String {
    Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "rustc-unknown".to_string())
}

pub fn collect_build_env_vars() -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    for (k, v) in std::env::vars() {
        if is_build_affecting_env(&k) {
            vars.insert(k, v);
        }
    }
    vars
}

fn is_build_affecting_env(key: &str) -> bool {
    key == "RUSTFLAGS"
        || key == "CARGO_ENCODED_RUSTFLAGS"
        || key == "CARGO_BUILD_RUSTFLAGS"
        || key.starts_with("CARGO_TARGET_")
        || key.starts_with("TRUNK_")
        || key.starts_with("CTX_BUILD_MODE_")
        || key.starts_with("ECON_RTS_FEATURE_")
}

pub fn normalize_rel_path(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => {
                Some(s.to_string_lossy().into_owned())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

pub fn is_excluded_output_path(rel_slash: &str, extra_excludes: &[String]) -> bool {
    if rel_slash.is_empty() {
        return false;
    }
    let parts: Vec<&str> = rel_slash.split('/').collect();
    if parts[0] == "target" || parts[0] == ".git" {
        return true;
    }
    if parts.contains(&"node_modules") {
        return true;
    }
    // apps/*/dist/...
    if parts.len() >= 3 && parts[0] == "apps" && parts[2] == "dist" {
        return true;
    }
    if parts.first() == Some(&"dist") {
        return true;
    }
    if rel_slash.ends_with(".actual.png")
        || rel_slash.ends_with(".diff.png")
        || rel_slash.ends_with(".log")
    {
        return true;
    }
    for ex in extra_excludes {
        if !ex.is_empty()
            && (rel_slash == ex || rel_slash.starts_with(&format!("{ex}/")))
        {
            return true;
        }
    }
    false
}

fn is_app_e2e_runner_path(rel_slash: &str) -> bool {
    let parts: Vec<&str> = rel_slash.split('/').collect();
    parts.len() >= 3 && parts[0] == "apps" && parts[2] == "e2e"
}

fn is_relevant_input_path(rel_slash: &str, target: &str) -> bool {
    if matches!(
        rel_slash,
        "Cargo.toml" | "Cargo.lock" | ".cargo/config.toml"
    ) {
        return true;
    }
    if rel_slash.starts_with("tools/context-test-native/") && target == "native-interaction" {
        return true;
    }
    if rel_slash.starts_with("crates/") || rel_slash.starts_with("assets/") {
        return true;
    }
    // Browser E2E runner scripts/harnesses/baselines under apps/*/e2e/** are hashed
    // into browser pass receipts rather than WASM build fingerprints so unrelated
    // runner edits do not invalidate WASM builds.
    if is_app_e2e_runner_path(rel_slash) {
        return false;
    }
    if target == "workspace" || target == "all" || target == "native-interaction" {
        return rel_slash.starts_with("apps/");
    }
    let app_prefix = format!("apps/{target}/");
    if rel_slash.starts_with(&app_prefix) {
        return true;
    }
    // For sim-core or crate targets, include their crate tree (already covered by crates/)
    // plus any top-level config.
    false
}

fn collect_input_paths(
    workspace_root: &Path,
    target: &str,
    extra_excludes: &[String],
) -> anyhow::Result<Vec<String>> {
    let mut paths = BTreeSet::new();

    // Prefer git ls-files (covers tracked files — staged/unstaged/deleted — AND untracked non-ignored files).
    let git_ok = Command::new("git")
        .args([
            "-C",
            &workspace_root.to_string_lossy(),
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success());

    if let Some(out) = git_ok {
        for raw in out.stdout.split(|&b| b == 0) {
            if raw.is_empty() {
                continue;
            }
            let rel = String::from_utf8_lossy(raw).replace('\\', "/");
            if is_excluded_output_path(&rel, extra_excludes) {
                continue;
            }
            if is_relevant_input_path(&rel, target) {
                paths.insert(rel);
            }
        }
    } else {
        // Fallback walkdir if not inside a git repository
        for entry in WalkDir::new(workspace_root).follow_links(false) {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel_path) = entry.path().strip_prefix(workspace_root) else {
                continue;
            };
            let rel = normalize_rel_path(rel_path);
            if is_excluded_output_path(&rel, extra_excludes) {
                continue;
            }
            if is_relevant_input_path(&rel, target) {
                paths.insert(rel);
            }
        }
    }

    Ok(paths.into_iter().collect())
}

pub fn compute_build_fingerprint(
    workspace_root: &Path,
    config: &FingerprintConfig,
) -> anyhow::Result<ComputedFingerprint> {
    let mut extra_excludes = Vec::new();
    if let Ok(qa_dir) = std::env::var("QA_SCREENSHOT_DIR") {
        let qa_path = PathBuf::from(&qa_dir);
        if let Ok(rel) = qa_path.strip_prefix(workspace_root) {
            extra_excludes.push(normalize_rel_path(rel));
        }
    }

    let paths = collect_input_paths(workspace_root, &config.target, &extra_excludes)?;
    let mut hasher = Sha256::new();

    hasher.update(b"CTX_BUILD_FINGERPRINT_V1\0");
    hasher.update(config.target.as_bytes());
    hasher.update(b"\0");
    hasher.update(config.profile.as_bytes());
    hasher.update(b"\0");
    hasher.update(config.target_triple.as_bytes());
    hasher.update(b"\0");
    hasher.update(config.rustc_version.as_bytes());
    hasher.update(b"\0");

    for feat in &config.features {
        hasher.update(b"F:");
        hasher.update(feat.as_bytes());
        hasher.update(b"\0");
    }
    for (k, v) in &config.env_vars {
        hasher.update(b"E:");
        hasher.update(k.as_bytes());
        hasher.update(b"=");
        hasher.update(v.as_bytes());
        hasher.update(b"\0");
    }

    for rel in &paths {
        let full = workspace_root.join(rel);
        hasher.update(b"P:");
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        match fs::read(&full) {
            Ok(bytes) => {
                hasher.update(b"L:");
                hasher.update(&(bytes.len() as u64).to_le_bytes());
                hasher.update(&bytes);
                hasher.update(b"\0");
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                // Tracked file deleted in working tree still invalidates fingerprint.
                hasher.update(b"DELETED\0");
            }
            Err(err) => {
                return Err(anyhow::anyhow!(
                    "failed to read build input {}: {err}",
                    full.display()
                ));
            }
        }
    }

    Ok(ComputedFingerprint {
        hex: hasher.finalize_hex(),
        file_count: paths.len(),
        config: config.clone(),
    })
}

pub fn sidecar_path(app_dir: &Path) -> PathBuf {
    app_dir.join("dist").join(".build-fingerprint.json")
}

pub fn write_dist_fingerprint_sidecar(
    app_dir: &Path,
    app_name: &str,
    computed: &ComputedFingerprint,
) -> anyhow::Result<PathBuf> {
    let dist_dir = app_dir.join("dist");
    fs::create_dir_all(&dist_dir)?;
    let path = sidecar_path(app_dir);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let payload = BuildFingerprintSidecar {
        schema_version: 1,
        app: app_name.to_string(),
        build_fingerprint: computed.hex.clone(),
        target: computed.config.target_triple.clone(),
        profile: computed.config.profile.clone(),
        rustc_version: computed.config.rustc_version.clone(),
        file_count: computed.file_count,
        built_at_epoch_secs: now,
    };
    let json = serde_json::to_string_pretty(&payload)?;
    fs::write(&path, format!("{json}\n"))?;
    Ok(path)
}

pub fn read_dist_fingerprint_sidecar(
    app_dir: &Path,
) -> Result<Option<BuildFingerprintSidecar>, FingerprintError> {
    let path = sidecar_path(app_dir);
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path).map_err(|e| {
        FingerprintError::Stale(format!(
            "failed to read {}: {e}",
            path.display()
        ))
    })?;
    let parsed: BuildFingerprintSidecar = serde_json::from_str(&raw).map_err(|e| {
        FingerprintError::Stale(format!(
            "invalid JSON in {}: {e}",
            path.display()
        ))
    })?;
    Ok(Some(parsed))
}

pub fn verify_dist_fingerprint(
    app_dir: &Path,
    expected: &ComputedFingerprint,
) -> Result<BuildFingerprintSidecar, FingerprintError> {
    let index = app_dir.join("dist").join("index.html");
    if !index.exists() {
        return Err(FingerprintError::Stale(format!(
            "missing prebuilt {}",
            index.display()
        )));
    }
    let Some(sidecar) = read_dist_fingerprint_sidecar(app_dir)? else {
        return Err(FingerprintError::Stale(format!(
            "missing {} (prebuilt dist is unfingerprinted/stale; expected {})",
            sidecar_path(app_dir).display(),
            expected.hex
        )));
    };
    if sidecar.build_fingerprint != expected.hex {
        let triple_hint = if sidecar.target != expected.config.target_triple {
            format!(
                " (triple mismatch: dist sidecar={}, expected={})",
                sidecar.target, expected.config.target_triple
            )
        } else {
            String::new()
        };
        return Err(FingerprintError::Stale(format!(
            "stale dist/.build-fingerprint.json for {}: found {}, expected {}{}",
            app_dir.display(),
            sidecar.build_fingerprint,
            expected.hex,
            triple_hint
        )));
    }
    Ok(sidecar)
}
