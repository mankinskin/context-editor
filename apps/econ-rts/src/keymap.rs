//! Compile-time validated layered keymap profiles for `apps/econ-rts` (`P0.4b`).

use std::collections::HashSet;

use kernel_input::{
    ActionMeta,
    AppAction,
    CameraAction,
    GlobalAction,
    Key,
    KeyBinding,
    KeyChord,
    KeymapLayer,
    KeymapProfile,
    MouseBtn,
};
use ui_shell::PaletteAction;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RtsAction {
    TogglePause,
    ToggleBuildDrawer,
    ToggleEconomyLedger,
    ToggleHandCraft,
    RotateBlueprint,
    ToggleGridSnap,
    PossessProtagonist,
    ToggleFirstPerson,
    ContextualInteract,
    DropCarriedItem,
    CancelConstruction,
    CycleSubgroup,
    ReleaseToAutonomous,
    SelectAllUnits,
    RecallGroup1,
    RecallGroup2,
    RecallGroup3,
    RecallGroup4,
    RecallGroup5,
    RecallGroup6,
    RecallGroup7,
    RecallGroup8,
    RecallGroup9,
    AssignGroup1,
    AssignGroup2,
    AssignGroup3,
    AssignGroup4,
    AssignGroup5,
    AssignGroup6,
    AssignGroup7,
    AssignGroup8,
    AssignGroup9,
    ShiftHold,
}

impl RtsAction {
    #[inline]
    pub const fn recall_group_index(self) -> Option<usize> {
        match self {
            Self::RecallGroup1 => Some(0),
            Self::RecallGroup2 => Some(1),
            Self::RecallGroup3 => Some(2),
            Self::RecallGroup4 => Some(3),
            Self::RecallGroup5 => Some(4),
            Self::RecallGroup6 => Some(5),
            Self::RecallGroup7 => Some(6),
            Self::RecallGroup8 => Some(7),
            Self::RecallGroup9 => Some(8),
            _ => None,
        }
    }

