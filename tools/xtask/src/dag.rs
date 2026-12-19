//! Static DAG validation, transitive prerequisite closure, resource-token scheduler,
//! failure short-circuiting (`BLOCKED` with `root_cause_node_id`), and exit codes `0`–`5`.

use std::{
    collections::{
        BTreeMap,
        BTreeSet,
        VecDeque,
    },
    path::PathBuf,
    sync::{
        Arc,
        Mutex,
    },
    thread,
    time::{
        Duration,
        Instant,
    },
};

use serde::{
    Deserialize,
    Serialize,
};

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ExitCode {
    AllPassed = 0,
    TestFailed = 1,
    InvalidCliOrDag = 2,
    CapabilityUnavailable = 3,
    StaleFingerprint = 4,
    WatchdogTimeout = 5,
}

impl ExitCode {
    pub fn as_i32(self) -> i32 {
        self as i32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NodeStatus {
    Pass,
    Fail,
    Blocked,
    Skipped,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheFlag {
    Cold,
    Warm,
    None,
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum BrowserBackendArg {
    #[default]
    Auto,
    Local,
    Windows,
}

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum BrowserBackend {
    Local,
    Windows,
}

impl BrowserBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Windows => "windows",
        }
    }
}

pub fn detect_wsl2() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    if std::env::var_os("WSL_DISTRO_NAME").is_some()
        || std::env::var_os("WSL_INTEROP").is_some()
    {
        return true;
    }
    for proc_path in ["/proc/sys/kernel/osrelease", "/proc/version"] {
        if let Ok(text) = std::fs::read_to_string(proc_path) {
            let lower = text.to_ascii_lowercase();
            if lower.contains("microsoft") || lower.contains("wsl") {
                return true;
            }
        }
    }
    false
}

pub fn resolve_browser_backend_with(
    arg: BrowserBackendArg,
    is_wsl2: bool,
) -> BrowserBackend {
    match arg {
        BrowserBackendArg::Auto =>
            if is_wsl2 {
                BrowserBackend::Windows
            } else {
                BrowserBackend::Local
            },
        BrowserBackendArg::Local => BrowserBackend::Local,
        BrowserBackendArg::Windows => BrowserBackend::Windows,
    }
}

pub fn resolve_browser_backend(arg: BrowserBackendArg) -> BrowserBackend {
    resolve_browser_backend_with(arg, detect_wsl2())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Cargo,
    Trunk,
    Wasm32Target,
    Node,
    Playwright,
    WebGpu,
    Xvfb,
}

