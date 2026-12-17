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
    RotateBlueprint,
    ToggleGridSnap,
    PossessProtagonist,
    ToggleFirstPerson,
    ReleaseToAutonomous,
    SelectAllUnits,
    ShiftHold,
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
            Self::Rts(RtsAction::ShiftHold) => ActionMeta {
                id: "rts.shift_hold",
                label: "Shift Modifier",
                description: "Multi-select / continuous placement / fine rotation modifier",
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
    fn digit_keys_1_to_9_are_free_of_structure_build_collisions() {
        let resolved = ResolvedProfile::from_static(&PROFILE_STRATEGIC_RTS);
        for digit in [
            Key::Digit1,
            Key::Digit2,
            Key::Digit3,
            Key::Digit4,
            Key::Digit5,
            Key::Digit6,
            Key::Digit7,
            Key::Digit8,
            Key::Digit9,
        ] {
            assert!(
                resolved
                    .bindings
                    .iter()
                    .all(|b| !b.chord.input.const_eq(InputCode::Key(digit))),
                "Digit key {digit:?} should remain free of structure-build collisions"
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
