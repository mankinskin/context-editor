//! Boundary diagnostics, failure bundles, probe traits, and replayable trace records.

use std::{
    collections::BTreeMap,
    fmt,
};

use serde::{
    Deserialize,
    Serialize,
};

use crate::{
    interaction::{
        ActionAck,
        InteractionLevel,
        InteractionStep,
    },
    scenario::{
        GenerationSafeId,
        ScenarioDescriptor,
    },
};

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum DiagnosticChannel {
    InputCapture,
    Raycast,
    Selection,
    Commands,
    WorkerTask,
    Inventory,
    Custom(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StepDiagnostic {
    pub index: usize,
    pub op: String,
    pub level: Option<InteractionLevel>,
    pub frame: u64,
    pub tick: u64,
    pub pointer_capture: Option<String>,
    pub raycast_target: Option<String>,
    pub selected: Vec<GenerationSafeId>,
    pub command_enqueued: Option<String>,
    pub worker_task: Option<String>,
    #[serde(default)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FailureDiagnosticBundle {
    pub scenario_id: String,
    pub seed: u64,
    pub failed_step: usize,
    pub reason: String,
    pub initial_state_hash: String,
    pub current_state_hash: String,
    pub steps: Vec<StepDiagnostic>,
}

impl fmt::Display for FailureDiagnosticBundle {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        writeln!(
            f,
            "FailureDiagnosticBundle [scenario={} seed=0x{:08x} failed_step={}]: {}",
            self.scenario_id, self.seed, self.failed_step, self.reason
        )?;
        writeln!(
            f,
            "  hashes: initial={} current={}",
            self.initial_state_hash, self.current_state_hash
        )?;
        for s in &self.steps {
            writeln!(
                f,
                "  step[{}] {} (level={:?} frame={} tick={}): capture={:?} raycast={:?} selected={:?} cmd={:?} task={:?}",
                s.index,
                s.op,
                s.level,
                s.frame,
                s.tick,
                s.pointer_capture,
                s.raycast_target,
                s.selected,
                s.command_enqueued,
                s.worker_task,
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for FailureDiagnosticBundle {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceStep {
    pub index: usize,
    pub step: InteractionStep,
    pub ack: Option<ActionAck>,
    pub diagnostic: StepDiagnostic,
    pub state_hash_after: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceRecord {
    pub schema_version: u32,
    pub scenario: ScenarioDescriptor,
    pub initial_state_hash: String,
    pub final_state_hash: String,
    pub steps: Vec<TraceStep>,
}

impl TraceRecord {
    pub const SCHEMA_VERSION: u32 = 1;

    pub fn new(
        scenario: ScenarioDescriptor,
        initial_state_hash: u64,
    ) -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            scenario,
            initial_state_hash: format!("0x{initial_state_hash:016x}"),
            final_state_hash: format!("0x{initial_state_hash:016x}"),
            steps: Vec::new(),
        }
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json_str(raw: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(raw)
    }
}

/// Transport-free diagnostic probe provider interface.
pub trait ProbeProvider {
    fn sample_step_diagnostic(
        &self,
        index: usize,
        op: &str,
        level: Option<InteractionLevel>,
        frame: u64,
    ) -> StepDiagnostic;

    fn sim_tick(&self) -> u64;

    fn state_hash(&self) -> u64;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        interaction::{
            MouseButtonKind,
            WaitPolicy,
        },
        scenario::{
            TargetRef,
            ViewportSpec,
        },
    };

    #[test]
    fn trace_record_and_failure_bundle_json_round_trip() {
        let scenario = ScenarioDescriptor {
            id: "econ-rts/worker-harvest".to_string(),
            app: "econ-rts".to_string(),
            fixture: "worker_harvest_recycled".to_string(),
            seed: 0x17C0_FFEE,
            viewport: ViewportSpec::new(1280, 720, 1.0),
            required_capabilities: vec!["in_process".to_string()],
            diagnostic_channels: vec![
                DiagnosticChannel::InputCapture,
                DiagnosticChannel::Raycast,
                DiagnosticChannel::Selection,
                DiagnosticChannel::Commands,
                DiagnosticChannel::WorkerTask,
                DiagnosticChannel::Inventory,
            ],
        };

        let mut trace = TraceRecord::new(scenario, 0x1234_5678_9abc_def0);
        let diag = StepDiagnostic {
            index: 0,
            op: "click(worker_1)".to_string(),
            level: Some(InteractionLevel::SemanticInput),
            frame: 3,
            tick: 1,
            pointer_capture: Some("WORLD_3D".to_string()),
            raycast_target: Some("Entity(1:1)".to_string()),
            selected: vec![GenerationSafeId::new(1, 1)],
            command_enqueued: None,
            worker_task: Some("Idle".to_string()),
            extra: BTreeMap::from([(
                "projected_px".to_string(),
                serde_json::json!([640.0, 360.0]),
            )]),
        };
        trace.steps.push(TraceStep {
            index: 0,
            step: InteractionStep::Click {
                level: InteractionLevel::SemanticInput,
                target: TargetRef::Alias("worker_1".to_string()),
                button: MouseButtonKind::Left,
                shift: false,
            },
            ack: Some(ActionAck {
                frame: 3,
                tick: 1,
                capture_owner: Some("econ_rts.marquee".to_string()),
                projected_px: Some([640.0, 360.0]),
            }),
            diagnostic: diag.clone(),
            state_hash_after: "0x1234_5678_9abc_def0".to_string(),
        });
        trace.steps.push(TraceStep {
            index: 1,
            step: InteractionStep::WaitUntil {
                predicate: "worker_harvest".to_string(),
                policy: WaitPolicy::new(70, 60, None),
            },
            ack: None,
            diagnostic: diag.clone(),
            state_hash_after: "0xdead_beef_cafe_babe".to_string(),
        });
        trace.final_state_hash = "0xdead_beef_cafe_babe".to_string();

        let json = trace.to_json_pretty().expect("serialize trace");
        let parsed = TraceRecord::from_json_str(&json).expect("parse trace");
        assert_eq!(parsed, trace);

        let bundle = FailureDiagnosticBundle {
            scenario_id: "econ-rts/worker-harvest".to_string(),
            seed: 0x17C0_FFEE,
            failed_step: 1,
            reason: "wait_until timed out".to_string(),
            initial_state_hash: trace.initial_state_hash.clone(),
            current_state_hash: trace.final_state_hash.clone(),
            steps: vec![diag],
        };
        let bjson = serde_json::to_string_pretty(&bundle).expect("serialize bundle");
        let bparsed: FailureDiagnosticBundle =
            serde_json::from_str(&bjson).expect("parse bundle");
        assert_eq!(bparsed, bundle);
        assert!(bundle.to_string().contains("econ-rts/worker-harvest"));
    }
}