impl Capability {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cargo => "cargo",
            Self::Trunk => "trunk",
            Self::Wasm32Target => "wasm32-unknown-unknown",
            Self::Node => "node",
            Self::Playwright => "playwright",
            Self::WebGpu => "webgpu",
            Self::Xvfb => "xvfb-run",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceRequest {
    pub cpu: usize,
    pub browser_slot: bool,
    pub webgpu_slot: bool,
    pub native_paint_lock: bool,
    pub cargo_build: bool,
}

impl Default for ResourceRequest {
    fn default() -> Self {
        Self {
            cpu: 1,
            browser_slot: false,
            webgpu_slot: false,
            native_paint_lock: false,
            cargo_build: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ResourceBudget {
    pub cpu: usize,
    pub browser_slot: usize,
    pub webgpu_slot: usize,
    pub native_paint_lock: usize,
    pub cargo_build: usize,
}

impl ResourceBudget {
    pub fn with_cpus(cpus: usize) -> Self {
        Self {
            cpu: cpus.max(1),
            browser_slot: 1,
            webgpu_slot: 1,
            native_paint_lock: 1,
            cargo_build: 1,
        }
    }
}

#[derive(Default)]
struct ResourcePool {
    budget: ResourceBudget,
    used_cpu: usize,
    used_browser: usize,
    used_webgpu: usize,
    used_native_paint: usize,
    used_cargo_build: usize,
}

impl Default for ResourceBudget {
    fn default() -> Self {
        let cpus = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        Self::with_cpus(cpus)
    }
}

impl ResourcePool {
    fn new(budget: ResourceBudget) -> Self {
        Self {
            budget,
            ..Default::default()
        }
    }

    fn can_acquire(&self, req: &ResourceRequest) -> bool {
        let need_cpu = req.cpu.min(self.budget.cpu);
        self.used_cpu + need_cpu <= self.budget.cpu
            && (!req.browser_slot || self.used_browser < self.budget.browser_slot)
            && (!req.webgpu_slot || self.used_webgpu < self.budget.webgpu_slot)
            && (!req.native_paint_lock
                || self.used_native_paint < self.budget.native_paint_lock)
            && (!req.cargo_build || self.used_cargo_build < self.budget.cargo_build)
    }

    fn acquire(&mut self, req: &ResourceRequest) {
        let need_cpu = req.cpu.min(self.budget.cpu);
        self.used_cpu += need_cpu;
        if req.browser_slot {
            self.used_browser += 1;
        }
        if req.webgpu_slot {
            self.used_webgpu += 1;
        }
        if req.native_paint_lock {
            self.used_native_paint += 1;
        }
        if req.cargo_build {
            self.used_cargo_build += 1;
        }
    }

    fn release(&mut self, req: &ResourceRequest) {
        let need_cpu = req.cpu.min(self.budget.cpu);
        self.used_cpu = self.used_cpu.saturating_sub(need_cpu);
        if req.browser_slot {
            self.used_browser = self.used_browser.saturating_sub(1);
        }
        if req.webgpu_slot {
            self.used_webgpu = self.used_webgpu.saturating_sub(1);
        }
        if req.native_paint_lock {
            self.used_native_paint = self.used_native_paint.saturating_sub(1);
        }
        if req.cargo_build {
            self.used_cargo_build = self.used_cargo_build.saturating_sub(1);
        }
    }
}

#[derive(Clone, Debug)]
pub struct NodeSpec {
    pub id: String,
    pub aliases: Vec<String>,
    pub description: String,
    pub deps: Vec<String>,
    pub resources: ResourceRequest,
    pub required_capabilities: Vec<Capability>,
    pub opt_in: bool,
    pub headless_rust: bool,
    /// Pairs of expected baseline files (relative or absolute) checked before running when `--update` is false.
    pub required_baseline_files: Vec<PathBuf>,
}

impl NodeSpec {
    /// True when this node launches a real browser/WebGPU runtime (`W1`..`W4`, `L1`..`L4`).
    /// WASM build nodes (`B2`, `B3`) and headless Rust nodes (`B1`, `T1`..`T10`) return `false`.
    pub fn is_browser_execution(&self) -> bool {
        self.required_capabilities
            .iter()
            .any(|c| matches!(c, Capability::Playwright | Capability::WebGpu))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectionMode {
    pub browser: bool,
    pub include_opt_in: bool,
    pub headless_only: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NodeReport {
    pub id: String,
    pub aliases: Vec<String>,
    pub description: String,
    pub deps: Vec<String>,
    pub status: NodeStatus,
    pub duration_ms: u64,
    pub cache_hit: CacheFlag,
    #[serde(default, skip_serializing_if = "is_false")]
    pub receipt_reused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_key: Option<String>,
    pub build_fingerprint: Option<String>,
    pub root_cause_node_id: Option<String>,
    pub failure_reason: Option<String>,
    pub stdout_tail: String,
    pub stderr_tail: String,
    pub diagnostic_bundle_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_ms: Option<u64>,
    #[serde(skip)]
    pub failure_kind: Option<NodeFailureKind>,
}

impl NodeReport {
    pub fn for_node(node: &NodeSpec, status: NodeStatus) -> Self {
        Self {
            id: node.id.clone(),
            aliases: node.aliases.clone(),
            description: node.description.clone(),
            deps: node.deps.clone(),
            status,
            duration_ms: 0,
            cache_hit: CacheFlag::None,
            receipt_reused: false,
            receipt_key: None,
            build_fingerprint: None,
            root_cause_node_id: None,
            failure_reason: None,
            stdout_tail: String::new(),
            stderr_tail: String::new(),
            diagnostic_bundle_path: None,
            started_ms: None,
            finished_ms: None,
            failure_kind: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeFailureKind {
    Fail,
    Unavailable,
    StaleFingerprint,
    WatchdogTimeout,
}

#[derive(Clone, Debug)]
pub struct NodeExecutionResult {
    pub status: NodeStatus,
    pub cache_hit: CacheFlag,
    pub receipt_reused: bool,
    pub receipt_key: Option<String>,
    pub build_fingerprint: Option<String>,
    pub failure_reason: Option<String>,
    pub stdout: String,
    pub stderr: String,
    pub failure_kind: Option<NodeFailureKind>,
}

impl NodeExecutionResult {
    pub fn pass(cache_hit: CacheFlag, fp: Option<String>, stdout: String) -> Self {
        Self {
            status: NodeStatus::Pass,
            cache_hit,
            receipt_reused: false,
            receipt_key: None,
            build_fingerprint: fp,
            failure_reason: None,
            stdout,
            stderr: String::new(),
            failure_kind: None,
        }
    }

    pub fn pass_receipt_reused(fp: Option<String>, receipt_key: String, stdout: String) -> Self {
        Self {
            status: NodeStatus::Pass,
            cache_hit: CacheFlag::Warm,
            receipt_reused: true,
            receipt_key: Some(receipt_key),
            build_fingerprint: fp,
            failure_reason: None,
            stdout,
            stderr: String::new(),
            failure_kind: None,
        }
    }

    pub fn fail(
        kind: NodeFailureKind,
        reason: impl Into<String>,
        fp: Option<String>,
        stdout: String,
        stderr: String,
    ) -> Self {
        let status = match kind {
            NodeFailureKind::Unavailable => NodeStatus::Unavailable,
            _ => NodeStatus::Fail,
        };
        Self {
            status,
            cache_hit: CacheFlag::None,
            receipt_reused: false,
            receipt_key: None,
            build_fingerprint: fp,
            failure_reason: Some(reason.into()),
            stdout,
            stderr,
            failure_kind: Some(kind),
        }
    }
}

pub trait NodeExecutor: Send + Sync {
    fn execute(&self, node: &NodeSpec) -> NodeExecutionResult;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DagValidationError(pub String);

impl std::fmt::Display for DagValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for DagValidationError {}

#[derive(Clone, Debug)]
pub struct DagGraph {
    pub nodes: Vec<NodeSpec>,
    id_to_index: BTreeMap<String, usize>,
    alias_to_id: BTreeMap<String, String>,
}

impl DagGraph {
    pub fn validate_and_build(nodes: Vec<NodeSpec>) -> Result<Self, DagValidationError> {
        let mut id_to_index = BTreeMap::new();
        let mut alias_to_id = BTreeMap::new();

        for (idx, node) in nodes.iter().enumerate() {
            if node.id.trim().is_empty() {
                return Err(DagValidationError("empty node id".to_string()));
            }
            if id_to_index.insert(node.id.clone(), idx).is_some() {
                return Err(DagValidationError(format!(
                    "duplicate node id '{}'",
                    node.id
                )));
            }
            alias_to_id.insert(node.id.to_ascii_lowercase(), node.id.clone());
            for alias in &node.aliases {
                let key = alias.to_ascii_lowercase();
                if let Some(existing) = alias_to_id.get(&key) {
                    if existing != &node.id {
                        return Err(DagValidationError(format!(
                            "duplicate node alias '{}' shared by '{}' and '{}'",
                            alias, existing, node.id
                        )));
                    }
                }
                alias_to_id.insert(key, node.id.clone());
            }
        }

        // Check all prerequisites exist and no self-dependency
        for node in &nodes {
            for dep in &node.deps {
                if dep == &node.id {
                    return Err(DagValidationError(format!(
                        "node '{}' depends on itself (cycle)",
                        node.id
                    )));
                }
                if !id_to_index.contains_key(dep) {
                    return Err(DagValidationError(format!(
                        "node '{}' declares unknown prerequisite '{}'",
                        node.id, dep
                    )));
                }
            }
        }

        // Cycle detection via Kahn's topological sort
        let mut indegree = vec![0usize; nodes.len()];
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        for (idx, node) in nodes.iter().enumerate() {
            for dep in &node.deps {
                let dep_idx = id_to_index[dep];
                indegree[idx] += 1;
                dependents[dep_idx].push(idx);
            }
        }

        let mut queue = VecDeque::new();
        for (idx, &deg) in indegree.iter().enumerate() {
            if deg == 0 {
                queue.push_back(idx);
            }
        }

        let mut visited = 0usize;
        while let Some(u) = queue.pop_front() {
            visited += 1;
            for &v in &dependents[u] {
                indegree[v] -= 1;
                if indegree[v] == 0 {
                    queue.push_back(v);
                }
            }
        }

        if visited != nodes.len() {
            let cyclic: Vec<&str> = nodes
                .iter()
                .enumerate()
                .filter(|(i, _)| indegree[*i] > 0)
                .map(|(_, n)| n.id.as_str())
                .collect();
            return Err(DagValidationError(format!(
                "dependency cycle detected involving node(s): {}",
                cyclic.join(", ")
            )));
        }

        Ok(Self {
            nodes,
            id_to_index,
            alias_to_id,
        })
    }

    pub fn resolve_name(&self, name: &str) -> Option<&str> {
        let key = name.trim().to_ascii_lowercase();
        self.alias_to_id.get(&key).map(String::as_str)
    }

    pub fn get(&self, id: &str) -> Option<&NodeSpec> {
        self.id_to_index.get(id).map(|&i| &self.nodes[i])
    }

    /// Compute transitive prerequisite closure for `--filter` tokens or mode flags.
    /// - Bare mode (`browser: false, include_opt_in: false, headless_only: false`) selects
    ///   only headless Rust non-opt-in nodes (`B1`, `T1`..`T10`), matching `--headless-only`.
    /// - `--include-opt-in` alone remains backward compatible (selects all non-opt-in + opt-in
    ///   nodes, matching `--all` / `--browser --include-opt-in`), unless `--headless-only` is set.
    /// - Explicit `--filter` tokens NEVER broaden beyond their exact transitive prerequisite closure.
    pub fn select_nodes(
        &self,
        filters: &[String],
        mode: SelectionMode,
    ) -> Result<BTreeSet<String>, DagValidationError> {
        if mode.headless_only && mode.browser {
            return Err(DagValidationError(
                "cannot combine --headless-only with --browser/--all".to_string(),
            ));
        }

        let mut selected = BTreeSet::new();

        if filters.is_empty() {
            let include_browser = (mode.browser || mode.include_opt_in) && !mode.headless_only;
            let mut roots = Vec::new();
            for node in &self.nodes {
                let include = if node.opt_in {
                    mode.include_opt_in && (!mode.headless_only || node.headless_rust)
                } else if node.headless_rust {
                    true
                } else {
                    include_browser
                };
                if include {
                    roots.push(node.id.clone());
                }
            }
            for r in roots {
                self.add_transitive_deps(&r, &mut selected);
            }
            return Ok(selected);
        }

        for raw in filters {
            for token in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let Some(resolved) = self.resolve_name(token) else {
                    return Err(DagValidationError(format!(
                        "unknown --filter node or alias '{token}'"
                    )));
                };
                self.add_transitive_deps(resolved, &mut selected);
            }
        }

        if selected.is_empty() {
            return Err(DagValidationError(
                "--filter produced an empty node selection".to_string(),
            ));
        }

        if mode.headless_only {
            let non_headless: Vec<&str> = selected
                .iter()
                .filter_map(|id| self.get(id))
                .filter(|n| !n.headless_rust)
                .map(|n| n.id.as_str())
                .collect();
            if !non_headless.is_empty() {
                return Err(DagValidationError(format!(
                    "--headless-only cannot be combined with non-headless --filter node(s): {}",
                    non_headless.join(", ")
                )));
            }
        }

        Ok(selected)
    }

    /// Backwards-compatible wrapper around `select_nodes` (bare default is headless-only).
    pub fn select_closure(
        &self,
        filters: &[String],
        include_opt_in: bool,
        headless_only: bool,
    ) -> Result<BTreeSet<String>, DagValidationError> {
        self.select_nodes(
            filters,
            SelectionMode {
                browser: false,
                include_opt_in,
                headless_only,
            },
        )
    }

    /// True if any selected node launches a real browser/WebGPU runtime.
    pub fn selected_requires_browser(&self, selected: &BTreeSet<String>) -> bool {
        selected
            .iter()
            .filter_map(|id| self.get(id))
            .any(NodeSpec::is_browser_execution)
    }

    /// Union of capabilities required by all selected nodes.
    pub fn required_capabilities_for(&self, selected: &BTreeSet<String>) -> BTreeSet<Capability> {
        let mut caps = BTreeSet::new();
        for id in selected {
            if let Some(node) = self.get(id) {
                for &cap in &node.required_capabilities {
                    caps.insert(cap);
                }
            }
        }
        caps
    }

    fn add_transitive_deps(&self, id: &str, out: &mut BTreeSet<String>) {
        if !out.insert(id.to_string()) {
            return;
        }
        if let Some(node) = self.get(id) {
            for dep in &node.deps {
                self.add_transitive_deps(dep, out);
            }
        }
    }

    /// Pre-flight baseline existence validation before launching any browser or build.
    pub fn validate_selected_baselines(
        &self,
        selected: &BTreeSet<String>,
        update_baselines: bool,
    ) -> Result<(), DagValidationError> {
        if update_baselines {
            return Ok(());
        }
        let mut missing = Vec::new();
        for id in selected {
            if let Some(node) = self.get(id) {
                for path in &node.required_baseline_files {
                    if !path.exists() {
                        missing.push(format!("{} (for node {})", path.display(), node.id));
                    }
                }
            }
        }
        if !missing.is_empty() {
            return Err(DagValidationError(format!(
                "missing committed visual baseline file(s) without --update:\n  {}\nPass --update to intentionally create or refresh baselines.",
                missing.join("\n  ")
            )));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct DagRunSummary {
    pub exit_code: ExitCode,
    pub total_duration: Duration,
    pub reports: Vec<NodeReport>,
}

pub fn execute_dag(
    graph: &DagGraph,
    selected: &BTreeSet<String>,
    budget: ResourceBudget,
    executor: Arc<dyn NodeExecutor>,
    diag_dir: Option<&PathBuf>,
) -> DagRunSummary {
    let run_start = Instant::now();
    let mut reports_by_id: BTreeMap<String, NodeReport> = BTreeMap::new();

    for node in &graph.nodes {
        if !selected.contains(&node.id) {
            reports_by_id.insert(node.id.clone(), NodeReport::for_node(node, NodeStatus::Skipped));
        }
    }

    let mut pending: BTreeSet<String> = selected.clone();
    let mut running: BTreeSet<String> = BTreeSet::new();
    let mut pool = ResourcePool::new(budget);

    struct CompletedMsg {
        id: String,
        duration: Duration,
        started_ms: u64,
        finished_ms: u64,
        result: NodeExecutionResult,
    }
    let completed_queue: Arc<Mutex<Vec<CompletedMsg>>> =
        Arc::new(Mutex::new(Vec::new()));

    thread::scope(|scope| {
        while !pending.is_empty() || !running.is_empty() {
            // 1. Drain completed workers and release resources.
            let drained: Vec<CompletedMsg> = {
                let mut q = completed_queue.lock().unwrap();
                q.drain(..).collect()
            };
            for msg in drained {
                running.remove(&msg.id);
                let node = graph.get(&msg.id).expect("valid node");
                pool.release(&node.resources);

                let (stdout_tail, stderr_tail) = (
                    crate::process::tail_lines(&msg.result.stdout, 40),
                    crate::process::tail_lines(&msg.result.stderr, 40),
                );
                let mut diag_path = None;
                if matches!(
                    msg.result.status,
                    NodeStatus::Fail | NodeStatus::Unavailable
                ) {
                    if let Some(dir) = diag_dir {
                        let _ = std::fs::create_dir_all(dir);
                        let path = dir.join(format!("{}.log", msg.id));
                        let body = format!(
                            "NODE: {}\nSTATUS: {:?}\nREASON: {}\n\n--- STDOUT ---\n{}\n\n--- STDERR ---\n{}\n",
                            msg.id,
                            msg.result.status,
                            msg.result.failure_reason.as_deref().unwrap_or(""),
                            msg.result.stdout,
                            msg.result.stderr
                        );
                        if std::fs::write(&path, body).is_ok() {
                            diag_path = Some(path.display().to_string());
                        }
                    }
                }

                reports_by_id.insert(
                    msg.id.clone(),
                    NodeReport {
                        id: node.id.clone(),
                        aliases: node.aliases.clone(),
                        description: node.description.clone(),
                        deps: node.deps.clone(),
                        status: msg.result.status,
                        duration_ms: msg.duration.as_millis() as u64,
                        cache_hit: msg.result.cache_hit,
                        receipt_reused: msg.result.receipt_reused,
                        receipt_key: msg.result.receipt_key,
                        build_fingerprint: msg.result.build_fingerprint,
                        root_cause_node_id: None,
                        failure_reason: msg.result.failure_reason,
                        stdout_tail,
                        stderr_tail,
                        diagnostic_bundle_path: diag_path,
                        started_ms: Some(msg.started_ms),
                        finished_ms: Some(msg.finished_ms),
                        failure_kind: msg.result.failure_kind,
                    },
                );
            }

            // 2. Mark any pending node whose prerequisite failed/blocked/unavailable as BLOCKED.
            loop {
                let mut newly_blocked: Vec<(String, String)> = Vec::new();
                for id in &pending {
                    let node = graph.get(id).expect("valid node");
                    for dep in &node.deps {
                        if let Some(dep_rep) = reports_by_id.get(dep) {
                            match dep_rep.status {
                                NodeStatus::Fail | NodeStatus::Unavailable => {
                                    newly_blocked.push((id.clone(), dep.clone()));
                                    break;
                                }
                                NodeStatus::Blocked => {
                                    let root = dep_rep
                                        .root_cause_node_id
                                        .clone()
                                        .unwrap_or_else(|| dep.clone());
                                    newly_blocked.push((id.clone(), root));
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                if newly_blocked.is_empty() {
                    break;
                }
                for (id, root_cause) in newly_blocked {
                    pending.remove(&id);
                    let node = graph.get(&id).expect("valid node");
                    let mut rep = NodeReport::for_node(node, NodeStatus::Blocked);
                    rep.root_cause_node_id = Some(root_cause.clone());
                    rep.failure_reason = Some(format!(
                        "blocked by upstream failure in '{root_cause}'"
                    ));
                    reports_by_id.insert(id, rep);
                }
            }

            // 3. Dispatch all ready pending nodes within resource token limits (unless interrupted).
            if crate::process::interrupted_signal().is_some() {
                if running.is_empty() && !pending.is_empty() {
                    let remaining: Vec<String> =
                        pending.iter().cloned().collect();
                    for id in remaining {
                        pending.remove(&id);
                        let node = graph.get(&id).expect("valid node");
                        let mut rep =
                            NodeReport::for_node(node, NodeStatus::Blocked);
                        rep.root_cause_node_id =
                            Some("signal_interrupt".to_string());
                        rep.failure_reason = Some(
                            "aborted due to termination signal".to_string(),
                        );
                        reports_by_id.insert(id, rep);
                    }
                }
            } else {
                let ready_ids: Vec<String> = pending
                    .iter()
                    .filter(|id| {
                        let node = graph.get(id).expect("valid node");
                        node.deps.iter().all(|dep| {
                            reports_by_id
                                .get(dep)
                                .is_some_and(|r| r.status == NodeStatus::Pass)
                        })
                    })
                    .cloned()
                    .collect();

                for id in ready_ids {
                    let node = graph.get(&id).expect("valid node").clone();
                    if pool.can_acquire(&node.resources) {
                        pool.acquire(&node.resources);
                        pending.remove(&id);
                        running.insert(id.clone());
                        let exec = Arc::clone(&executor);
                        let q = Arc::clone(&completed_queue);
                        scope.spawn(move || {
                            let t0 = Instant::now();
                            let started_ms = t0
                                .saturating_duration_since(run_start)
                                .as_millis()
                                as u64;
                            let res = exec.execute(&node);
                            let elapsed = t0.elapsed();
                            let finished_ms = started_ms
                                .saturating_add(elapsed.as_millis() as u64);
                            q.lock().unwrap().push(CompletedMsg {
                                id: node.id.clone(),
                                duration: elapsed,
                                started_ms,
                                finished_ms,
                                result: res,
                            });
                        });
                    }
                }
            }

            if !running.is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
        }
    });

    let reports: Vec<NodeReport> = graph
        .nodes
        .iter()
        .map(|n| reports_by_id.remove(&n.id).expect("report for node"))
        .collect();

    let exit_code = compute_exit_code(&reports);
    DagRunSummary {
        exit_code,
        total_duration: run_start.elapsed(),
        reports,
    }
}

pub fn compute_exit_code(reports: &[NodeReport]) -> ExitCode {
    let mut has_stale = false;
    let mut has_timeout = false;
    let mut has_unavailable = false;
    let mut has_fail = false;

    for r in reports {
        match r.failure_kind {
            Some(NodeFailureKind::StaleFingerprint) => has_stale = true,
            Some(NodeFailureKind::WatchdogTimeout) => has_timeout = true,
            Some(NodeFailureKind::Unavailable) => has_unavailable = true,
            Some(NodeFailureKind::Fail) => has_fail = true,
            None => {
                if r.status == NodeStatus::Unavailable {
                    has_unavailable = true;
                } else if r.status == NodeStatus::Fail {
                    has_fail = true;
                }
            }
        }
    }

    if has_stale {
        ExitCode::StaleFingerprint
    } else if has_timeout {
        ExitCode::WatchdogTimeout
    } else if has_unavailable {
        ExitCode::CapabilityUnavailable
    } else if has_fail {
        ExitCode::TestFailed
    } else {
        ExitCode::AllPassed
    }
}
