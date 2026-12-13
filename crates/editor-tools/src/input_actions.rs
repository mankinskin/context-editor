//! Compile-time-verified layered keymap profiles and pointer-capture priority
//! chain for the Level Editor & Voxel Authoring tools.

use kernel_input::{
    ActionMeta,
    AppAction,
    CameraAction,
    CaptureChain,
    CaptureTargetId,
    GlobalAction,
    Key,
    KeyBinding,
    KeyChord,
    KeymapLayer,
    KeymapProfile,
    MouseBtn,
};

/// Pointer capture target for interactive 3D transform gizmo handles.
pub const CAPTURE_GIZMO_HANDLE: CaptureTargetId =
    CaptureTargetId("editor.gizmo_handle");

/// Pointer capture target for active voxel paint/carve tool drags.
pub const CAPTURE_VOXEL_TOOL: CaptureTargetId =
    CaptureTargetId("editor.voxel_tool");

/// Ordered pointer-capture priority chain for the Level Editor
/// (`UI_WIDGET > GIZMO_HANDLE > VOXEL_TOOL > CAMERA_RIG`).
pub const LEVEL_EDITOR_CAPTURE_CHAIN: CaptureChain = CaptureChain(&[
    CaptureTargetId::UI_WIDGET,
    CAPTURE_GIZMO_HANDLE,
    CAPTURE_VOXEL_TOOL,
    CaptureTargetId::CAMERA_RIG,
]);

const _: () = LEVEL_EDITOR_CAPTURE_CHAIN.validate();

/// Editor-specific authoring actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditorToolAction {
    PrimaryToolOrGizmo,
    ToolSelect,
    ToolBoxSelect,
    ToolPaint,
    ToolCarve,
    BrushSmaller,
    BrushLarger,
    SelectionCopy,
    SelectionCut,
    SelectionPaste,
    SelectionFill,
    SelectionRotateY,
    SelectionMirrorX,
    SelectionClear,
    GizmoTranslate,
    GizmoRotate,
    GizmoScale,
    ReleasePointerLock,
}

/// Unified action enum for `apps/level-editor` (and `editor-tools` authoring).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LevelEditorAction {
    Global(GlobalAction),
    Camera(CameraAction),
    Editor(EditorToolAction),
}