    #[inline]
    pub const fn assign_group_index(self) -> Option<usize> {
        match self {
            Self::AssignGroup1 => Some(0),
            Self::AssignGroup2 => Some(1),
            Self::AssignGroup3 => Some(2),
            Self::AssignGroup4 => Some(3),
            Self::AssignGroup5 => Some(4),
            Self::AssignGroup6 => Some(5),
            Self::AssignGroup7 => Some(6),
            Self::AssignGroup8 => Some(7),
            Self::AssignGroup9 => Some(8),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EconRtsAction {
    Global(GlobalAction),
    Camera(CameraAction),
    Rts(RtsAction),
}

impl AppAction for EconRtsAction {
    fn meta(self) -> ActionMeta {
        match self {
            Self::Global(GlobalAction::OpenCommandPalette) => ActionMeta {
                id: "global.command_palette",
                label: "Command Palette",
                description: "Open fuzzy Command Palette",
            },
            Self::Global(GlobalAction::CloseModal) => ActionMeta {
                id: "global.close_modal",
                label: "Close / Cancel",
                description: "Close modal, cancel blueprint placement, or exit possession",
            },
            Self::Global(GlobalAction::ConfirmModal) => ActionMeta {
                id: "global.confirm_modal",
                label: "Confirm",
                description: "Confirm active modal selection",
            },
            Self::Global(_) => ActionMeta {
                id: "global.action",
                label: "Global Action",
                description: "Global action",
            },
            Self::Camera(CameraAction::MoveForward) => ActionMeta {
                id: "camera.move_forward",
                label: "Move / Pan Forward",
                description: "Move protagonist or pan strategic camera forward",
            },
            Self::Camera(CameraAction::MoveBackward) => ActionMeta {
                id: "camera.move_backward",
                label: "Move / Pan Backward",
                description: "Move protagonist or pan strategic camera backward",
            },
            Self::Camera(CameraAction::MoveLeft) => ActionMeta {
                id: "camera.move_left",
                label: "Move / Pan Left",
                description: "Move protagonist or pan strategic camera left",
            },
            Self::Camera(CameraAction::MoveRight) => ActionMeta {
                id: "camera.move_right",
                label: "Move / Pan Right",
                description: "Move protagonist or pan strategic camera right",
            },
            Self::Camera(CameraAction::LookHold) => ActionMeta {
                id: "camera.look_hold",
                label: "Free-Look Hold",
                description: "Hold MMB to unlock free-look camera in Possessed mode",
            },
            Self::Camera(CameraAction::OrbitHold) => ActionMeta {
                id: "camera.orbit_hold",
                label: "Orbit Camera",
                description: "Hold MMB to orbit the strategic camera",
            },
            Self::Camera(CameraAction::ZoomIn) => ActionMeta {
                id: "camera.zoom_in",
                label: "Zoom In",
                description: "Zoom camera in (transitions into Possessed mode below handoff)",
            },
            Self::Camera(CameraAction::ZoomOut) => ActionMeta {
                id: "camera.zoom_out",
                label: "Zoom Out",
                description: "Zoom camera out (transitions to Strategic mode above handoff)",
            },
            Self::Camera(_) => ActionMeta {
                id: "camera.action",
                label: "Camera",
                description: "RTS camera navigation",
            },
            Self::Rts(RtsAction::TogglePause) => ActionMeta {
                id: "rts.toggle_pause",
                label: "Pause / Resume",
                description: "Pause or resume the deterministic simulation clock",
            },
            Self::Rts(RtsAction::ToggleBuildDrawer) => ActionMeta {
                id: "rts.toggle_build_drawer",
                label: "Toggle Build Drawer",
                description: "Open or close the categorized structure Build Drawer",
            },
            Self::Rts(RtsAction::ToggleEconomyLedger) => ActionMeta {
                id: "rts.toggle_economy_ledger",
                label: "Toggle Economy Ledger",
                description: "Open or close the Economy & Contract Ledger",
            },
            Self::Rts(RtsAction::ToggleHandCraft) => ActionMeta {
                id: "rts.toggle_hand_craft",
                label: "Toggle Hand-Craft",
                description: "Open or close the 0-tech Hand-Craft popover",
            },
            Self::Rts(RtsAction::RotateBlueprint) => ActionMeta {
                id: "rts.rotate_blueprint",
                label: "Rotate Blueprint",
                description: "Rotate active structure blueprint by 90° (15° with Shift)",
            },
            Self::Rts(RtsAction::ToggleGridSnap) => ActionMeta {
                id: "rts.toggle_grid_snap",
                label: "Toggle Grid Snap",
                description: "Toggle structure placement between free and 1m grid-snapped",
            },
            Self::Rts(RtsAction::PossessProtagonist) => ActionMeta {
                id: "rts.possess_protagonist",
                label: "Possess Protagonist",
                description: "Swoop camera to 3rd-person Possessed mode on the protagonist",
            },
            Self::Rts(RtsAction::ToggleFirstPerson) => ActionMeta {
                id: "rts.toggle_first_person",
                label: "Toggle First-Person",
                description: "Toggle between 3rd-person over-shoulder and 1st-person view",
            },
            Self::Rts(RtsAction::ContextualInteract) => ActionMeta {
                id: "rts.contextual_interact",
                label: "Contextual Interact",
                description: "Interact with nearest node, pile, cart, or construction site",
            },
            Self::Rts(RtsAction::DropCarriedItem) => ActionMeta {
                id: "rts.drop_carried_item",
                label: "Drop Carried Item",
                description: "Drop carried items onto the ground as a conserved GroundPile",
            },
            Self::Rts(RtsAction::CancelConstruction) => ActionMeta {
                id: "rts.cancel_construction",
                label: "Cancel Construction",
                description: "Cancel selected construction site and spill delivered materials",
            },
            Self::Rts(RtsAction::CycleSubgroup) => ActionMeta {
                id: "rts.cycle_subgroup",
                label: "Cycle Subgroup",
                description: "Cycle subgroup focus within the current selection",
            },
            Self::Rts(RtsAction::ReleaseToAutonomous) => ActionMeta {
                id: "rts.release_to_autonomous",
                label: "Release to Autonomous",
                description: "Release selected DirectSquad units back to Autonomous mode",
            },
            Self::Rts(RtsAction::SelectAllUnits) => ActionMeta {
                id: "rts.select_all_units",
                label: "Select All Units",
                description: "Select all player mobile units",
            },
            Self::Rts(a) if a.recall_group_index().is_some() => ActionMeta {
                id: "rts.recall_group",
                label: "Recall Control Group",
                description: "Recall control group 1-9 (double-tap to center camera)",
            },
            Self::Rts(a) if a.assign_group_index().is_some() => ActionMeta {
                id: "rts.assign_group",
                label: "Assign Control Group",
                description: "Assign selected units to control group 1-9",
            },
            Self::Rts(RtsAction::ShiftHold) => ActionMeta {
                id: "rts.shift_hold",
                label: "Shift Modifier",
                description: "Multi-select / continuous placement / fine rotation modifier",
            },
            Self::Rts(_) => ActionMeta {
                id: "rts.action",
                label: "RTS Action",
                description: "RTS action",
            },
        }
    }

    fn as_global(self) -> Option<GlobalAction> {
        match self {
            Self::Global(a) => Some(a),
            _ => None,
        }
    }

    fn as_camera(self) -> Option<CameraAction> {
        match self {
            Self::Camera(a) => Some(a),
            _ => None,
        }
    }
}

pub const LAYER_RTS_GLOBAL: KeymapLayer<EconRtsAction> = KeymapLayer {
    id: "rts_global",
    bindings: &[
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyK),
            EconRtsAction::Global(GlobalAction::OpenCommandPalette),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Escape),
            EconRtsAction::Global(GlobalAction::CloseModal),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Enter),
            EconRtsAction::Global(GlobalAction::ConfirmModal),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Space),
            EconRtsAction::Rts(RtsAction::TogglePause),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyB),
            EconRtsAction::Rts(RtsAction::ToggleBuildDrawer),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyL),
            EconRtsAction::Rts(RtsAction::ToggleEconomyLedger),
        ),
        KeyBinding::press(
            KeyChord::key_allow_shift(Key::KeyR),
            EconRtsAction::Rts(RtsAction::RotateBlueprint),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyG),
            EconRtsAction::Rts(RtsAction::ToggleGridSnap),
        ),
        KeyBinding::press(
            KeyChord::key(Key::F1),
            EconRtsAction::Rts(RtsAction::PossessProtagonist),
        ),
        KeyBinding::hold(
            KeyChord::scroll_up(),
            EconRtsAction::Camera(CameraAction::ZoomIn),
        ),
        KeyBinding::hold(
            KeyChord::scroll_down(),
            EconRtsAction::Camera(CameraAction::ZoomOut),
        ),
        KeyBinding::hold(
            KeyChord::shift(Key::ShiftLeft),
            EconRtsAction::Rts(RtsAction::ShiftHold),
        ),
        KeyBinding::hold(
            KeyChord::shift(Key::ShiftRight),
            EconRtsAction::Rts(RtsAction::ShiftHold),
        ),
    ],
};

