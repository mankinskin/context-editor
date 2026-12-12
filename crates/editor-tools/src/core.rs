//! Core voxel editor — paint/carve tools driven by mouse input and SVO raycasting.
//!
//! ## Pipeline
//!
//! ```text
//! Mouse input → ray from camera → SVO raycast → paint/carve
//!   → dirty ranges → upload → splat regen → visual update
//! ```

use bevy::prelude::*;
use kernel_input::{
    ActionState,
    GlobalAction,
    InputSet,
    KernelInputCorePlugin,
    PointerCaptureState,
    UiInputGate,
};
use kernel_introspect::{
    InspectEnum,
    Inspectable,
};

use voxel_svo::svo::{
    VoxelMaterial,
    VoxelWorld,
};

use crate::{
    input_actions::{
        EditorToolAction,
        LevelEditorAction,
        CAPTURE_VOXEL_TOOL,
    },
    undo::VoxelUndoStack,
};

/// Introspection adapter for foreign [`VoxelMaterial`] (maps RGB to `[f32; 4]`
/// color swatch while preserving roughness/metallic/sdf_type).
pub mod voxel_material_adapter {
    use kernel_introspect::{
        FieldMeta,
        InspectorFieldKind,
        InspectorValue,
    };
    use voxel_svo::svo::VoxelMaterial;

    pub fn field_kind(_meta: &FieldMeta) -> InspectorFieldKind {
        InspectorFieldKind::ColorSwatch
    }

    pub fn to_inspector_value(mat: &VoxelMaterial) -> InspectorValue {
        InspectorValue::Color([
            f32::from(mat.r) / 255.0,
            f32::from(mat.g) / 255.0,
            f32::from(mat.b) / 255.0,
            1.0,
        ])
    }