impl AppAction for LevelEditorAction {
    fn meta(self) -> ActionMeta {
        match self {
            Self::Global(GlobalAction::OpenCommandPalette) => ActionMeta {
                id: "global.command_palette",
                label: "Command Palette",
                description: "Open fuzzy command palette to run any editor action",
            },
            Self::Global(GlobalAction::Undo) => ActionMeta {
                id: "global.undo",
                label: "Undo",
                description: "Undo the last voxel authoring stroke",
            },
            Self::Global(GlobalAction::Redo) => ActionMeta {
                id: "global.redo",
                label: "Redo",
                description: "Redo the previously undone voxel stroke",
            },
            Self::Global(GlobalAction::ToggleMode) => ActionMeta {
                id: "global.toggle_mode",
                label: "Toggle Edit / Play",
                description: "Switch between EDIT workbench and PLAY in-game HUD",
            },
            Self::Global(GlobalAction::CloseModal) => ActionMeta {
                id: "global.close_modal",
                label: "Close Modal",
                description: "Dismiss the active modal dialog or palette",
            },
            Self::Global(GlobalAction::ConfirmModal) => ActionMeta {
                id: "global.confirm_modal",
                label: "Confirm Modal",
                description: "Execute the highlighted modal command",
            },
            Self::Camera(CameraAction::MoveForward) => ActionMeta {
                id: "camera.move_forward",
                label: "Move Forward",
                description: "Move camera or character forward",
            },
            Self::Camera(CameraAction::MoveBackward) => ActionMeta {
                id: "camera.move_backward",
                label: "Move Backward",
                description: "Move camera or character backward",
            },
            Self::Camera(CameraAction::MoveLeft) => ActionMeta {
                id: "camera.move_left",
                label: "Move Left",
                description: "Strafe camera or character left",
            },
            Self::Camera(CameraAction::MoveRight) => ActionMeta {
                id: "camera.move_right",
                label: "Move Right",
                description: "Strafe camera or character right",
            },
            Self::Camera(CameraAction::FlyUp) => ActionMeta {
                id: "camera.fly_up",
                label: "Fly Up",
                description: "Ascend vertically in Free-Fly camera mode",
            },
            Self::Camera(CameraAction::FlyDown) => ActionMeta {
                id: "camera.fly_down",
                label: "Fly Down",
                description: "Descend vertically in Free-Fly camera mode",
            },
            Self::Camera(CameraAction::Sprint) => ActionMeta {
                id: "camera.sprint",
                label: "Sprint",
                description: "Hold to double camera or character movement speed",
            },
            Self::Camera(CameraAction::Jump) => ActionMeta {
                id: "camera.jump",
                label: "Jump / Jet",
                description: "Apply upward thrust in FPS Character mode",
            },
            Self::Camera(CameraAction::LookHold) => ActionMeta {
                id: "camera.look_hold",
                label: "Camera Look",
                description: "Hold to rotate camera without locking pointer",
            },
            Self::Camera(CameraAction::LookLock) => ActionMeta {
                id: "camera.look_lock",
                label: "Lock Mouse Look",
                description: "Click viewport in PLAY mode to capture pointer look",
            },
            Self::Camera(CameraAction::OrbitHold) => ActionMeta {
                id: "camera.orbit_hold",
                label: "Orbit Camera",
                description: "Hold and drag to orbit around the focus target",
            },
            Self::Camera(CameraAction::PanHold) => ActionMeta {
                id: "camera.pan_hold",
                label: "Pan Camera",
                description: "Hold and drag to pan the camera plane",
            },
            Self::Camera(CameraAction::ZoomIn) => ActionMeta {
                id: "camera.zoom_in",
                label: "Zoom In",
                description: "Zoom orbit distance or orthographic scale inward",
            },
            Self::Camera(CameraAction::ZoomOut) => ActionMeta {
                id: "camera.zoom_out",
                label: "Zoom Out",
                description: "Zoom orbit distance or orthographic scale outward",
            },
            Self::Camera(CameraAction::FocusSelection) => ActionMeta {
                id: "camera.focus_selection",
                label: "Focus Selection",
                description: "Center orbit camera on the active selection",
            },
            Self::Editor(EditorToolAction::PrimaryToolOrGizmo) => ActionMeta {
                id: "editor.primary_tool",
                label: "Apply Tool / Select",
                description: "Apply active select, box-select, paint/carve brush, or gizmo",
            },
            Self::Editor(EditorToolAction::ToolSelect) => ActionMeta {
                id: "editor.tool_select",
                label: "Select Tool",
                description: "Click to select 3D entities or voxels (Shift+Click to multi-select)",
            },
            Self::Editor(EditorToolAction::ToolBoxSelect) => ActionMeta {
                id: "editor.tool_box_select",
                label: "Box Select Tool",
                description: "Click and drag across voxels to define a 3D selection region",
            },
            Self::Editor(EditorToolAction::ToolPaint) => ActionMeta {
                id: "editor.tool_paint",
                label: "Paint Tool",
                description: "Switch voxel brush to additive Paint mode",
            },
            Self::Editor(EditorToolAction::ToolCarve) => ActionMeta {
                id: "editor.tool_carve",
                label: "Carve Tool",
                description: "Switch voxel brush to subtractive Carve mode",
            },
            Self::Editor(EditorToolAction::BrushSmaller) => ActionMeta {
                id: "editor.brush_smaller",
                label: "Brush -",
                description: "Decrease voxel brush radius by 1 cell",
            },
            Self::Editor(EditorToolAction::BrushLarger) => ActionMeta {
                id: "editor.brush_larger",
                label: "Brush +",
                description: "Increase voxel brush radius by 1 cell",
            },
            Self::Editor(EditorToolAction::SelectionCopy) => ActionMeta {
                id: "editor.selection_copy",
                label: "Copy Voxel Region",
                description: "Copy voxels in the active selection region to the clipboard",
            },
            Self::Editor(EditorToolAction::SelectionCut) => ActionMeta {
                id: "editor.selection_cut",
                label: "Cut Voxel Region",
                description: "Copy voxels in the active selection region and clear them (undoable)",
            },
            Self::Editor(EditorToolAction::SelectionPaste) => ActionMeta {
                id: "editor.selection_paste",
                label: "Paste Voxel Clipboard",
                description: "Paste copied voxels at the hovered voxel or selection origin (undoable)",
            },
            Self::Editor(EditorToolAction::SelectionFill) => ActionMeta {
                id: "editor.selection_fill",
                label: "Fill Voxel Region",
                description: "Fill the active voxel selection region with the current material (undoable)",
            },
            Self::Editor(EditorToolAction::SelectionRotateY) => ActionMeta {
                id: "editor.selection_rotate_y",
                label: "Rotate Region 90° Y",
                description: "Rotate the active voxel selection region 90° clockwise around Y (undoable)",
            },
            Self::Editor(EditorToolAction::SelectionMirrorX) => ActionMeta {
                id: "editor.selection_mirror_x",
                label: "Mirror Region X",
                description: "Mirror the active voxel selection region along the X axis (undoable)",
            },
            Self::Editor(EditorToolAction::SelectionClear) => ActionMeta {
                id: "editor.selection_clear",
                label: "Clear Selection",
                description: "Clear all selected entities and the active voxel region",
            },
            Self::Editor(EditorToolAction::GizmoTranslate) => ActionMeta {
                id: "editor.gizmo_translate",
                label: "Translate Gizmo",
                description: "Switch entity transform gizmo to Translate mode",
            },
            Self::Editor(EditorToolAction::GizmoRotate) => ActionMeta {
                id: "editor.gizmo_rotate",
                label: "Rotate Gizmo",
                description: "Switch entity transform gizmo to Rotate mode",
            },
            Self::Editor(EditorToolAction::GizmoScale) => ActionMeta {
                id: "editor.gizmo_scale",
                label: "Scale Gizmo",
                description: "Switch entity transform gizmo to Scale mode",
            },
            Self::Editor(EditorToolAction::ReleasePointerLock) => ActionMeta {
                id: "editor.release_pointer_lock",
                label: "Release Cursor",
                description: "Release pointer lock and restore OS cursor",
            },
        }
    }

