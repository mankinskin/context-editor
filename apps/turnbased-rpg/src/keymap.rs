//! Compile-time validated keymap profiles and Command Palette descriptors for
//! `apps/strategy-rpg` (Real-Time Strategy / Action-RPG).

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

/// Real-time gameplay & camera-preset actions for `apps/strategy-rpg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RpgAction {
    UnitForward,
    UnitBackward,
    UnitLeft,
    UnitRight,
    UnitSprint,
    CycleUnit,
    CursorNorth,
    CursorSouth,
    CursorWest,
    CursorEast,
    MoveUnit,
    CraterBlast,
    RaiseWall,
    CycleCameraMode,
    ResetBattle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrategyRpgAction {
    Global(GlobalAction),
    Camera(CameraAction),
    Rpg(RpgAction),
}

impl AppAction for StrategyRpgAction {
    fn meta(self) -> ActionMeta {
        match self {
            Self::Global(GlobalAction::OpenCommandPalette) => ActionMeta {
                id: "global.command_palette",
                label: "Command Palette",
                description: "Open fuzzy Command Palette",
            },
            Self::Global(GlobalAction::CloseModal) => ActionMeta {
                id: "global.close_modal",
                label: "Close Modal",
                description: "Close open overlay or modal",
            },
            Self::Global(_) => ActionMeta {
                id: "global.action",
                label: "Global Action",
                description: "Global action",
            },
            Self::Camera(CameraAction::FocusSelection) => ActionMeta {
                id: "camera.focus_selection",
                label: "Focus Active Unit",
                description: "Center the camera on the active squad unit",
            },
            Self::Camera(_) => ActionMeta {
                id: "camera.action",
                label: "Camera",
                description: "Camera navigation",
            },
            Self::Rpg(RpgAction::UnitForward) => ActionMeta {
                id: "rpg.unit_forward",
                label: "Move Unit Forward",
                description: "Steer the active unit forward in real time",
            },
            Self::Rpg(RpgAction::UnitBackward) => ActionMeta {
                id: "rpg.unit_backward",
                label: "Move Unit Backward",
                description: "Steer the active unit backward in real time",
            },
            Self::Rpg(RpgAction::UnitLeft) => ActionMeta {
                id: "rpg.unit_left",
                label: "Move Unit Left",
                description: "Steer the active unit left in real time",
            },
            Self::Rpg(RpgAction::UnitRight) => ActionMeta {
                id: "rpg.unit_right",
                label: "Move Unit Right",
                description: "Steer the active unit right in real time",
            },
            Self::Rpg(RpgAction::UnitSprint) => ActionMeta {
                id: "rpg.unit_sprint",
                label: "Unit Sprint",
                description: "Boost active unit movement speed while held",
            },
            Self::Rpg(RpgAction::CycleUnit) => ActionMeta {
                id: "rpg.cycle_unit",
                label: "Next Squad Unit",
                description: "Cycle control to the next player squad unit",
            },
            Self::Rpg(RpgAction::CursorNorth) => ActionMeta {
                id: "rpg.cursor_north",
                label: "Cursor North",
                description: "Move tactical tile cursor north (-Z)",
            },
            Self::Rpg(RpgAction::CursorSouth) => ActionMeta {
                id: "rpg.cursor_south",
                label: "Cursor South",
                description: "Move tactical tile cursor south (+Z)",
            },
            Self::Rpg(RpgAction::CursorWest) => ActionMeta {
                id: "rpg.cursor_west",
                label: "Cursor West",
                description: "Move tactical tile cursor west (-X)",
            },
            Self::Rpg(RpgAction::CursorEast) => ActionMeta {
                id: "rpg.cursor_east",
                label: "Cursor East",
                description: "Move tactical tile cursor east (+X)",
            },
            Self::Rpg(RpgAction::MoveUnit) => ActionMeta {
                id: "rpg.move_unit",
                label: "Move to Cursor (A*)",
                description: "Send active unit smoothly along A* path to cursor",
            },
            Self::Rpg(RpgAction::CraterBlast) => ActionMeta {
                id: "rpg.crater_blast",
                label: "Crater Blast",
                description: "Carve a real-time voxel crater in SVO terrain at cursor",
            },
            Self::Rpg(RpgAction::RaiseWall) => ActionMeta {
                id: "rpg.raise_wall",
                label: "Raise Stone Wall",
                description: "Raise a 2-voxel stone wall in SVO terrain at cursor",
            },
            Self::Rpg(RpgAction::CycleCameraMode) => ActionMeta {
                id: "rpg.cycle_camera",
                label: "Cycle Camera View",
                description: "Switch between RTS Orbit, Top-Down Ortho, Free-Cam, and Unit FPS",
            },
            Self::Rpg(RpgAction::ResetBattle) => ActionMeta {
                id: "rpg.reset_battle",
                label: "Reset Battlefield",
                description: "Regenerate the mutable voxel battlefield and squad positions",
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

const GLOBAL_LAYER: KeymapLayer<StrategyRpgAction> = KeymapLayer {
    id: "global",
    bindings: &[
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyK),
            StrategyRpgAction::Global(GlobalAction::OpenCommandPalette),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Escape),
            StrategyRpgAction::Global(GlobalAction::CloseModal),
        ),
    ],
};

/// Direct real-time unit steering + orbit/pan camera controls (active in RTS
/// Orbit, Top-Down Ortho, and Unit FPS modes).
const UNIT_CONTROL_LAYER: KeymapLayer<StrategyRpgAction> = KeymapLayer {
    id: "unit_control",
    bindings: &[
        KeyBinding::hold(
            KeyChord::key(Key::KeyW),
            StrategyRpgAction::Rpg(RpgAction::UnitForward),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyS),
            StrategyRpgAction::Rpg(RpgAction::UnitBackward),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyA),
            StrategyRpgAction::Rpg(RpgAction::UnitLeft),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyD),
            StrategyRpgAction::Rpg(RpgAction::UnitRight),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::ShiftLeft),
            StrategyRpgAction::Rpg(RpgAction::UnitSprint),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Tab),
            StrategyRpgAction::Rpg(RpgAction::CycleUnit),
        ),
        KeyBinding::hold(
            KeyChord::mouse(MouseBtn::Right),
            StrategyRpgAction::Camera(CameraAction::OrbitHold),
        ),
        KeyBinding::hold(
            KeyChord::mouse(MouseBtn::Middle),
            StrategyRpgAction::Camera(CameraAction::PanHold),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyF),
            StrategyRpgAction::Camera(CameraAction::FocusSelection),
        ),
    ],
};