    pub fn apply_inspector_value(
        mat: &mut VoxelMaterial,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Color([r, g, b, _]) = value {
            mat.r = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
            mat.g = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
            mat.b = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
            true
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------------

/// Which editing tool is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq, InspectEnum)]
pub enum EditorTool {
    /// Add voxels with the active brush material.
    Paint,
    /// Remove voxels inside the active brush radius.
    Carve,
}

/// Per-frame editor state.
#[derive(Resource, Inspectable)]
#[inspect(id = "editor_state", title = "Editor State", default_open = true)]
pub struct EditorState {
    /// Active voxel authoring tool (`Paint` or `Carve`).
    pub active_tool: EditorTool,
    /// Voxel brush radius in cells (`1..=8`).
    #[inspect(range(min = 1, max = 8, step = 1))]
    pub brush_size: u32,
    /// Voxel material color applied when painting.
    #[inspect(with = "voxel_material_adapter")]
    pub current_material: VoxelMaterial,
    /// Whether voxel editing mode is active (`false` while navigating in PLAY mode).
    pub enabled: bool,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            active_tool: EditorTool::Paint,
            brush_size: 2,
            current_material: VoxelMaterial::new(128, 200, 220, 16),
            enabled: false,
        }
    }
}

/// Result of a ray-octree intersection.
#[derive(Resource, Default)]
pub struct VoxelHit {
    pub hit: Option<HitInfo>,
}

#[derive(Clone, Debug)]
pub struct HitInfo {
    pub position: Vec3,
    pub normal: Vec3,
    pub cell: IVec3,
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

pub struct EditorPlugin;

impl Plugin for EditorPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins(KernelInputCorePlugin);
        app.init_resource::<EditorState>();
        app.init_resource::<VoxelHit>();
        app.init_resource::<VoxelUndoStack>();
        app.add_systems(
            PreUpdate,
            propose_voxel_tool_capture.in_set(InputSet::ProposeCapture),
        );
        app.add_systems(
            Update,
            (
                toggle_editor,
                toggle_tool,
                adjust_brush_size,
                editor_raycast,
                apply_tool,
                undo_redo_shortcuts,
            )
                .chain(),
        );
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// Propose [`CAPTURE_VOXEL_TOOL`] on `LMB` when EDIT mode is enabled over the
/// 3D viewport.
fn propose_voxel_tool_capture(
    state: Res<EditorState>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    ui_gate: Res<UiInputGate>,
    mut capture: ResMut<PointerCaptureState>,
) {
    if !state.enabled || ui_gate.pointer_over_ui || ui_gate.pointer_dragging_ui
    {
        return;
    }
    if mouse_buttons.just_pressed(MouseButton::Left) {
        capture.propose(CAPTURE_VOXEL_TOOL, MouseButton::Left);
    }
}

/// Toggle EDIT / PLAY mode via [`GlobalAction::ToggleMode`] (`Tab`).
fn toggle_editor(
    global_actions: Res<ActionState<GlobalAction>>,
    mut state: ResMut<EditorState>,
) {
    if global_actions.just_pressed(GlobalAction::ToggleMode) {
        state.enabled = !state.enabled;
    }
}

/// Switch between Paint (`1`) and Carve (`2`) via [`LevelEditorAction`].
fn toggle_tool(
    editor_actions: Option<Res<ActionState<LevelEditorAction>>>,
    mut state: ResMut<EditorState>,
) {
    if !state.enabled {
        return;
    }
    let Some(actions) = editor_actions else {
        return;
    };
    if actions.just_pressed(LevelEditorAction::Editor(EditorToolAction::ToolPaint))
    {
        state.active_tool = EditorTool::Paint;
    }
    if actions.just_pressed(LevelEditorAction::Editor(EditorToolAction::ToolCarve))
    {
        state.active_tool = EditorTool::Carve;
    }
}

/// Adjust brush radius (`[` / `]`) via [`LevelEditorAction`].
fn adjust_brush_size(
    editor_actions: Option<Res<ActionState<LevelEditorAction>>>,
    mut state: ResMut<EditorState>,
) {
    if !state.enabled {
        return;
    }
    let Some(actions) = editor_actions else {
        return;
    };
    if actions
        .just_pressed(LevelEditorAction::Editor(EditorToolAction::BrushLarger))
    {
        state.brush_size = (state.brush_size + 1).min(8);
    }
    if actions
        .just_pressed(LevelEditorAction::Editor(EditorToolAction::BrushSmaller))
    {
        state.brush_size = state.brush_size.saturating_sub(1).max(1);
    }
}

/// Cast a ray from the camera centre into the SVO and store the hit.
fn editor_raycast(
    state: Res<EditorState>,
    svo: Res<VoxelWorld>,
    camera_q: Query<&Transform, With<Camera3d>>,
    mut hit: ResMut<VoxelHit>,
) {
    hit.hit = None;
    if !state.enabled {
        return;
    }

    let Ok(cam_tf) = camera_q.single() else {
        return;
    };

    let origin = cam_tf.translation;
    let direction = *cam_tf.forward();

    if let Some((pos, normal)) = svo.raycast(origin, direction, 200.0) {
        let cell = pos.floor().as_ivec3();
        hit.hit = Some(HitInfo {
            position: pos,
            normal,
            cell,
        });
    }
}

/// Apply paint/carve when [`CAPTURE_VOXEL_TOOL`] owns pointer capture (and
/// editor is active), recording each drag as an atomic undo stroke.
fn apply_tool(
    capture: Res<PointerCaptureState>,
    state: Res<EditorState>,
    hit: Res<VoxelHit>,
    mut svo: ResMut<VoxelWorld>,
    mut undo: ResMut<VoxelUndoStack>,
) {
    if !state.enabled || !capture.is_owned_by(CAPTURE_VOXEL_TOOL) {
        if undo.has_active_stroke() {
            undo.commit_stroke();
        }
        return;
    }
    let Some(ref info) = hit.hit else { return };

    if !undo.has_active_stroke() {
        let label = match state.active_tool {
            EditorTool::Paint => "Paint",
            EditorTool::Carve => "Carve",
        };
        undo.begin_stroke(label);
    }

    let brush_r = state.brush_size as f32;
    let brush_ri = state.brush_size as i32;

    match state.active_tool {
        EditorTool::Paint => {
            let center = info.cell + info.normal.round().as_ivec3();
            apply_brush(center, brush_ri, brush_r, |cell| {
                undo.apply_and_record(&mut svo, cell, Some(state.current_material));
            });
        },
        EditorTool::Carve => {
            apply_brush(info.cell, brush_ri, brush_r, |cell| {
                undo.apply_and_record(&mut svo, cell, None);
            });
        },
    }
}

/// Undo (`Ctrl+Z`) and Redo (`Ctrl+Y`) via [`GlobalAction`].
fn undo_redo_shortcuts(
    global_actions: Res<ActionState<GlobalAction>>,
    mut svo: ResMut<VoxelWorld>,
    mut undo: ResMut<VoxelUndoStack>,
) {
    if global_actions.just_pressed(GlobalAction::Undo) {
        undo.undo(&mut svo);
    } else if global_actions.just_pressed(GlobalAction::Redo) {
        undo.redo(&mut svo);
    }
}

fn apply_brush(
    center: IVec3,
    brush_ri: i32,
    brush_r: f32,
    mut apply: impl FnMut(IVec3),
) {
    for dx in -brush_ri..=brush_ri {
        for dy in -brush_ri..=brush_ri {
            for dz in -brush_ri..=brush_ri {
                let offset = IVec3::new(dx, dy, dz);
                if offset.as_vec3().length() <= brush_r {
                    apply(center + offset);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_state_defaults() {
        let state = EditorState::default();
        assert_eq!(state.active_tool, EditorTool::Paint);
        assert_eq!(state.brush_size, 2);
        assert!(!state.enabled);
    }

    #[test]
    fn brush_sphere_coverage() {
        // Brush size 1 should cover a 3x3x3 area, filtering by distance
        let brush_r = 1.0f32;
        let brush_ri = 1i32;
        let mut count = 0u32;
        for dx in -brush_ri..=brush_ri {
            for dy in -brush_ri..=brush_ri {
                for dz in -brush_ri..=brush_ri {
                    let off = IVec3::new(dx, dy, dz);
                    if off.as_vec3().length() <= brush_r {
                        count += 1;
                    }
                }
            }
        }
        // Centre + 6 face neighbours = 7
        assert_eq!(count, 7);
    }

    #[test]
    fn hit_test_raycast() {
        let mut world = VoxelWorld::new(8);
        let mat = VoxelMaterial::new(255, 0, 0, 16);
        // Place a block at (128,128,128)
        world.set_voxel(IVec3::new(128, 128, 128), mat);

        // Cast towards it
        let origin = Vec3::new(128.5, 128.5, 140.0);
        let dir = Vec3::new(0.0, 0.0, -1.0);
        let result = world.raycast(origin, dir, 50.0);
        assert!(result.is_some());
    }
}