    fn as_global(self) -> Option<GlobalAction> {
        match self {
            Self::Global(g) => Some(g),
            _ => None,
        }
    }

    fn as_camera(self) -> Option<CameraAction> {
        match self {
            Self::Camera(c) => Some(c),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Layered const Keymap Definitions
// ---------------------------------------------------------------------------

pub const LAYER_GLOBAL: KeymapLayer<LevelEditorAction> = KeymapLayer {
    id: "global",
    bindings: &[
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyK),
            LevelEditorAction::Global(GlobalAction::OpenCommandPalette),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyZ),
            LevelEditorAction::Global(GlobalAction::Undo),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyY),
            LevelEditorAction::Global(GlobalAction::Redo),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Tab),
            LevelEditorAction::Global(GlobalAction::ToggleMode),
        ),
    ],
};

pub const LAYER_PLAY_FPS: KeymapLayer<LevelEditorAction> = KeymapLayer {
    id: "play_fps",
    bindings: &[
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyW),
            LevelEditorAction::Camera(CameraAction::MoveForward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyS),
            LevelEditorAction::Camera(CameraAction::MoveBackward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyA),
            LevelEditorAction::Camera(CameraAction::MoveLeft),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyD),
            LevelEditorAction::Camera(CameraAction::MoveRight),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::ShiftLeft),
            LevelEditorAction::Camera(CameraAction::Sprint),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::Space),
            LevelEditorAction::Camera(CameraAction::Jump),
        ),
        KeyBinding::press(
            KeyChord::mouse(MouseBtn::Left),
            LevelEditorAction::Camera(CameraAction::LookLock),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Escape),
            LevelEditorAction::Editor(EditorToolAction::ReleasePointerLock),
        ),
    ],
};

