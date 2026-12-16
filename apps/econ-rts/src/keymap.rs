//! Compile-time validated keymap profile for `apps/econ-rts` (R0).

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
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RtsAction {
    TogglePause,
    ToggleGridSnap,
    PlaceStockpile,
    PlaceHouse,
    CancelPlacement,
    SelectAllUnits,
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
            Self::Global(_) => ActionMeta {
                id: "global.action",
                label: "Global Action",
                description: "Global action",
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
            Self::Rts(RtsAction::ToggleGridSnap) => ActionMeta {
                id: "rts.toggle_grid_snap",
                label: "Toggle Grid Snap",
                description: "Toggle structure placement between free and 1m grid-snapped",
            },
            Self::Rts(RtsAction::PlaceStockpile) => ActionMeta {
                id: "rts.place_stockpile",
                label: "Place Stockpile",
                description: "Enter blueprint placement mode for a Stockpile structure",
            },
            Self::Rts(RtsAction::PlaceHouse) => ActionMeta {
                id: "rts.place_house",
                label: "Place House",
                description: "Enter blueprint placement mode for a Residential House",
            },
            Self::Rts(RtsAction::CancelPlacement) => ActionMeta {
                id: "rts.cancel_placement",
                label: "Cancel Placement",
                description: "Exit structure placement mode",
            },
            Self::Rts(RtsAction::SelectAllUnits) => ActionMeta {
                id: "rts.select_all_units",
                label: "Select All Units",
                description: "Select all player mobile units",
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

pub const ECON_RTS_PROFILE: KeymapProfile<EconRtsAction> = KeymapProfile {
    id: "econ_rts_default",
    layers: &[&KeymapLayer {
        id: "rts",
        bindings: &[
            KeyBinding::press(
                KeyChord::ctrl(Key::KeyK),
                EconRtsAction::Global(GlobalAction::OpenCommandPalette),
            ),
            KeyBinding::press(
                KeyChord::key(Key::Space),
                EconRtsAction::Rts(RtsAction::TogglePause),
            ),
            KeyBinding::press(
                KeyChord::key(Key::KeyG),
                EconRtsAction::Rts(RtsAction::ToggleGridSnap),
            ),
            KeyBinding::press(
                KeyChord::key(Key::Digit1),
                EconRtsAction::Rts(RtsAction::PlaceStockpile),
            ),
            KeyBinding::press(
                KeyChord::key(Key::Digit2),
                EconRtsAction::Rts(RtsAction::PlaceHouse),
            ),
            KeyBinding::press(
                KeyChord::key(Key::Escape),
                EconRtsAction::Rts(RtsAction::CancelPlacement),
            ),
            KeyBinding::press(
                KeyChord::key(Key::KeyA),
                EconRtsAction::Rts(RtsAction::SelectAllUnits),
            ),
            KeyBinding::hold(
                KeyChord::key(Key::KeyW),
                EconRtsAction::Camera(CameraAction::MoveForward),
            ),
            KeyBinding::hold(
                KeyChord::key(Key::KeyS),
                EconRtsAction::Camera(CameraAction::MoveBackward),
            ),
            KeyBinding::hold(
                KeyChord::key(Key::KeyQ),
                EconRtsAction::Camera(CameraAction::MoveLeft),
            ),
            KeyBinding::hold(
                KeyChord::key(Key::KeyE),
                EconRtsAction::Camera(CameraAction::MoveRight),
            ),
        ],
    }],
};

const _: () = {
    ECON_RTS_PROFILE.validate();
};