pub const LAYER_POSSESSED: KeymapLayer<EconRtsAction> = KeymapLayer {
    id: "rts_possessed",
    bindings: &[
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyW),
            EconRtsAction::Camera(CameraAction::MoveForward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyS),
            EconRtsAction::Camera(CameraAction::MoveBackward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyA),
            EconRtsAction::Camera(CameraAction::MoveLeft),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyD),
            EconRtsAction::Camera(CameraAction::MoveRight),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyV),
            EconRtsAction::Rts(RtsAction::ToggleFirstPerson),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyE),
            EconRtsAction::Rts(RtsAction::ContextualInteract),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyQ),
            EconRtsAction::Rts(RtsAction::DropCarriedItem),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyC),
            EconRtsAction::Rts(RtsAction::ToggleHandCraft),
        ),
        KeyBinding::hold(
            KeyChord::mouse(MouseBtn::Middle),
            EconRtsAction::Camera(CameraAction::LookHold),
        ),
    ],
};

pub const LAYER_STRATEGIC_RTS: KeymapLayer<EconRtsAction> = KeymapLayer {
    id: "rts_strategic",
    bindings: &[
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyW),
            EconRtsAction::Camera(CameraAction::MoveForward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyS),
            EconRtsAction::Camera(CameraAction::MoveBackward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyA),
            EconRtsAction::Camera(CameraAction::MoveLeft),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyD),
            EconRtsAction::Camera(CameraAction::MoveRight),
        ),
        KeyBinding::hold(
            KeyChord::mouse(MouseBtn::Middle),
            EconRtsAction::Camera(CameraAction::OrbitHold),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyU),
            EconRtsAction::Rts(RtsAction::ReleaseToAutonomous),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyA),
            EconRtsAction::Rts(RtsAction::SelectAllUnits),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyX),
            EconRtsAction::Rts(RtsAction::CancelConstruction),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Delete),
            EconRtsAction::Rts(RtsAction::CancelConstruction),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Tab),
            EconRtsAction::Rts(RtsAction::CycleSubgroup),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit1),
            EconRtsAction::Rts(RtsAction::RecallGroup1),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit2),
            EconRtsAction::Rts(RtsAction::RecallGroup2),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit3),
            EconRtsAction::Rts(RtsAction::RecallGroup3),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit4),
            EconRtsAction::Rts(RtsAction::RecallGroup4),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit5),
            EconRtsAction::Rts(RtsAction::RecallGroup5),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit6),
            EconRtsAction::Rts(RtsAction::RecallGroup6),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit7),
            EconRtsAction::Rts(RtsAction::RecallGroup7),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit8),
            EconRtsAction::Rts(RtsAction::RecallGroup8),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit9),
            EconRtsAction::Rts(RtsAction::RecallGroup9),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::Digit1),
            EconRtsAction::Rts(RtsAction::AssignGroup1),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::Digit2),
            EconRtsAction::Rts(RtsAction::AssignGroup2),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::Digit3),
            EconRtsAction::Rts(RtsAction::AssignGroup3),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::Digit4),
            EconRtsAction::Rts(RtsAction::AssignGroup4),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::Digit5),
            EconRtsAction::Rts(RtsAction::AssignGroup5),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::Digit6),
            EconRtsAction::Rts(RtsAction::AssignGroup6),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::Digit7),
            EconRtsAction::Rts(RtsAction::AssignGroup7),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::Digit8),
            EconRtsAction::Rts(RtsAction::AssignGroup8),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::Digit9),
            EconRtsAction::Rts(RtsAction::AssignGroup9),
        ),
    ],
};

