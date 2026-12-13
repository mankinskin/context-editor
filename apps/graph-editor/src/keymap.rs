//! Compile-time validated keymap profile and Command Palette descriptors for
//! `apps/graph-editor`.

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

/// App-specific actions for `apps/graph-editor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GraphToolAction {
    ToggleSim,
    ToggleLabels,
    AddNode,
    AddEdge,
    DeleteSelected,
    ToggleOrtho,
    PresetClusters,
    PresetRing,
    PresetTree,
}

/// Top-level action enum combining global, camera, and graph-tool actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GraphEditorAction {
    Global(GlobalAction),
    Camera(CameraAction),
    Tool(GraphToolAction),
}

impl AppAction for GraphEditorAction {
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
                description: "Global workbench action",
            },
            Self::Camera(CameraAction::FocusSelection) => ActionMeta {
                id: "camera.focus_selection",
                label: "Focus Selected Node",
                description: "Center the camera orbit target on the selected node",
            },
            Self::Camera(_) => ActionMeta {
                id: "camera.action",
                label: "Camera",
                description: "Camera navigation action",
            },
            Self::Tool(GraphToolAction::ToggleSim) => ActionMeta {
                id: "graph.toggle_sim",
                label: "Toggle Layout Sim",
                description: "Pause or resume the 3D force-directed layout simulation",
            },
            Self::Tool(GraphToolAction::ToggleLabels) => ActionMeta {
                id: "graph.toggle_labels",
                label: "Toggle Node Labels",
                description: "Show or hide projected 2D node label badges",
            },
            Self::Tool(GraphToolAction::AddNode) => ActionMeta {
                id: "graph.add_node",
                label: "Add Node",
                description: "Spawn a new graph node connected to the selected node",
            },
            Self::Tool(GraphToolAction::AddEdge) => ActionMeta {
                id: "graph.add_edge",
                label: "Add Edge",
                description: "Connect the selected node to another node",
            },
            Self::Tool(GraphToolAction::DeleteSelected) => ActionMeta {
                id: "graph.delete_selected",
                label: "Delete Node",
                description: "Remove the currently selected node and its incident edges",
            },
            Self::Tool(GraphToolAction::ToggleOrtho) => ActionMeta {
                id: "graph.toggle_ortho",
                label: "Toggle Ortho / Orbit",
                description: "Switch between OrbitFocus and Orthographic camera modes",
            },
            Self::Tool(GraphToolAction::PresetClusters) => ActionMeta {
                id: "graph.preset_clusters",
                label: "Preset: Dual Clusters",
                description: "Load the dual-cluster bridge graph topology",
            },
            Self::Tool(GraphToolAction::PresetRing) => ActionMeta {
                id: "graph.preset_ring",
                label: "Preset: Ring + Chords",
                description: "Load the 12-node ring with cross-chords topology",
            },
            Self::Tool(GraphToolAction::PresetTree) => ActionMeta {
                id: "graph.preset_tree",
                label: "Preset: Binary Tree",
                description: "Load the 15-node binary hierarchy tree topology",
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

const GLOBAL_LAYER: KeymapLayer<GraphEditorAction> = KeymapLayer {
    id: "global",
    bindings: &[
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyK),
            GraphEditorAction::Global(GlobalAction::OpenCommandPalette),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Escape),
            GraphEditorAction::Global(GlobalAction::CloseModal),
        ),
    ],
};

const CAMERA_LAYER: KeymapLayer<GraphEditorAction> = KeymapLayer {
    id: "camera",
    bindings: &[
        KeyBinding::hold(
            KeyChord::key(Key::KeyW),
            GraphEditorAction::Camera(CameraAction::MoveForward),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyS),
            GraphEditorAction::Camera(CameraAction::MoveBackward),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyA),
            GraphEditorAction::Camera(CameraAction::MoveLeft),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyD),
            GraphEditorAction::Camera(CameraAction::MoveRight),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyE),
            GraphEditorAction::Camera(CameraAction::FlyUp),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::KeyQ),
            GraphEditorAction::Camera(CameraAction::FlyDown),
        ),
        KeyBinding::hold(
            KeyChord::key(Key::ShiftLeft),
            GraphEditorAction::Camera(CameraAction::Sprint),
        ),
        KeyBinding::hold(
            KeyChord::mouse(MouseBtn::Right),
            GraphEditorAction::Camera(CameraAction::OrbitHold),
        ),
        KeyBinding::hold(
            KeyChord::mouse(MouseBtn::Middle),
            GraphEditorAction::Camera(CameraAction::PanHold),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyF),
            GraphEditorAction::Camera(CameraAction::FocusSelection),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyO),
            GraphEditorAction::Tool(GraphToolAction::ToggleOrtho),
        ),
    ],
};

const GRAPH_TOOL_LAYER: KeymapLayer<GraphEditorAction> = KeymapLayer {
    id: "graph_tools",
    bindings: &[
        KeyBinding::press(
            KeyChord::key(Key::Space),
            GraphEditorAction::Tool(GraphToolAction::ToggleSim),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyL),
            GraphEditorAction::Tool(GraphToolAction::ToggleLabels),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyN),
            GraphEditorAction::Tool(GraphToolAction::AddNode),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyG),
            GraphEditorAction::Tool(GraphToolAction::AddEdge),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Delete),
            GraphEditorAction::Tool(GraphToolAction::DeleteSelected),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit1),
            GraphEditorAction::Tool(GraphToolAction::PresetClusters),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit2),
            GraphEditorAction::Tool(GraphToolAction::PresetRing),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit3),
            GraphEditorAction::Tool(GraphToolAction::PresetTree),
        ),
    ],
};

/// Active keymap profile for `apps/graph-editor` (validated at compile time).
pub const GRAPH_EDITOR_PROFILE: KeymapProfile<GraphEditorAction> =
    KeymapProfile {
        id: "graph_editor",
        layers: &[&GLOBAL_LAYER, &CAMERA_LAYER, &GRAPH_TOOL_LAYER],
    };

const _: () = GRAPH_EDITOR_PROFILE.validate();

/// Build Command Palette actions from the compile-time keymap profile.
pub fn palette_actions() -> Vec<PaletteAction> {
    let actions = [
        (GraphEditorAction::Tool(GraphToolAction::AddNode), "Graph"),
        (GraphEditorAction::Tool(GraphToolAction::AddEdge), "Graph"),
        (GraphEditorAction::Tool(GraphToolAction::DeleteSelected), "Graph"),
        (GraphEditorAction::Tool(GraphToolAction::ToggleSim), "Graph"),
        (GraphEditorAction::Tool(GraphToolAction::ToggleLabels), "Graph"),
        (GraphEditorAction::Camera(CameraAction::FocusSelection), "Camera"),
        (GraphEditorAction::Tool(GraphToolAction::ToggleOrtho), "Camera"),
        (GraphEditorAction::Tool(GraphToolAction::PresetClusters), "Presets"),
        (GraphEditorAction::Tool(GraphToolAction::PresetRing), "Presets"),
        (GraphEditorAction::Tool(GraphToolAction::PresetTree), "Presets"),
    ];
    actions
        .iter()
        .map(|&(a, category)| {
            let meta = a.meta();
            PaletteAction {
                id: meta.id.to_string(),
                label: meta.label.to_string(),
                description: Some(meta.description.to_string()),
                category: category.to_string(),
                shortcut: GRAPH_EDITOR_PROFILE.shortcut_label(a),
            }
        })
        .collect()
}