/// Unconstrained 6-DoF Free-Cam navigation (active in RTS Free-Cam mode).
const FREE_CAM_LAYER: KeymapLayer<StrategyRpgAction> = KeymapLayer {
    id: "free_cam",
    bindings: &[
        KeyBinding::hold(
            KeyChord::key(Key::KeyW),
            StrategyRpgAction::Camera(CameraAction::MoveForward),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyS),
            StrategyRpgAction::Camera(CameraAction::MoveBackward),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyA),
            StrategyRpgAction::Camera(CameraAction::MoveLeft),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyD),
            StrategyRpgAction::Camera(CameraAction::MoveRight),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyE),
            StrategyRpgAction::Camera(CameraAction::FlyUp),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyQ),
            StrategyRpgAction::Camera(CameraAction::FlyDown),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::ShiftLeft),
            StrategyRpgAction::Camera(CameraAction::Sprint),
        ),
        KeyBinding::hold(
            KeyChord::mouse(MouseBtn::Right),
            StrategyRpgAction::Camera(CameraAction::OrbitHold),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Tab),
            StrategyRpgAction::Rpg(RpgAction::CycleUnit),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyF),
            StrategyRpgAction::Camera(CameraAction::FocusSelection),
        ),
    ],
};

const TACTICAL_LAYER: KeymapLayer<StrategyRpgAction> = KeymapLayer {
    id: "tactical",
    bindings: &[
        KeyBinding::press(
            KeyChord::key(Key::ArrowUp),
            StrategyRpgAction::Rpg(RpgAction::CursorNorth),
        ),
        KeyBinding::press(
            KeyChord::key(Key::ArrowDown),
            StrategyRpgAction::Rpg(RpgAction::CursorSouth),
        ),
        KeyBinding::press(
            KeyChord::key(Key::ArrowLeft),
            StrategyRpgAction::Rpg(RpgAction::CursorWest),
        ),
        KeyBinding::press(
            KeyChord::key(Key::ArrowRight),
            StrategyRpgAction::Rpg(RpgAction::CursorEast),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Enter),
            StrategyRpgAction::Rpg(RpgAction::MoveUnit),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit1),
            StrategyRpgAction::Rpg(RpgAction::CraterBlast),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit2),
            StrategyRpgAction::Rpg(RpgAction::RaiseWall),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyC),
            StrategyRpgAction::Rpg(RpgAction::CycleCameraMode),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyR),
            StrategyRpgAction::Rpg(RpgAction::ResetBattle),
        ),
    ],
};

/// Active keymap profile when directly steering units (`RTS Orbit`, `Top-Down
/// Ortho`, `Unit FPS`).
pub const STRATEGY_UNIT_CONTROL_PROFILE: KeymapProfile<StrategyRpgAction> =
    KeymapProfile {
        id: "strategy_rpg_unit",
        layers: &[&GLOBAL_LAYER, &UNIT_CONTROL_LAYER, &TACTICAL_LAYER],
    };

/// Active keymap profile when flying the camera freely (`RTS Free-Cam`).
pub const STRATEGY_FREE_CAM_PROFILE: KeymapProfile<StrategyRpgAction> =
    KeymapProfile {
        id: "strategy_rpg_freecam",
        layers: &[&GLOBAL_LAYER, &FREE_CAM_LAYER, &TACTICAL_LAYER],
    };

const _: () = {
    STRATEGY_UNIT_CONTROL_PROFILE.validate();
    STRATEGY_FREE_CAM_PROFILE.validate();
};

pub fn palette_actions() -> Vec<PaletteAction> {
    let items = [
        (StrategyRpgAction::Rpg(RpgAction::MoveUnit), "Orders"),
        (StrategyRpgAction::Rpg(RpgAction::CycleUnit), "Squad"),
        (StrategyRpgAction::Rpg(RpgAction::CraterBlast), "Abilities"),
        (StrategyRpgAction::Rpg(RpgAction::RaiseWall), "Abilities"),
        (StrategyRpgAction::Rpg(RpgAction::CycleCameraMode), "Camera"),
        (StrategyRpgAction::Camera(CameraAction::FocusSelection), "Camera"),
        (StrategyRpgAction::Rpg(RpgAction::ResetBattle), "Battlefield"),
    ];
    items
        .iter()
        .map(|&(a, category)| {
            let meta = a.meta();
            PaletteAction {
                id: meta.id.to_string(),
                label: meta.label.to_string(),
                description: Some(meta.description.to_string()),
                category: category.to_string(),
                shortcut: STRATEGY_UNIT_CONTROL_PROFILE.shortcut_label(a),
            }
        })
        .collect()
}