pub const PROFILE_POSSESSED: KeymapProfile<EconRtsAction> = KeymapProfile {
    id: "econ_rts_possessed",
    layers: &[&LAYER_RTS_GLOBAL, &LAYER_POSSESSED],
};

pub const PROFILE_STRATEGIC_RTS: KeymapProfile<EconRtsAction> = KeymapProfile {
    id: "econ_rts_strategic",
    layers: &[&LAYER_RTS_GLOBAL, &LAYER_STRATEGIC_RTS],
};

pub const PROFILE_RTS_MODAL: KeymapProfile<EconRtsAction> = KeymapProfile {
    id: "econ_rts_modal",
    layers: &[&LAYER_RTS_GLOBAL],
};

const _: () = {
    PROFILE_POSSESSED.validate();
    PROFILE_STRATEGIC_RTS.validate();
    PROFILE_RTS_MODAL.validate();
};

/// Build [`PaletteAction`] entries dynamically from the active [`KeymapProfile`].
pub fn palette_actions(profile: &KeymapProfile<EconRtsAction>) -> Vec<PaletteAction> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for layer in profile.layers.iter().rev() {
        for binding in layer.bindings {
            if matches!(
                binding.action,
                EconRtsAction::Global(
                    GlobalAction::OpenCommandPalette
                        | GlobalAction::CloseModal
                        | GlobalAction::ConfirmModal
                ) | EconRtsAction::Rts(RtsAction::ShiftHold)
                    | EconRtsAction::Camera(
                        CameraAction::MoveForward
                            | CameraAction::MoveBackward
                            | CameraAction::MoveLeft
                            | CameraAction::MoveRight
                            | CameraAction::LookHold
                            | CameraAction::OrbitHold
                            | CameraAction::ZoomIn
                            | CameraAction::ZoomOut
                    )
            ) {
                continue;
            }
            if let EconRtsAction::Rts(rts) = binding.action {
                if rts.recall_group_index().is_some() || rts.assign_group_index().is_some() {
                    continue;
                }
            }
            let meta = binding.action.meta();
            if !seen.insert(meta.id) {
                continue;
            }
            let category = match binding.action {
                EconRtsAction::Global(_) => "Global",
                EconRtsAction::Camera(_) => "Camera",
                EconRtsAction::Rts(_) => "RTS",
            };
            out.push(PaletteAction {
                id: meta.id.to_string(),
                label: meta.label.to_string(),
                description: Some(meta.description.to_string()),
                category: category.to_string(),
                shortcut: profile.shortcut_label(binding.action),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel_input::{
        InputCode,
        ResolvedProfile,
    };

    #[test]
    fn profiles_validate_and_resolve_mode_specific_actions() {
        PROFILE_POSSESSED.validate();
        PROFILE_STRATEGIC_RTS.validate();
        PROFILE_RTS_MODAL.validate();

        assert_eq!(
            PROFILE_POSSESSED.shortcut_label(EconRtsAction::Rts(RtsAction::ToggleFirstPerson)),
            Some("V".to_string())
        );
        assert_eq!(
            PROFILE_STRATEGIC_RTS
                .shortcut_label(EconRtsAction::Rts(RtsAction::ToggleFirstPerson)),
            None
        );
        assert_eq!(
            PROFILE_STRATEGIC_RTS.shortcut_label(EconRtsAction::Rts(RtsAction::SelectAllUnits)),
            Some("Ctrl+A".to_string())
        );
        assert_eq!(
            PROFILE_STRATEGIC_RTS
                .shortcut_label(EconRtsAction::Rts(RtsAction::ReleaseToAutonomous)),
            Some("U".to_string())
        );
        assert_eq!(
            PROFILE_POSSESSED.shortcut_label(EconRtsAction::Camera(CameraAction::LookHold)),
            Some("MMB".to_string())
        );
        assert_eq!(
            PROFILE_STRATEGIC_RTS.shortcut_label(EconRtsAction::Camera(CameraAction::OrbitHold)),
            Some("MMB".to_string())
        );
    }

    #[test]
    fn digit_keys_1_to_9_bind_to_control_groups_without_build_collisions() {
        let resolved = ResolvedProfile::from_static(&PROFILE_STRATEGIC_RTS);
        let digits = [
            Key::Digit1,
            Key::Digit2,
            Key::Digit3,
            Key::Digit4,
            Key::Digit5,
            Key::Digit6,
            Key::Digit7,
            Key::Digit8,
            Key::Digit9,
        ];
        for (idx, digit) in digits.into_iter().enumerate() {
            let recall_matches: Vec<_> = resolved
                .bindings
                .iter()
                .filter(|b| {
                    b.chord.input.const_eq(InputCode::Key(digit))
                        && b.chord.mods == kernel_input::Modifiers::NONE
                })
                .collect();
            assert_eq!(recall_matches.len(), 1, "Digit {digit:?} must have 1 recall binding");
            assert_eq!(
                recall_matches[0].action,
                EconRtsAction::Rts(match idx {
                    0 => RtsAction::RecallGroup1,
                    1 => RtsAction::RecallGroup2,
                    2 => RtsAction::RecallGroup3,
                    3 => RtsAction::RecallGroup4,
                    4 => RtsAction::RecallGroup5,
                    5 => RtsAction::RecallGroup6,
                    6 => RtsAction::RecallGroup7,
                    7 => RtsAction::RecallGroup8,
                    _ => RtsAction::RecallGroup9,
                })
            );

            let assign_matches: Vec<_> = resolved
                .bindings
                .iter()
                .filter(|b| {
                    b.chord.input.const_eq(InputCode::Key(digit))
                        && b.chord.mods == kernel_input::Modifiers::CTRL
                })
                .collect();
            assert_eq!(assign_matches.len(), 1, "Ctrl+{digit:?} must have 1 assign binding");
            assert_eq!(
                assign_matches[0].action,
                EconRtsAction::Rts(match idx {
                    0 => RtsAction::AssignGroup1,
                    1 => RtsAction::AssignGroup2,
                    2 => RtsAction::AssignGroup3,
                    3 => RtsAction::AssignGroup4,
                    4 => RtsAction::AssignGroup5,
                    5 => RtsAction::AssignGroup6,
                    6 => RtsAction::AssignGroup7,
                    7 => RtsAction::AssignGroup8,
                    _ => RtsAction::AssignGroup9,
                })
            );
        }
    }

    #[test]
    fn palette_actions_reflect_active_profile() {
        let possessed_ids: Vec<String> = palette_actions(&PROFILE_POSSESSED)
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert!(possessed_ids.contains(&"rts.toggle_first_person".to_string()));
        assert!(!possessed_ids.contains(&"rts.select_all_units".to_string()));

        let strategic_ids: Vec<String> = palette_actions(&PROFILE_STRATEGIC_RTS)
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert!(strategic_ids.contains(&"rts.select_all_units".to_string()));
        assert!(strategic_ids.contains(&"rts.release_to_autonomous".to_string()));
        assert!(!strategic_ids.contains(&"rts.toggle_first_person".to_string()));
    }
}