pub const LAYER_EDIT_FREEFLY: KeymapLayer<LevelEditorAction> = KeymapLayer {
    id: "edit_freefly",
    bindings: &[
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyW),
            LevelEditorAction::Camera(CameraAction::MoveForward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyS),
            LevelEditorAction::Camera(CameraAction::MoveBackward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyA),
            LevelEditorAction::Camera(CameraAction::MoveLeft),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyD),
            LevelEditorAction::Camera(CameraAction::MoveRight),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyQ),
            LevelEditorAction::Camera(CameraAction::FlyDown),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyE),
            LevelEditorAction::Camera(CameraAction::FlyUp),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::ShiftLeft),
            LevelEditorAction::Camera(CameraAction::Sprint),
        ),
        KeyBinding::hold(
            KeyChord::mouse_allow_shift(MouseBtn::Right),
            LevelEditorAction::Camera(CameraAction::LookHold),
        ),
        KeyBinding::hold(
            KeyChord::mouse_allow_shift(MouseBtn::Left),
            LevelEditorAction::Editor(EditorToolAction::PrimaryToolOrGizmo),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyV),
            LevelEditorAction::Editor(EditorToolAction::ToolSelect),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyB),
            LevelEditorAction::Editor(EditorToolAction::ToolBoxSelect),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit1),
            LevelEditorAction::Editor(EditorToolAction::ToolPaint),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit2),
            LevelEditorAction::Editor(EditorToolAction::ToolCarve),
        ),
        KeyBinding::press(
            KeyChord::key(Key::BracketLeft),
            LevelEditorAction::Editor(EditorToolAction::BrushSmaller),
        ),
        KeyBinding::press(
            KeyChord::key(Key::BracketRight),
            LevelEditorAction::Editor(EditorToolAction::BrushLarger),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyC),
            LevelEditorAction::Editor(EditorToolAction::SelectionCopy),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyX),
            LevelEditorAction::Editor(EditorToolAction::SelectionCut),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyV),
            LevelEditorAction::Editor(EditorToolAction::SelectionPaste),
        ),
        KeyBinding::press(
            KeyChord::shift(Key::KeyF),
            LevelEditorAction::Editor(EditorToolAction::SelectionFill),
        ),
        KeyBinding::press(
            KeyChord::shift(Key::KeyR),
            LevelEditorAction::Editor(EditorToolAction::SelectionRotateY),
        ),
        KeyBinding::press(
            KeyChord::shift(Key::KeyM),
            LevelEditorAction::Editor(EditorToolAction::SelectionMirrorX),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Escape),
            LevelEditorAction::Editor(EditorToolAction::SelectionClear),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyG),
            LevelEditorAction::Editor(EditorToolAction::GizmoTranslate),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyR),
            LevelEditorAction::Editor(EditorToolAction::GizmoRotate),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyT),
            LevelEditorAction::Editor(EditorToolAction::GizmoScale),
        ),
    ],
};

