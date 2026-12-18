//! 3-level interaction fidelity contract, step definitions, wait policies, and acks.

use serde::{
    Deserialize,
    Serialize,
};
use thiserror::Error;

use crate::scenario::TargetRef;

/// Explicit 3-level interaction fidelity contract.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum InteractionLevel {
    PhysicalInput,
    SemanticInput,
    DomainCommand,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize,
)]
pub enum MouseButtonKind {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitPolicy {
    pub max_frames: u32,
    pub max_ticks: u64,
    pub timeout_ms: Option<u64>,
}

impl WaitPolicy {
    pub const fn new(
        max_frames: u32,
        max_ticks: u64,
        timeout_ms: Option<u64>,
    ) -> Self {
        Self {
            max_frames,
            max_ticks,
            timeout_ms,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitOutcome {
    pub frames_elapsed: u32,
    pub ticks_elapsed: u64,
    pub final_frame: u64,
    pub final_tick: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionAck {
    pub frame: u64,
    pub tick: u64,
    pub capture_owner: Option<String>,
    pub projected_px: Option<[f32; 2]>,
}

/// Ordered cross-driver scenario steps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum InteractionStep {
    Click {
        level: InteractionLevel,
        target: TargetRef,
        button: MouseButtonKind,
        #[serde(default)]
        shift: bool,
    },
    Drag {
        level: InteractionLevel,
        from: TargetRef,
        to: TargetRef,
        button: MouseButtonKind,
        #[serde(default = "default_drag_steps")]
        steps: u32,
        #[serde(default)]
        shift: bool,
    },
    Wheel {
        level: InteractionLevel,
        target: Option<TargetRef>,
        delta_y: f32,
    },
    KeyTap {
        level: InteractionLevel,
        key: String,
    },
    KeyChord {
        level: InteractionLevel,
        modifiers: Vec<String>,
        key: String,
    },
    DomainCommand {
        level: InteractionLevel,
        command: String,
        payload: serde_json::Value,
    },
    WaitUntil {
        predicate: String,
        policy: WaitPolicy,
    },
    Assert {
        predicate: String,
        expected: serde_json::Value,
    },
}

const fn default_drag_steps() -> u32 {
    4
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum InteractionValidationError {
    #[error("PhysicalInput step '{op}' requires ViewportPx target, found Alias")]
    PhysicalRequiresViewportPx { op: &'static str },
    #[error("SemanticInput step '{op}' requires Alias target, found ViewportPx")]
    SemanticRequiresAlias { op: &'static str },
    #[error("pointer/keyboard step '{op}' cannot run at DomainCommand level")]
    InputStepCannotBeDomainCommand { op: &'static str },
    #[error("DomainCommand step '{command}' must declare InteractionLevel::DomainCommand")]
    DomainCommandRequiresDomainLevel { command: String },
    #[error("Drag step must have steps >= 1")]
    ZeroDragSteps,
}

impl InteractionStep {
    pub fn op_name(&self) -> &'static str {
        match self {
            Self::Click { .. } => "click",
            Self::Drag { .. } => "drag",
            Self::Wheel { .. } => "wheel",
            Self::KeyTap { .. } => "key_tap",
            Self::KeyChord { .. } => "key_chord",
            Self::DomainCommand { .. } => "domain_command",
            Self::WaitUntil { .. } => "wait_until",
            Self::Assert { .. } => "assert",
        }
    }

    pub fn level(&self) -> Option<InteractionLevel> {
        match self {
            Self::Click { level, .. }
            | Self::Drag { level, .. }
            | Self::Wheel { level, .. }
            | Self::KeyTap { level, .. }
            | Self::KeyChord { level, .. }
            | Self::DomainCommand { level, .. } => Some(*level),
            Self::WaitUntil { .. } | Self::Assert { .. } => None,
        }
    }

    pub fn validate(&self) -> Result<(), InteractionValidationError> {
        let validate_target =
            |op: &'static str,
             level: InteractionLevel,
             target: &TargetRef|
             -> Result<(), InteractionValidationError> {
                match (level, target) {
                    (InteractionLevel::PhysicalInput, TargetRef::ViewportPx(_)) => Ok(()),
                    (InteractionLevel::PhysicalInput, TargetRef::Alias(_)) => {
                        Err(InteractionValidationError::PhysicalRequiresViewportPx { op })
                    }
                    (InteractionLevel::SemanticInput, TargetRef::Alias(_)) => Ok(()),
                    (InteractionLevel::SemanticInput, TargetRef::ViewportPx(_)) => {
                        Err(InteractionValidationError::SemanticRequiresAlias { op })
                    }
                    (InteractionLevel::DomainCommand, _) => {
                        Err(InteractionValidationError::InputStepCannotBeDomainCommand { op })
                    }
                }
            };

        match self {
            Self::Click { level, target, .. } => {
                validate_target("click", *level, target)
            }
            Self::Drag {
                level,
                from,
                to,
                steps,
                ..
            } => {
                if *steps == 0 {
                    return Err(InteractionValidationError::ZeroDragSteps);
                }
                validate_target("drag", *level, from)?;
                validate_target("drag", *level, to)
            }
            Self::Wheel { level, target, .. } => {
                if *level == InteractionLevel::DomainCommand {
                    return Err(
                        InteractionValidationError::InputStepCannotBeDomainCommand {
                            op: "wheel",
                        },
                    );
                }
                if let Some(t) = target {
                    validate_target("wheel", *level, t)?;
                }
                Ok(())
            }
            Self::KeyTap { level, .. } => {
                if *level == InteractionLevel::DomainCommand {
                    return Err(
                        InteractionValidationError::InputStepCannotBeDomainCommand {
                            op: "key_tap",
                        },
                    );
                }
                Ok(())
            }
            Self::KeyChord { level, .. } => {
                if *level == InteractionLevel::DomainCommand {
                    return Err(
                        InteractionValidationError::InputStepCannotBeDomainCommand {
                            op: "key_chord",
                        },
                    );
                }
                Ok(())
            }
            Self::DomainCommand { level, command, .. } => {
                if *level != InteractionLevel::DomainCommand {
                    return Err(
                        InteractionValidationError::DomainCommandRequiresDomainLevel {
                            command: command.clone(),
                        },
                    );
                }
                Ok(())
            }
            Self::WaitUntil { .. } | Self::Assert { .. } => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interaction_step_validates_levels_and_targets() {
        let valid_phys = InteractionStep::Click {
            level: InteractionLevel::PhysicalInput,
            target: TargetRef::ViewportPx([640.0, 360.0]),
            button: MouseButtonKind::Left,
            shift: false,
        };
        assert!(valid_phys.validate().is_ok());

        let valid_sem = InteractionStep::Click {
            level: InteractionLevel::SemanticInput,
            target: TargetRef::Alias("worker_1".to_string()),
            button: MouseButtonKind::Left,
            shift: false,
        };
        assert!(valid_sem.validate().is_ok());

        let bad_phys = InteractionStep::Click {
            level: InteractionLevel::PhysicalInput,
            target: TargetRef::Alias("worker_1".to_string()),
            button: MouseButtonKind::Left,
            shift: false,
        };
        assert_eq!(
            bad_phys.validate().unwrap_err(),
            InteractionValidationError::PhysicalRequiresViewportPx { op: "click" }
        );

        let bad_sem = InteractionStep::Click {
            level: InteractionLevel::SemanticInput,
            target: TargetRef::ViewportPx([10.0, 20.0]),
            button: MouseButtonKind::Right,
            shift: false,
        };
        assert_eq!(
            bad_sem.validate().unwrap_err(),
            InteractionValidationError::SemanticRequiresAlias { op: "click" }
        );

        let bad_input_domain = InteractionStep::KeyTap {
            level: InteractionLevel::DomainCommand,
            key: "Space".to_string(),
        };
        assert_eq!(
            bad_input_domain.validate().unwrap_err(),
            InteractionValidationError::InputStepCannotBeDomainCommand { op: "key_tap" }
        );

        let bad_cmd_level = InteractionStep::DomainCommand {
            level: InteractionLevel::SemanticInput,
            command: "Harvest".to_string(),
            payload: serde_json::json!({}),
        };
        assert_eq!(
            bad_cmd_level.validate().unwrap_err(),
            InteractionValidationError::DomainCommandRequiresDomainLevel {
                command: "Harvest".to_string()
            }
        );

        let good_cmd = InteractionStep::DomainCommand {
            level: InteractionLevel::DomainCommand,
            command: "Harvest".to_string(),
            payload: serde_json::json!({"worker": "worker_1"}),
        };
        assert!(good_cmd.validate().is_ok());
    }
}