pub const LAYER_EDIT_ORBIT: KeymapLayer<LevelEditorAction> = KeymapLayer {
    id: "edit_orbit",
    bindings: &[
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyW),
            LevelEditorAction::Camera(CameraAction::MoveForward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyS),
            LevelEditorAction::Camera(CameraAction::MoveBackward),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyA),
            LevelEditorAction::Camera(CameraAction::MoveLeft),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyD),
            LevelEditorAction::Camera(CameraAction::MoveRight),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyQ),
            LevelEditorAction::Camera(CameraAction::FlyDown),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::KeyE),
            LevelEditorAction::Camera(CameraAction::FlyUp),
        ),
        KeyBinding::hold(
            KeyChord::key_allow_shift(Key::ShiftLeft),
            LevelEditorAction::Camera(CameraAction::Sprint),
        ),
        KeyBinding::hold(
            KeyChord::mouse_allow_shift(MouseBtn::Right),
            LevelEditorAction::Camera(CameraAction::OrbitHold),
        ),
        KeyBinding::hold(
            KeyChord::mouse_allow_shift(MouseBtn::Middle),
            LevelEditorAction::Camera(CameraAction::PanHold),
        ),
        KeyBinding::press(
            KeyChord::scroll_up(),
            LevelEditorAction::Camera(CameraAction::ZoomIn),
        ),
        KeyBinding::press(
            KeyChord::scroll_down(),
            LevelEditorAction::Camera(CameraAction::ZoomOut),
        ),
        KeyBinding::hold(
            KeyChord::mouse_allow_shift(MouseBtn::Left),
            LevelEditorAction::Editor(EditorToolAction::PrimaryToolOrGizmo),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyF),
            LevelEditorAction::Camera(CameraAction::FocusSelection),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyV),
            LevelEditorAction::Editor(EditorToolAction::ToolSelect),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyB),
            LevelEditorAction::Editor(EditorToolAction::ToolBoxSelect),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit1),
            LevelEditorAction::Editor(EditorToolAction::ToolPaint),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Digit2),
            LevelEditorAction::Editor(EditorToolAction::ToolCarve),
        ),
        KeyBinding::press(
            KeyChord::key(Key::BracketLeft),
            LevelEditorAction::Editor(EditorToolAction::BrushSmaller),
        ),
        KeyBinding::press(
            KeyChord::key(Key::BracketRight),
            LevelEditorAction::Editor(EditorToolAction::BrushLarger),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyC),
            LevelEditorAction::Editor(EditorToolAction::SelectionCopy),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyX),
            LevelEditorAction::Editor(EditorToolAction::SelectionCut),
        ),
        KeyBinding::press(
            KeyChord::ctrl(Key::KeyV),
            LevelEditorAction::Editor(EditorToolAction::SelectionPaste),
        ),
        KeyBinding::press(
            KeyChord::shift(Key::KeyF),
            LevelEditorAction::Editor(EditorToolAction::SelectionFill),
        ),
        KeyBinding::press(
            KeyChord::shift(Key::KeyR),
            LevelEditorAction::Editor(EditorToolAction::SelectionRotateY),
        ),
        KeyBinding::press(
            KeyChord::shift(Key::KeyM),
            LevelEditorAction::Editor(EditorToolAction::SelectionMirrorX),
        ),
        KeyBinding::press(
            KeyChord::key(Key::Escape),
            LevelEditorAction::Editor(EditorToolAction::SelectionClear),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyG),
            LevelEditorAction::Editor(EditorToolAction::GizmoTranslate),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyR),
            LevelEditorAction::Editor(EditorToolAction::GizmoRotate),
        ),
        KeyBinding::press(
            KeyChord::key(Key::KeyT),
            LevelEditorAction::Editor(EditorToolAction::GizmoScale),
        ),
    ],
};

pub const LAYER_MODAL_UI: KeymapLayer<LevelEditorAction> = KeymapLayer {
    id: "modal_ui",
    bindings: &[
        KeyBinding::press(
            KeyChord::key(Key::Escape),
            LevelEditorAction::Global(GlobalAction::CloseModal),
        )
        .with_override(),
        KeyBinding::press(
            KeyChord::key(Key::Enter),
            LevelEditorAction::Global(GlobalAction::ConfirmModal),
        ),
    ],
};

pub const PROFILE_PLAY_FPS: KeymapProfile<LevelEditorAction> = KeymapProfile {
    id: "play_fps",
    layers: &[&LAYER_GLOBAL, &LAYER_PLAY_FPS],
};

pub const PROFILE_EDIT_FREEFLY: KeymapProfile<LevelEditorAction> =
    KeymapProfile {
        id: "edit_freefly",
        layers: &[&LAYER_GLOBAL, &LAYER_EDIT_FREEFLY],
    };

pub const PROFILE_EDIT_ORBIT: KeymapProfile<LevelEditorAction> =
    KeymapProfile {
        id: "edit_orbit",
        layers: &[&LAYER_GLOBAL, &LAYER_EDIT_ORBIT],
    };

pub const PROFILE_EDIT_ORTHO: KeymapProfile<LevelEditorAction> =
    KeymapProfile {
        id: "edit_ortho",
        layers: &[&LAYER_GLOBAL, &LAYER_EDIT_ORBIT],
    };

pub const PROFILE_MODAL_UI: KeymapProfile<LevelEditorAction> = KeymapProfile {
    id: "modal_ui",
    layers: &[&LAYER_GLOBAL, &LAYER_MODAL_UI],
};

const _: () = {
    PROFILE_PLAY_FPS.validate();
    PROFILE_EDIT_FREEFLY.validate();
    PROFILE_EDIT_ORBIT.validate();
    PROFILE_EDIT_ORTHO.validate();
    PROFILE_MODAL_UI.validate();
};
