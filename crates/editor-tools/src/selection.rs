//! Unified 3D entity & voxel-region selection, clipboard, group editing, and
//! 3D overlay rendering (`SelectionPlugin`).

use bevy::{
    prelude::*,
    window::PrimaryWindow,
};
use diagram_render::DiagramDrawBuffer;
use kernel_input::{
    ActionState,
    PointerCaptureState,
    PointerLockController,
    UiInputGate,
};
use kernel_introspect::{
    CapturedLogLevel,
    LogRingBuffer,
    SelectedEntities,
};
use voxel_svo::svo::{
    raycast_volume_instance,
    VoxelMaterial,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
};

use crate::{
    core::{
        editor_pick_ray,
        editor_ray_max_dist,
        EditorState,
        EditorTool,
        VoxelHit,
    },
    input_actions::{
        EditorToolAction,
        LevelEditorAction,
        CAPTURE_VOXEL_TOOL,
    },
    undo::VoxelUndoStack,
};

/// Safety cap on voxels touched by a single group operation (40 × 40 × 40).
pub const MAX_GROUP_OP_VOXELS: usize = 65_536;

/// Default half-extents for pickable scene entities that do not specify
/// [`PickBounds`].
pub const DEFAULT_PICK_HALF_EXTENTS: Vec3 = Vec3::splat(2.0);

/// Marker component excluding an entity from 3D viewport entity picking
/// (e.g. invisible ground colliders).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct NonPickable;

/// Axis-aligned bounding box half-extents around an entity's [`Transform`]
/// used for 3D viewport raycast picking and selection outline rendering.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PickBounds {
    pub half_extents: Vec3,
}

impl PickBounds {
    pub const fn new(half_extents: Vec3) -> Self {
        Self { half_extents }
    }
}

impl Default for PickBounds {
    fn default() -> Self {
        Self {
            half_extents: DEFAULT_PICK_HALF_EXTENTS,
        }
    }
}

/// Mirror plane axis for voxel group operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorAxis {
    X,
    Z,
}

/// Candidate entity AABB for [`resolve_pick`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickCandidate {
    pub entity: Entity,
    pub min: Vec3,
    pub max: Vec3,
}

/// Candidate dynamic [`VoxelVolumeInstance`] for exact local-SVO picking in
/// [`resolve_pick_with_instances`].
#[derive(Clone, Copy, Debug)]
pub struct InstancePickCandidate<'a> {
    pub entity: Entity,
    pub asset: &'a VoxelVolumeAsset,
    pub global_tf: GlobalTransform,
    pub voxel_scale: f32,
}

/// Outcome of unified 3D entity-vs-voxel raycast picking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PickResult {
    Entity {
        entity: Entity,
        t: f32,
    },
    Voxel {
        cell: IVec3,
        normal: Vec3,
        t: f32,
    },
    None,
}

/// Slab-method ray-AABB intersection returning the nearest hit distance `t`
/// within `[0.0, max_dist]`.
pub fn ray_aabb_intersect(
    origin: Vec3,
    dir: Vec3,
    min: Vec3,
    max: Vec3,
    max_dist: f32,
) -> Option<f32> {
    let mut t_min = 0.0_f32;
    let mut t_max = max_dist;

    for axis in 0..3 {
        let o = origin[axis];
        let d = dir[axis];
        let lo = min[axis];
        let hi = max[axis];
        if d.abs() < 1e-8 {
            if o < lo || o > hi {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (lo - o) * inv;
            let mut t2 = (hi - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_min = t_min.max(t1);
            t_max = t_max.min(t2);
            if t_min > t_max {
                return None;
            }
        }
    }

    (t_min <= t_max && t_max >= 0.0 && t_min <= max_dist).then_some(t_min)
}

/// Resolve the nearest hit between pickable scene entities, dynamic
/// [`VoxelVolumeInstance`] entities (exact local-SVO raycast after fast
/// world-AABB reject), and a static SVO voxel hit.
///
/// Entities win ties (`t_entity <= t_voxel`) so point/directional lights and
/// props embedded near voxel surfaces remain easy to select.
pub fn resolve_pick_with_instances(
    ray: Ray3d,
    max_dist: f32,
    entities: &[PickCandidate],
    instances: &[InstancePickCandidate<'_>],
    voxel_hit: Option<(IVec3, Vec3, f32)>,
) -> PickResult {
    let dir = *ray.direction;
    let mut best_entity: Option<(Entity, f32)> = None;
    for cand in entities {
        if let Some(t) =
            ray_aabb_intersect(ray.origin, dir, cand.min, cand.max, max_dist)
        {
            if best_entity.is_none_or(|(_, best_t)| t < best_t) {
                best_entity = Some((cand.entity, t));
            }
        }
    }

    for inst in instances {
        let (wmin, wmax) = inst.asset.world_aabb(&inst.global_tf, inst.voxel_scale);
        let Some(t_aabb) =
            ray_aabb_intersect(ray.origin, dir, wmin, wmax, max_dist)
        else {
            continue;
        };
        if best_entity.is_some_and(|(_, best_t)| t_aabb > best_t) {
            continue;
        }
        if let Some(hit) = raycast_volume_instance(
            inst.asset,
            &inst.global_tf,
            inst.voxel_scale,
            ray.origin,
            dir,
            max_dist,
        ) {
            if best_entity.is_none_or(|(_, best_t)| hit.t_world < best_t) {
                best_entity = Some((inst.entity, hit.t_world));
            }
        }
    }

    match (best_entity, voxel_hit) {
        (Some((entity, te)), Some((_, _, tv))) if te <= tv => {
            PickResult::Entity { entity, t: te }
        },
        (Some((entity, te)), None) => PickResult::Entity { entity, t: te },
        (_, Some((cell, normal, tv))) if tv <= max_dist => PickResult::Voxel {
            cell,
            normal,
            t: tv,
        },
        _ => PickResult::None,
    }
}

/// Resolve the nearest hit between pickable scene entities and an SVO voxel hit.
pub fn resolve_pick(
    ray: Ray3d,
    max_dist: f32,
    entities: &[PickCandidate],
    voxel_hit: Option<(IVec3, Vec3, f32)>,
) -> PickResult {
    resolve_pick_with_instances(ray, max_dist, entities, &[], voxel_hit)
}

// ---------------------------------------------------------------------------
// Voxel Clipboard & Undoable Group Operations
// ---------------------------------------------------------------------------

/// Sparse voxel clipboard for Copy / Cut / Paste / Rotate / Mirror operations.
#[derive(Resource, Default, Clone, Debug, PartialEq, Eq)]
pub struct VoxelClipboard {
    /// Bounding dimensions `(dx, dy, dz)` in voxels (`IVec3::ZERO` when empty).
    pub size: IVec3,
    /// Non-empty voxels stored at local coordinates `0 <= offset < size`.
    pub voxels: Vec<(IVec3, VoxelMaterial)>,
}

impl VoxelClipboard {
    pub fn is_empty(&self) -> bool {
        self.voxels.is_empty()
    }

    pub fn voxel_count(&self) -> usize {
        self.voxels.len()
    }

    /// Copy all non-empty voxels inside the inclusive `[min, max]` region.
    pub fn copy_from_world(
        world: &VoxelWorld,
        min: IVec3,
        max: IVec3,
    ) -> Self {
        let lo = min.min(max);
        let hi = min.max(max);
        let size = (hi - lo) + IVec3::ONE;
        let volume = region_volume(lo, hi);
        if volume == 0 || volume > MAX_GROUP_OP_VOXELS {
            return Self::default();
        }

        let mut voxels = Vec::new();
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let pos = IVec3::new(x, y, z);
                    if let Some(mat) = world.get_voxel(pos) {
                        voxels.push((pos - lo, mat));
                    }
                }
            }
        }
        Self { size, voxels }
    }

    /// Rotate clipboard voxels 90° clockwise around `+Y` inside local `[0, size)`.
    pub fn rotate_y_90(&mut self) {
        if self.size.x <= 0 || self.size.y <= 0 || self.size.z <= 0 {
            return;
        }
        let sz = self.size.z;
        for (pos, _) in &mut self.voxels {
            let x = pos.x;
            let z = pos.z;
            pos.x = sz - 1 - z;
            pos.z = x;
        }
        self.size = IVec3::new(self.size.z, self.size.y, self.size.x);
    }

    /// Mirror clipboard voxels across the local `X` or `Z` center plane.
    pub fn mirror(
        &mut self,
        axis: MirrorAxis,
    ) {
        if self.size.x <= 0 || self.size.y <= 0 || self.size.z <= 0 {
            return;
        }
        match axis {
            MirrorAxis::X => {
                let sx = self.size.x;
                for (pos, _) in &mut self.voxels {
                    pos.x = sx - 1 - pos.x;
                }
            },
            MirrorAxis::Z => {
                let sz = self.size.z;
                for (pos, _) in &mut self.voxels {
                    pos.z = sz - 1 - pos.z;
                }
            },
        }
    }

    /// Stamp clipboard voxels into `world` starting at `origin`, recording a
    /// single undoable stroke on `undo`. Returns the number of voxels pasted.
    pub fn paste_into_world(
        &self,
        world: &mut VoxelWorld,
        undo: &mut VoxelUndoStack,
        origin: IVec3,
        label: &str,
    ) -> usize {
        if self.voxels.is_empty() {
            return 0;
        }
        undo.begin_stroke(label);
        for &(offset, mat) in &self.voxels {
            undo.apply_and_record(world, origin + offset, Some(mat));
        }
        undo.commit_stroke();
        self.voxels.len()
    }
}

/// Inclusive integer volume of `[min, max]`, saturating on overflow.
pub fn region_volume(
    min: IVec3,
    max: IVec3,
) -> usize {
    let lo = min.min(max);
    let hi = min.max(max);
    let dims = (hi - lo) + IVec3::ONE;
    if dims.x <= 0 || dims.y <= 0 || dims.z <= 0 {
        return 0;
    }
    (dims.x as usize)
        .saturating_mul(dims.y as usize)
        .saturating_mul(dims.z as usize)
}

/// Fill every cell in the inclusive `[min, max]` region with `material` as a
/// single undoable stroke. Returns the number of cells processed (`0` if the
/// region exceeds [`MAX_GROUP_OP_VOXELS`]).
pub fn fill_voxel_region(
    world: &mut VoxelWorld,
    undo: &mut VoxelUndoStack,
    min: IVec3,
    max: IVec3,
    material: VoxelMaterial,
) -> usize {
    let lo = min.min(max);
    let hi = min.max(max);
    let volume = region_volume(lo, hi);
    if volume == 0 || volume > MAX_GROUP_OP_VOXELS {
        return 0;
    }

    undo.begin_stroke("Fill Region");
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                undo.apply_and_record(
                    world,
                    IVec3::new(x, y, z),
                    Some(material),
                );
            }
        }
    }
    undo.commit_stroke();
    volume
}

/// Copy `[min, max]` into a [`VoxelClipboard`] and remove all voxels in that
/// region as a single undoable stroke.
pub fn cut_voxel_region(
    world: &mut VoxelWorld,
    undo: &mut VoxelUndoStack,
    min: IVec3,
    max: IVec3,
) -> VoxelClipboard {
    let lo = min.min(max);
    let hi = min.max(max);
    let clip = VoxelClipboard::copy_from_world(world, lo, hi);
    if clip.is_empty() {
        return clip;
    }

    undo.begin_stroke("Cut Region");
    for &(offset, _) in &clip.voxels {
        undo.apply_and_record(world, lo + offset, None);
    }
    undo.commit_stroke();
    clip
}

/// Rotate the inclusive `[min, max]` region 90° clockwise around `+Y` in place
/// (anchored at `min`), recording clear + write as a single undoable stroke.
/// Returns the updated `(min, new_max)` bounds.
pub fn rotate_voxel_region_y90(
    world: &mut VoxelWorld,
    undo: &mut VoxelUndoStack,
    min: IVec3,
    max: IVec3,
) -> (IVec3, IVec3) {
    let lo = min.min(max);
    let hi = min.max(max);
    let mut clip = VoxelClipboard::copy_from_world(world, lo, hi);
    if clip.size == IVec3::ZERO {
        return (lo, hi);
    }

    let old_voxels = clip.voxels.clone();
    clip.rotate_y_90();
    let new_hi = lo + clip.size - IVec3::ONE;

    undo.begin_stroke("Rotate Region 90° Y");
    for (offset, _) in old_voxels {
        undo.apply_and_record(world, lo + offset, None);
    }
    for (offset, mat) in clip.voxels {
        undo.apply_and_record(world, lo + offset, Some(mat));
    }
    undo.commit_stroke();
    (lo, new_hi)
}

/// Mirror the inclusive `[min, max]` region in place along `axis` as a single
/// undoable stroke.
pub fn mirror_voxel_region(
    world: &mut VoxelWorld,
    undo: &mut VoxelUndoStack,
    min: IVec3,
    max: IVec3,
    axis: MirrorAxis,
) {
    let lo = min.min(max);
    let hi = min.max(max);
    let mut clip = VoxelClipboard::copy_from_world(world, lo, hi);
    if clip.is_empty() {
        return;
    }

    let old_voxels = clip.voxels.clone();
    clip.mirror(axis);

    let label = match axis {
        MirrorAxis::X => "Mirror Region X",
        MirrorAxis::Z => "Mirror Region Z",
    };
    undo.begin_stroke(label);
    for (offset, _) in old_voxels {
        undo.apply_and_record(world, lo + offset, None);
    }
    for (offset, mat) in clip.voxels {
        undo.apply_and_record(world, lo + offset, Some(mat));
    }
    undo.commit_stroke();
}

/// Move all occupied voxels inside the inclusive `[min, max]` region by
/// `delta` voxels as a single atomic undoable stroke.
///
/// Clears source cells before writing destination cells so overlapping moves
/// never clobber moved voxels. Returns `(new_min, new_max, moved_count)`.
pub fn move_voxel_region(
    world: &mut VoxelWorld,
    undo: &mut VoxelUndoStack,
    min: IVec3,
    max: IVec3,
    delta: IVec3,
) -> (IVec3, IVec3, usize) {
    let lo = min.min(max);
    let hi = min.max(max);
    if delta == IVec3::ZERO {
        return (lo, hi, 0);
    }
    let new_lo = lo + delta;
    let new_hi = hi + delta;

    let clip = VoxelClipboard::copy_from_world(world, lo, hi);
    if clip.is_empty() {
        return (new_lo, new_hi, 0);
    }

    undo.begin_stroke("Move Voxel Region");
    for &(offset, _) in &clip.voxels {
        undo.apply_and_record(world, lo + offset, None);
    }
    for &(offset, mat) in &clip.voxels {
        undo.apply_and_record(world, new_lo + offset, Some(mat));
    }
    undo.commit_stroke();
    (new_lo, new_hi, clip.voxels.len())
}

/// Non-destructive live voxel-region move session used while dragging the
/// transform gizmo.
///
/// Snapshots the source voxels on drag start and tracks the exact voxels
/// displaced at the current preview offset so intermediate positions traversed
/// during a drag never permanently clobber background voxels. On release,
/// [`Self::commit`] pushes a single atomic [`VoxelStroke`] onto
/// [`VoxelUndoStack`].
#[derive(Clone, Debug)]
pub struct LiveVoxelMove {
    orig_min: IVec3,
    orig_max: IVec3,
    source_voxels: Vec<(IVec3, VoxelMaterial)>,
    displaced: Vec<(IVec3, Option<VoxelMaterial>)>,
    cleared_source: bool,
    delta: IVec3,
}

impl LiveVoxelMove {
    /// Snapshot all occupied voxels in the inclusive `[min, max]` region.
    pub fn begin(
        world: &VoxelWorld,
        min: IVec3,
        max: IVec3,
    ) -> Self {
        let orig_min = min.min(max);
        let orig_max = min.max(max);
        let mut source_voxels = Vec::new();
        for z in orig_min.z..=orig_max.z {
            for y in orig_min.y..=orig_max.y {
                for x in orig_min.x..=orig_max.x {
                    let pos = IVec3::new(x, y, z);
                    if let Some(mat) = world.get_voxel(pos) {
                        source_voxels.push((pos, mat));
                    }
                }
            }
        }
        Self {
            orig_min,
            orig_max,
            source_voxels,
            displaced: Vec::new(),
            cleared_source: false,
            delta: IVec3::ZERO,
        }
    }

    pub fn delta(&self) -> IVec3 {
        self.delta
    }

    pub fn orig_bounds(&self) -> (IVec3, IVec3) {
        (self.orig_min, self.orig_max)
    }

    pub fn current_bounds(&self) -> (IVec3, IVec3) {
        (self.orig_min + self.delta, self.orig_max + self.delta)
    }

    /// Move the live preview to `new_delta` (relative to the drag start).
    ///
    /// Restores any background voxels displaced at the previous preview offset
    /// before stamping the moved voxels at `new_delta`. Returns `true` if the
    /// offset changed.
    pub fn update(
        &mut self,
        world: &mut VoxelWorld,
        new_delta: IVec3,
    ) -> bool {
        if new_delta == self.delta {
            return false;
        }

        // 1. Restore voxels displaced at the previous preview offset.
        for (pos, prev) in self.displaced.drain(..) {
            match prev {
                Some(mat) => world.set_voxel(pos, mat),
                None => world.remove_voxel(pos),
            }
        }

        // 2. Returning to origin restores the source voxels cleanly.
        if new_delta == IVec3::ZERO {
            if self.cleared_source {
                for &(pos, mat) in &self.source_voxels {
                    world.set_voxel(pos, mat);
                }
                self.cleared_source = false;
            }
            self.delta = IVec3::ZERO;
            return true;
        }

        // 3. Clear source cells once before stamping at the new offset.
        if !self.cleared_source {
            for &(pos, _) in &self.source_voxels {
                world.remove_voxel(pos);
            }
            self.cleared_source = true;
        }

        // 4. Record displaced cells and write moved voxels at `orig + new_delta`.
        self.displaced.reserve(self.source_voxels.len());
        for &(orig_pos, mat) in &self.source_voxels {
            let dst = orig_pos + new_delta;
            let prev = world.get_voxel(dst);
            self.displaced.push((dst, prev));
            world.set_voxel(dst, mat);
        }

        self.delta = new_delta;
        true
    }

    /// Finalize the live move and push a single atomic [`VoxelStroke`] onto
    /// `undo` (no-op if `delta == IVec3::ZERO` or the selection was empty).
    pub fn commit(
        self,
        world: &VoxelWorld,
        undo: &mut VoxelUndoStack,
    ) -> (IVec3, IVec3, usize) {
        let bounds = self.current_bounds();
        if self.delta == IVec3::ZERO || self.source_voxels.is_empty() {
            return (bounds.0, bounds.1, 0);
        }

        let mut before_map: std::collections::HashMap<
            IVec3,
            Option<VoxelMaterial>,
        > = std::collections::HashMap::with_capacity(
            self.source_voxels.len() + self.displaced.len(),
        );
        for &(pos, mat) in &self.source_voxels {
            before_map.insert(pos, Some(mat));
        }
        for &(dst, prev) in &self.displaced {
            before_map.entry(dst).or_insert(prev);
        }

        let mut edits = Vec::with_capacity(before_map.len());
        for (pos, before) in before_map {
            let after = world.get_voxel(pos);
            if before != after {
                edits.push(crate::undo::VoxelEdit { pos, before, after });
            }
        }
        undo.push_stroke(crate::undo::VoxelStroke {
            label: "Move Voxel Region".into(),
            edits,
        });
        (bounds.0, bounds.1, self.source_voxels.len())
    }
}

// ---------------------------------------------------------------------------
// Box-Select Drag State & Plugin
// ---------------------------------------------------------------------------

/// Transient drag anchor for [`EditorTool::BoxSelect`].
#[derive(Resource, Default, Clone, Debug)]
pub struct BoxSelectState {
    pub anchor: Option<IVec3>,
}

/// Registers unified 3D picking, box-selection, clipboard group shortcuts, and
/// 3D selection overlay rendering via [`DiagramDrawBuffer`].
pub struct SelectionPlugin;

impl Plugin for SelectionPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.init_resource::<SelectedEntities>();
        app.init_resource::<VoxelClipboard>();
        app.init_resource::<BoxSelectState>();
        app.add_systems(
            Update,
            (
                selection_pick_system,
                selection_group_shortcuts,
                draw_selection_overlays,
            )
                .chain(),
        );
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// Handle `LMB` clicks in [`EditorTool::Select`] (unified entity + voxel
/// picking with `Shift` multi-select) and `LMB` drags in
/// [`EditorTool::BoxSelect`] (3D voxel region bounds).
#[allow(clippy::too_many_arguments)]
fn selection_pick_system(
    state: Res<EditorState>,
    capture: Res<PointerCaptureState>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_gate: Res<UiInputGate>,
    pointer_lock: Option<Res<PointerLockController>>,
    svo: Res<VoxelWorld>,
    voxel_hit: Res<VoxelHit>,
    camera_q: Query<(&Camera, &Transform, &Projection), With<Camera3d>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    pickable_q: Query<
        (Entity, &Transform, Option<&PickBounds>),
        (
            With<Name>,
            Without<Camera3d>,
            Without<NonPickable>,
            Without<VoxelVolumeInstance>,
        ),
    >,
    volume_q: Query<
        (Entity, &GlobalTransform, &VoxelVolumeInstance),
        Without<NonPickable>,
    >,
    volume_assets: Option<Res<Assets<VoxelVolumeAsset>>>,
    mut selected: ResMut<SelectedEntities>,
    mut box_state: ResMut<BoxSelectState>,
) {
    if !state.enabled || ui_gate.pointer_over_ui || ui_gate.pointer_dragging_ui
    {
        if !mouse_buttons.pressed(MouseButton::Left) {
            box_state.anchor = None;
        }
        return;
    }

    let tool_captured = capture.is_owned_by(CAPTURE_VOXEL_TOOL);
    let shift_held = keys.pressed(KeyCode::ShiftLeft)
        || keys.pressed(KeyCode::ShiftRight);

    match state.active_tool {
        EditorTool::BoxSelect => {
            if !tool_captured || !mouse_buttons.pressed(MouseButton::Left) {
                box_state.anchor = None;
                return;
            }
            if let Some(ref hit) = voxel_hit.hit {
                let anchor = *box_state.anchor.get_or_insert(hit.cell);
                selected.set_voxel_region(anchor, hit.cell);
            }
        },
        EditorTool::Select => {
            box_state.anchor = None;
            if !tool_captured || !mouse_buttons.just_pressed(MouseButton::Left)
            {
                return;
            }
            let Ok((camera, cam_tf, projection)) = camera_q.single() else {
                return;
            };
            let cam_global_tf = GlobalTransform::from(*cam_tf);
            let locked = pointer_lock.is_some_and(|pl| pl.is_locked);
            let window = window_q.single().ok();
            let Some(ray) =
                editor_pick_ray(camera, &cam_global_tf, window, locked)
            else {
                return;
            };
            let max_dist = editor_ray_max_dist(projection, &svo);

            let candidates: Vec<PickCandidate> = pickable_q
                .iter()
                .map(|(entity, tf, bounds)| {
                    let half = bounds
                        .map_or(DEFAULT_PICK_HALF_EXTENTS, |b| b.half_extents)
                        * tf.scale.abs().max(Vec3::splat(0.1));
                    PickCandidate {
                        entity,
                        min: tf.translation - half,
                        max: tf.translation + half,
                    }
                })
                .collect();

            let instance_candidates: Vec<InstancePickCandidate<'_>> =
                if let Some(ref assets) = volume_assets {
                    volume_q
                        .iter()
                        .filter_map(|(entity, gtf, inst)| {
                            let asset = assets.get(&inst.asset)?;
                            Some(InstancePickCandidate {
                                entity,
                                asset,
                                global_tf: *gtf,
                                voxel_scale: inst.voxel_scale,
                            })
                        })
                        .collect()
                } else {
                    Vec::new()
                };

            let v_hit = voxel_hit.hit.as_ref().map(|h| {
                let t = (h.position - ray.origin).dot(*ray.direction).max(0.0);
                (h.cell, h.normal, t)
            });

            match resolve_pick_with_instances(
                ray,
                max_dist,
                &candidates,
                &instance_candidates,
                v_hit,
            ) {
                PickResult::Entity { entity, .. } => {
                    if shift_held {
                        selected.toggle_entity(entity);
                    } else {
                        selected.select_single(entity);
                    }
                },
                PickResult::Voxel { cell, .. } => {
                    if shift_held {
                        if let Some((lo, hi)) = selected.voxel_region {
                            selected.set_voxel_region(
                                lo.min(cell),
                                hi.max(cell),
                            );
                        } else {
                            selected.set_voxel_region(cell, cell);
                        }
                    } else {
                        selected.clear_entities();
                        selected.set_voxel_region(cell, cell);
                    }
                },
                PickResult::None => {
                    if !shift_held {
                        selected.clear_all();
                    }
                },
            }
        },
        EditorTool::Paint | EditorTool::Carve => {
            box_state.anchor = None;
        },
    }
}

/// Keyboard shortcuts for voxel region Copy / Cut / Paste / Fill / Rotate /
/// Mirror / Clear via [`LevelEditorAction`].
#[allow(clippy::too_many_arguments)]
fn selection_group_shortcuts(
    state: Res<EditorState>,
    editor_actions: Option<Res<ActionState<LevelEditorAction>>>,
    voxel_hit: Res<VoxelHit>,
    mut selected: ResMut<SelectedEntities>,
    mut clipboard: ResMut<VoxelClipboard>,
    mut svo: ResMut<VoxelWorld>,
    mut undo: ResMut<VoxelUndoStack>,
    logs: Option<Res<LogRingBuffer>>,
) {
    if !state.enabled {
        return;
    }
    let Some(actions) = editor_actions else {
        return;
    };

    let push_log = |msg: String| {
        if let Some(ref ring) = logs {
            ring.push(CapturedLogLevel::Info, "selection", msg);
        }
    };

    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::SelectionClear,
    )) {
        selected.clear_all();
        push_log("Cleared selection".into());
        return;
    }

    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::SelectionCopy,
    )) {
        if let Some((min, max)) = selected.voxel_region {
            *clipboard = VoxelClipboard::copy_from_world(&svo, min, max);
            push_log(format!("Copied {} voxels", clipboard.voxel_count()));
        }
    }

    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::SelectionCut,
    )) {
        if let Some((min, max)) = selected.voxel_region {
            *clipboard = cut_voxel_region(&mut svo, &mut undo, min, max);
            push_log(format!("Cut {} voxels", clipboard.voxel_count()));
        }
    }

    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::SelectionPaste,
    )) {
        if !clipboard.is_empty() {
            let origin = voxel_hit
                .hit
                .as_ref()
                .map(|h| h.cell + h.normal.round().as_ivec3())
                .or_else(|| selected.voxel_region.map(|(min, _)| min));
            if let Some(origin) = origin {
                let n = clipboard.paste_into_world(
                    &mut svo,
                    &mut undo,
                    origin,
                    "Paste Region",
                );
                selected.set_voxel_region(
                    origin,
                    origin + clipboard.size - IVec3::ONE,
                );
                push_log(format!("Pasted {n} voxels at {origin}"));
            }
        }
    }

    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::SelectionFill,
    )) {
        if let Some((min, max)) = selected.voxel_region {
            let n = fill_voxel_region(
                &mut svo,
                &mut undo,
                min,
                max,
                state.current_material,
            );
            if n > 0 {
                push_log(format!("Filled {n} voxels"));
            }
        }
    }

    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::SelectionRotateY,
    )) {
        if let Some((min, max)) = selected.voxel_region {
            let (new_min, new_max) =
                rotate_voxel_region_y90(&mut svo, &mut undo, min, max);
            selected.set_voxel_region(new_min, new_max);
            push_log("Rotated voxel region 90° Y".into());
        }
    }

    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::SelectionMirrorX,
    )) {
        if let Some((min, max)) = selected.voxel_region {
            mirror_voxel_region(
                &mut svo,
                &mut undo,
                min,
                max,
                MirrorAxis::X,
            );
            push_log("Mirrored voxel region along X".into());
        }
    }
}

/// Render 3D outlines for selected entities (including OBB wireframes and
/// socket markers for [`VoxelVolumeInstance`]s), the active voxel selection
/// region, and the hovered voxel cell via [`DiagramDrawBuffer`].
fn draw_selection_overlays(
    state: Res<EditorState>,
    selected: Res<SelectedEntities>,
    voxel_hit: Res<VoxelHit>,
    transforms_q: Query<(
        &Transform,
        Option<&GlobalTransform>,
        Option<&PickBounds>,
        Option<&VoxelVolumeInstance>,
    )>,
    volume_assets: Option<Res<Assets<VoxelVolumeAsset>>>,
    diagram: Option<ResMut<DiagramDrawBuffer>>,
) {
    let Some(mut diagram) = diagram else {
        return;
    };
    if !state.enabled {
        return;
    }

    // Selected entity AABBs / OBBs (X-ray so lights/props are visible through terrain).
    for (idx, &entity) in selected.entities.iter().enumerate() {
        let Ok((tf, gtf_opt, bounds, vol_opt)) = transforms_q.get(entity)
        else {
            continue;
        };
        let color = if idx == 0 {
            LinearRgba::new(1.0, 0.82, 0.2, 0.95)
        } else {
            LinearRgba::new(0.25, 0.85, 1.0, 0.9)
        };
        if let (Some(vol), Some(assets)) = (vol_opt, volume_assets.as_deref()) {
            if let Some(asset) = assets.get(&vol.asset) {
                let m = gtf_opt
                    .map(|g| g.to_matrix())
                    .unwrap_or_else(|| tf.to_matrix());
                let (lmin, lmax) = asset.entity_local_aabb(vol.voxel_scale);
                draw_obb(&mut diagram, m, lmin, lmax, color, true);
                // Render BlueprintSocket markers on selected dynamic volumes.
                let sock_col = LinearRgba::new(0.2, 0.95, 1.0, 0.95);
                for sock in &asset.sockets {
                    let local_p = (Vec3::from_array(sock.local_pos)
                        - asset.origin_anchor)
                        * vol.voxel_scale;
                    let wp = m.transform_point3(local_p);
                    let r = (0.35 * vol.voxel_scale).max(0.15);
                    diagram.line(wp - Vec3::X * r, wp + Vec3::X * r, sock_col, true);
                    diagram.line(wp - Vec3::Y * r, wp + Vec3::Y * r, sock_col, true);
                    diagram.line(wp - Vec3::Z * r, wp + Vec3::Z * r, sock_col, true);
                    let fwd = m
                        .transform_vector3(Vec3::from_array(sock.local_forward))
                        .normalize_or_zero();
                    if fwd.length_squared() > 0.1 {
                        diagram.line(wp, wp + fwd * (r * 2.5), color, true);
                    }
                }
                continue;
            }
        }
        let half = bounds
            .map_or(DEFAULT_PICK_HALF_EXTENTS, |b| b.half_extents)
            * tf.scale.abs().max(Vec3::splat(0.1));
        diagram.aabb(tf.translation - half, tf.translation + half, color, true);
    }

    // Active voxel selection region (depth-tested crisp box + subtle X-ray box).
    if let Some((min, max)) = selected.voxel_region {
        let lo = min.as_vec3();
        let hi = (max + IVec3::ONE).as_vec3();
        diagram.aabb(lo, hi, LinearRgba::new(0.2, 0.95, 1.0, 0.95), false);
        diagram.aabb(
            lo - Vec3::splat(0.03),
            hi + Vec3::splat(0.03),
            LinearRgba::new(0.2, 0.95, 1.0, 0.35),
            true,
        );
    }

    // Hovered voxel cell cursor highlight.
    if let Some(ref hit) = voxel_hit.hit {
        let lo = hit.cell.as_vec3();
        let hi = (hit.cell + IVec3::ONE).as_vec3();
        let color = match state.active_tool {
            EditorTool::Select | EditorTool::BoxSelect => {
                LinearRgba::new(0.95, 0.95, 0.4, 0.85)
            },
            EditorTool::Paint => LinearRgba::new(0.3, 1.0, 0.45, 0.85),
            EditorTool::Carve => LinearRgba::new(1.0, 0.35, 0.35, 0.85),
        };
        diagram.aabb(lo, hi, color, false);
    }
}

fn draw_obb(
    diagram: &mut DiagramDrawBuffer,
    world_from_local: Mat4,
    lmin: Vec3,
    lmax: Vec3,
    color: LinearRgba,
    xray: bool,
) {
    let corners = [
        world_from_local.transform_point3(Vec3::new(lmin.x, lmin.y, lmin.z)),
        world_from_local.transform_point3(Vec3::new(lmax.x, lmin.y, lmin.z)),
        world_from_local.transform_point3(Vec3::new(lmax.x, lmax.y, lmin.z)),
        world_from_local.transform_point3(Vec3::new(lmin.x, lmax.y, lmin.z)),
        world_from_local.transform_point3(Vec3::new(lmin.x, lmin.y, lmax.z)),
        world_from_local.transform_point3(Vec3::new(lmax.x, lmin.y, lmax.z)),
        world_from_local.transform_point3(Vec3::new(lmax.x, lmax.y, lmax.z)),
        world_from_local.transform_point3(Vec3::new(lmin.x, lmax.y, lmax.z)),
    ];
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (a, b) in EDGES {
        diagram.line(corners[a], corners[b], color, xray);
    }
}

// ---------------------------------------------------------------------------
// Atomic Undoable Detach & Bake (Task 2.7b.4)
// ---------------------------------------------------------------------------

/// Extract all occupied voxels in `[min, max]` from static [`VoxelWorld`] into
/// a new dynamic [`VoxelVolumeInstance`] entity at the exact matching world
/// `Transform`, clearing the static cells and recording an atomic undo entry.
pub fn detach_voxel_region_to_entity(
    world: &mut World,
    min: IVec3,
    max: IVec3,
) -> Option<(Entity, usize)> {
    let lo = min.min(max);
    let hi = min.max(max);
    let volume = region_volume(lo, hi);
    if volume == 0 || volume > MAX_GROUP_OP_VOXELS {
        return None;
    }

    let asset = {
        let vw = world.resource::<VoxelWorld>();
        VoxelVolumeAsset::from_world_region(vw, lo, hi)?
    };
    let origin_anchor = asset.origin_anchor;

    let mut world_edits = Vec::new();
    {
        let mut vw = world.resource_mut::<VoxelWorld>();
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let pos = IVec3::new(x, y, z);
                    if let Some(mat) = vw.get_voxel(pos) {
                        vw.remove_voxel(pos);
                        world_edits.push(crate::undo::VoxelEdit {
                            pos,
                            before: Some(mat),
                            after: None,
                        });
                    }
                }
            }
        }
    }
    if world_edits.is_empty() {
        return None;
    }

    let count = world_edits.len();
    let handle = world
        .resource_mut::<Assets<VoxelVolumeAsset>>()
        .add(asset);
    let transform = Transform::from_translation(lo.as_vec3() + origin_anchor);
    let instance = VoxelVolumeInstance::new(handle);
    let name = "Detached Voxel Entity".to_string();

    let entity = world
        .spawn((Name::new(name.clone()), transform, instance.clone()))
        .id();

    if let Some(mut sel) = world.get_resource_mut::<SelectedEntities>() {
        sel.clear_voxel_region();
        sel.select_single(entity);
    }

    world
        .resource_mut::<VoxelUndoStack>()
        .push_detach_to_entity(
            crate::undo::DetachedEntitySnapshot {
                entity: Some(entity),
                name,
                transform,
                instance,
            },
            world_edits,
        );

    Some((entity, count))
}

/// Bake a dynamic [`VoxelVolumeInstance`] entity back into static [`VoxelWorld`]
/// using inverse-mapping (iterating integer world cells inside the entity's
/// world AABB and sampling the local `CompressedSvo` so rotated/scaled entities
/// bake with zero holes), despawning the entity and recording an atomic undo.
pub fn bake_entity_to_world(
    world: &mut World,
    entity: Entity,
) -> Option<usize> {
    let (name, transform, gtf, instance) = {
        let name = world
            .get::<Name>(entity)
            .map(|n| n.as_str().to_string())
            .unwrap_or_else(|| "Voxel Entity".to_string());
        let transform = *world.get::<Transform>(entity)?;
        let gtf = world
            .get::<GlobalTransform>(entity)
            .copied()
            .unwrap_or_else(|| GlobalTransform::from(transform));
        let instance = world.get::<VoxelVolumeInstance>(entity)?.clone();
        (name, transform, gtf, instance)
    };

    let (wmin, wmax, w2l, side, sampled_cells) = {
        let assets = world.get_resource::<Assets<VoxelVolumeAsset>>()?;
        let asset = assets.get(&instance.asset)?;
        let (wmin, wmax) = asset.world_aabb(&gtf, instance.voxel_scale);
        let w2l = asset.world_to_local_svo_matrix(&gtf, instance.voxel_scale);
        let side = asset.svo_side();

        let vw_max = (1i32 << world.resource::<VoxelWorld>().max_depth) - 1;
        let lo = wmin.floor().as_ivec3().clamp(IVec3::ZERO, IVec3::splat(vw_max));
        let hi = wmax.ceil().as_ivec3().clamp(IVec3::ZERO, IVec3::splat(vw_max));

        let mut sampled = Vec::new();
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let center = Vec3::new(
                        x as f32 + 0.5,
                        y as f32 + 0.5,
                        z as f32 + 0.5,
                    );
                    let p_svo = w2l.transform_point3(center);
                    if p_svo.x < 0.0
                        || p_svo.y < 0.0
                        || p_svo.z < 0.0
                        || p_svo.x >= 1.0
                        || p_svo.y >= 1.0
                        || p_svo.z >= 1.0
                    {
                        continue;
                    }
                    let local_cell = (p_svo * side).floor().as_ivec3();
                    if let Some(mat) = asset.get_local_voxel(local_cell) {
                        sampled.push((IVec3::new(x, y, z), mat));
                    }
                }
            }
        }
        (wmin, wmax, w2l, side, sampled)
    };
    let _ = (wmin, wmax, w2l, side);

    let mut world_edits = Vec::with_capacity(sampled_cells.len());
    {
        let mut vw = world.resource_mut::<VoxelWorld>();
        for (pos, mat) in sampled_cells {
            let before = vw.get_voxel(pos);
            if before != Some(mat) {
                vw.set_voxel(pos, mat);
                world_edits.push(crate::undo::VoxelEdit {
                    pos,
                    before,
                    after: Some(mat),
                });
            }
        }
    }

    let written = world_edits.len();
    if let Ok(ec) = world.get_entity_mut(entity) {
        ec.despawn();
    }
    if let Some(mut sel) = world.get_resource_mut::<SelectedEntities>() {
        sel.clear_entities();
    }

    world
        .resource_mut::<VoxelUndoStack>()
        .push_bake_entity_to_world(
            crate::undo::DetachedEntitySnapshot {
                entity: None,
                name,
                transform,
                instance,
            },
            world_edits,
        );

    Some(written)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_aabb_intersect_hits_and_misses_accurately() {
        let min = Vec3::new(-1.0, -1.0, -1.0);
        let max = Vec3::new(1.0, 1.0, 1.0);

        let hit = ray_aabb_intersect(
            Vec3::new(0.0, 0.0, 10.0),
            Vec3::NEG_Z,
            min,
            max,
            100.0,
        );
        assert_eq!(hit, Some(9.0));

        // Ray pointing away from box should miss.
        let away = ray_aabb_intersect(
            Vec3::new(0.0, 0.0, 10.0),
            Vec3::Z,
            min,
            max,
            100.0,
        );
        assert_eq!(away, None);

        // Ray parallel and outside slab should miss.
        let parallel_miss = ray_aabb_intersect(
            Vec3::new(2.0, 0.0, 10.0),
            Vec3::NEG_Z,
            min,
            max,
            100.0,
        );
        assert_eq!(parallel_miss, None);

        // Hit beyond max_dist should miss.
        let too_far = ray_aabb_intersect(
            Vec3::new(0.0, 0.0, 10.0),
            Vec3::NEG_Z,
            min,
            max,
            5.0,
        );
        assert_eq!(too_far, None);
    }

    #[test]
    fn resolve_pick_prioritizes_nearest_between_entities_and_voxels() {
        let mut world = World::new();
        let e_near = world.spawn_empty().id();
        let e_far = world.spawn_empty().id();

        let ray = Ray3d::new(Vec3::new(0.0, 0.0, 20.0), Dir3::NEG_Z);
        let candidates = vec![
            PickCandidate {
                entity: e_near,
                min: Vec3::new(-1.0, -1.0, 9.0),
                max: Vec3::new(1.0, 1.0, 11.0), // t = 9.0
            },
            PickCandidate {
                entity: e_far,
                min: Vec3::new(-1.0, -1.0, -1.0),
                max: Vec3::new(1.0, 1.0, 1.0), // t = 19.0
            },
        ];

        // Entity at t=9 beats voxel at t=14.
        let res = resolve_pick(
            ray,
            100.0,
            &candidates,
            Some((IVec3::ZERO, Vec3::Z, 14.0)),
        );
        assert_eq!(res, PickResult::Entity {
            entity: e_near,
            t: 9.0,
        });

        // Voxel at t=5 beats entity at t=9.
        let res = resolve_pick(
            ray,
            100.0,
            &candidates,
            Some((IVec3::new(0, 0, 15), Vec3::Z, 5.0)),
        );
        assert_eq!(res, PickResult::Voxel {
            cell: IVec3::new(0, 0, 15),
            normal: Vec3::Z,
            t: 5.0,
        });

        // Tie goes to entity.
        let res = resolve_pick(
            ray,
            100.0,
            &candidates,
            Some((IVec3::new(0, 0, 11), Vec3::Z, 9.0)),
        );
        assert_eq!(res, PickResult::Entity {
            entity: e_near,
            t: 9.0,
        });
    }

    #[test]
    fn clipboard_rotate_y90_and_mirror_math_round_trips() {
        let mat_a = VoxelMaterial::new(200, 10, 10, 16);
        let mat_b = VoxelMaterial::new(10, 200, 10, 16);
        let original = VoxelClipboard {
            size: IVec3::new(3, 2, 2),
            voxels: vec![
                (IVec3::new(0, 0, 0), mat_a),
                (IVec3::new(2, 1, 1), mat_b),
            ],
        };

        let mut rotated = original.clone();
        rotated.rotate_y_90();
        assert_eq!(rotated.size, IVec3::new(2, 2, 3));
        // (0,0,0) -> (sz-1-0, 0, 0) = (1, 0, 0)
        // (2,1,1) -> (sz-1-1, 1, 2) = (0, 1, 2)
        assert_eq!(rotated.voxels[0].0, IVec3::new(1, 0, 0));
        assert_eq!(rotated.voxels[1].0, IVec3::new(0, 1, 2));

        // 3 more rotations restore exact original state.
        rotated.rotate_y_90();
        rotated.rotate_y_90();
        rotated.rotate_y_90();
        assert_eq!(rotated, original);

        // Mirror X twice restores exact original.
        let mut mx = original.clone();
        mx.mirror(MirrorAxis::X);
        assert_eq!(mx.voxels[0].0, IVec3::new(2, 0, 0));
        assert_eq!(mx.voxels[1].0, IVec3::new(0, 1, 1));
        mx.mirror(MirrorAxis::X);
        assert_eq!(mx, original);

        // Mirror Z twice restores exact original.
        let mut mz = original.clone();
        mz.mirror(MirrorAxis::Z);
        assert_eq!(mz.voxels[0].0, IVec3::new(0, 0, 1));
        assert_eq!(mz.voxels[1].0, IVec3::new(2, 1, 0));
        mz.mirror(MirrorAxis::Z);
        assert_eq!(mz, original);
    }

    #[test]
    fn fill_cut_paste_rotate_mirror_all_undo_and_redo_cleanly() {
        let mut svo = VoxelWorld::new(6);
        let mut undo = VoxelUndoStack::default();
        let red = VoxelMaterial::new(220, 40, 40, 16);
        let blue = VoxelMaterial::new(40, 80, 220, 16);

        let min = IVec3::new(10, 10, 10);
        let max = IVec3::new(12, 11, 11); // 3 x 2 x 2 = 12 voxels

        // Fill region
        let filled = fill_voxel_region(&mut svo, &mut undo, min, max, red);
        assert_eq!(filled, 12);
        assert_eq!(svo.get_voxel(min), Some(red));
        assert_eq!(svo.get_voxel(max), Some(red));

        // Undo fill restores empty space
        assert!(undo.undo(&mut svo));
        assert_eq!(svo.get_voxel(min), None);
        assert_eq!(svo.get_voxel(max), None);

        // Redo fill brings voxels back
        assert!(undo.redo(&mut svo));
        assert_eq!(svo.get_voxel(min), Some(red));

        // Place an asymmetric marker voxel and rotate 90° Y
        svo.set_voxel(IVec3::new(10, 10, 10), blue);
        let (rmin, rmax) = rotate_voxel_region_y90(&mut svo, &mut undo, min, max);
        assert_eq!(rmin, IVec3::new(10, 10, 10));
        assert_eq!(rmax, IVec3::new(11, 11, 12));
        // Blue moved from local (0,0,0) -> (1,0,0) = (11,10,10)
        assert_eq!(svo.get_voxel(IVec3::new(11, 10, 10)), Some(blue));
        // Old corner (12,10,10) outside new bounds was cleared
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), None);

        // Undo rotation restores blue at (10,10,10) and red at (12,10,10)
        assert!(undo.undo(&mut svo));
        assert_eq!(svo.get_voxel(IVec3::new(10, 10, 10)), Some(blue));
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), Some(red));

        // Cut and paste at a new origin
        let clip = cut_voxel_region(&mut svo, &mut undo, min, max);
        assert_eq!(clip.voxel_count(), 12);
        assert_eq!(svo.get_voxel(min), None);

        let dst = IVec3::new(20, 10, 10);
        let pasted = clip.paste_into_world(&mut svo, &mut undo, dst, "Paste");
        assert_eq!(pasted, 12);
        assert_eq!(svo.get_voxel(dst), Some(blue));
        assert_eq!(svo.get_voxel(dst + IVec3::new(2, 1, 1)), Some(red));

        // Undo paste clears dst, undo cut restores min..=max
        assert!(undo.undo(&mut svo));
        assert_eq!(svo.get_voxel(dst), None);
        assert!(undo.undo(&mut svo));
        assert_eq!(svo.get_voxel(min), Some(blue));
    }

    #[test]
    fn mirror_voxel_region_is_atomic_undo_stroke() {
        let mut svo = VoxelWorld::new(6);
        let mut undo = VoxelUndoStack::default();
        let mat = VoxelMaterial::new(90, 210, 120, 16);

        let min = IVec3::new(8, 8, 8);
        let max = IVec3::new(10, 8, 8);
        svo.set_voxel(IVec3::new(8, 8, 8), mat);

        mirror_voxel_region(&mut svo, &mut undo, min, max, MirrorAxis::X);
        assert_eq!(svo.get_voxel(IVec3::new(8, 8, 8)), None);
        assert_eq!(svo.get_voxel(IVec3::new(10, 8, 8)), Some(mat));

        assert!(undo.undo(&mut svo));
        assert_eq!(svo.get_voxel(IVec3::new(8, 8, 8)), Some(mat));
        assert_eq!(svo.get_voxel(IVec3::new(10, 8, 8)), None);
    }

    #[test]
    fn move_voxel_region_handles_non_overlapping_overlapping_and_undo() {
        let mut svo = VoxelWorld::new(6);
        let mut undo = VoxelUndoStack::default();
        let red = VoxelMaterial::new(220, 40, 40, 16);
        let blue = VoxelMaterial::new(40, 80, 220, 16);

        // 4-wide strip on X: [10..=13, 10, 10] with distinct endpoints.
        let min = IVec3::new(10, 10, 10);
        let max = IVec3::new(13, 10, 10);
        svo.set_voxel(IVec3::new(10, 10, 10), red);
        svo.set_voxel(IVec3::new(11, 10, 10), red);
        svo.set_voxel(IVec3::new(12, 10, 10), blue);
        svo.set_voxel(IVec3::new(13, 10, 10), blue);

        // Overlapping self-move by +2 on X: [10..=13] -> [12..=15].
        let (nmin, nmax, moved) = move_voxel_region(
            &mut svo,
            &mut undo,
            min,
            max,
            IVec3::new(2, 0, 0),
        );
        assert_eq!(nmin, IVec3::new(12, 10, 10));
        assert_eq!(nmax, IVec3::new(15, 10, 10));
        assert_eq!(moved, 4);
        assert_eq!(svo.get_voxel(IVec3::new(10, 10, 10)), None);
        assert_eq!(svo.get_voxel(IVec3::new(11, 10, 10)), None);
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), Some(red));
        assert_eq!(svo.get_voxel(IVec3::new(13, 10, 10)), Some(red));
        assert_eq!(svo.get_voxel(IVec3::new(14, 10, 10)), Some(blue));
        assert_eq!(svo.get_voxel(IVec3::new(15, 10, 10)), Some(blue));
        assert_eq!(undo.undo_len(), 1);

        // Single undo restores exact original overlapping cells.
        assert!(undo.undo(&mut svo));
        assert_eq!(svo.get_voxel(IVec3::new(10, 10, 10)), Some(red));
        assert_eq!(svo.get_voxel(IVec3::new(11, 10, 10)), Some(red));
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), Some(blue));
        assert_eq!(svo.get_voxel(IVec3::new(13, 10, 10)), Some(blue));
        assert_eq!(svo.get_voxel(IVec3::new(14, 10, 10)), None);
        assert_eq!(svo.get_voxel(IVec3::new(15, 10, 10)), None);

        // Redo re-applies the move cleanly.
        assert!(undo.redo(&mut svo));
        assert_eq!(svo.get_voxel(IVec3::new(10, 10, 10)), None);
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), Some(red));
        assert_eq!(svo.get_voxel(IVec3::new(15, 10, 10)), Some(blue));

        // Non-overlapping move on +Y.
        let (ymin, ymax, moved_y) = move_voxel_region(
            &mut svo,
            &mut undo,
            nmin,
            nmax,
            IVec3::new(0, 5, 0),
        );
        assert_eq!(ymin, IVec3::new(12, 15, 10));
        assert_eq!(ymax, IVec3::new(15, 15, 10));
        assert_eq!(moved_y, 4);
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), None);
        assert_eq!(svo.get_voxel(IVec3::new(12, 15, 10)), Some(red));
    }

    #[test]
    fn live_voxel_move_updates_in_place_restores_obstacles_and_commits_single_undo(
    ) {
        let mut svo = VoxelWorld::new(6);
        let mut undo = VoxelUndoStack::default();
        let red = VoxelMaterial::new(220, 40, 40, 16);
        let blue = VoxelMaterial::new(40, 80, 220, 16);
        let wall = VoxelMaterial::new(140, 140, 140, 24);

        // Source strip at X = 10..=11, obstacle wall at X = 12.
        svo.set_voxel(IVec3::new(10, 10, 10), red);
        svo.set_voxel(IVec3::new(11, 10, 10), blue);
        svo.set_voxel(IVec3::new(12, 10, 10), wall);

        let mut session = LiveVoxelMove::begin(
            &svo,
            IVec3::new(10, 10, 10),
            IVec3::new(11, 10, 10),
        );

        // Step 1: drag +1 (overlapping self AND wall at X = 12).
        assert!(session.update(&mut svo, IVec3::new(1, 0, 0)));
        assert_eq!(svo.get_voxel(IVec3::new(10, 10, 10)), None);
        assert_eq!(svo.get_voxel(IVec3::new(11, 10, 10)), Some(red));
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), Some(blue));

        // Step 2: drag past the wall to +3 — wall at X = 12 must be restored!
        assert!(session.update(&mut svo, IVec3::new(3, 0, 0)));
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), Some(wall));
        assert_eq!(svo.get_voxel(IVec3::new(13, 10, 10)), Some(red));
        assert_eq!(svo.get_voxel(IVec3::new(14, 10, 10)), Some(blue));

        // Step 3: drag back to +1 (overlapping release) and commit.
        assert!(session.update(&mut svo, IVec3::new(1, 0, 0)));
        let (nmin, nmax, count) = session.commit(&svo, &mut undo);
        assert_eq!(nmin, IVec3::new(11, 10, 10));
        assert_eq!(nmax, IVec3::new(12, 10, 10));
        assert_eq!(count, 2);
        assert_eq!(undo.undo_len(), 1);

        // Single undo restores source AND wall at X = 12.
        assert!(undo.undo(&mut svo));
        assert_eq!(svo.get_voxel(IVec3::new(10, 10, 10)), Some(red));
        assert_eq!(svo.get_voxel(IVec3::new(11, 10, 10)), Some(blue));
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), Some(wall));
        assert_eq!(svo.get_voxel(IVec3::new(13, 10, 10)), None);

        // Dragging out and back to zero produces 0 undo strokes.
        let mut cancel_session = LiveVoxelMove::begin(
            &svo,
            IVec3::new(10, 10, 10),
            IVec3::new(11, 10, 10),
        );
        assert!(cancel_session.update(&mut svo, IVec3::new(2, 0, 0)));
        assert!(cancel_session.update(&mut svo, IVec3::ZERO));
        assert_eq!(svo.get_voxel(IVec3::new(10, 10, 10)), Some(red));
        assert_eq!(svo.get_voxel(IVec3::new(11, 10, 10)), Some(blue));
        assert_eq!(svo.get_voxel(IVec3::new(12, 10, 10)), Some(wall));
        let undo_before = undo.undo_len();
        cancel_session.commit(&svo, &mut undo);
        assert_eq!(undo.undo_len(), undo_before);
    }

    #[test]
    fn draw_selection_overlays_emits_entity_region_and_hover_aabbs() {
        let mut app = App::new();
        app.insert_resource(EditorState {
            enabled: true,
            active_tool: EditorTool::BoxSelect,
            ..Default::default()
        });
        app.init_resource::<SelectedEntities>();
        app.insert_resource(VoxelHit {
            hit: Some(crate::core::HitInfo {
                position: Vec3::new(10.5, 10.5, 10.5),
                normal: Vec3::Y,
                cell: IVec3::new(10, 10, 10),
            }),
            ..Default::default()
        });
        app.init_resource::<DiagramDrawBuffer>();
        app.add_systems(Update, draw_selection_overlays);

        let e = app
            .world_mut()
            .spawn((
                Transform::from_xyz(20.0, 30.0, 40.0),
                PickBounds::new(Vec3::splat(2.0)),
            ))
            .id();
        {
            let mut sel = app.world_mut().resource_mut::<SelectedEntities>();
            sel.select_single(e);
            sel.set_voxel_region(IVec3::new(1, 2, 3), IVec3::new(4, 5, 6));
        }

        app.update();

        let buf = app.world().resource::<DiagramDrawBuffer>();
        // Depth-tested: voxel region AABB (24 verts) + hover cell AABB (24 verts) = 48.
        assert_eq!(buf.depth_vertices.len(), 48);
        // X-ray: selected entity AABB (24 verts) + subtle region X-ray AABB (24 verts) = 48.
        assert_eq!(buf.xray_vertices.len(), 48);
    }

    #[test]
    fn pick_prefers_exact_instance_voxel_over_world_behind() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        let red = VoxelMaterial::new(220, 40, 40, 12);

        let mut vw = VoxelWorld::new(4);
        for x in 0..4 {
            for y in 0..4 {
                for z in 0..4 {
                    vw.set_voxel(IVec3::new(x, y, z), red);
                }
            }
        }
        let asset = VoxelVolumeAsset::from_world_region(
            &vw,
            IVec3::ZERO,
            IVec3::splat(3),
        )
        .unwrap();

        let tf = GlobalTransform::from(Transform::from_xyz(0.0, 0.0, 10.0));
        let inst_cands = [InstancePickCandidate {
            entity,
            asset: &asset,
            global_tf: tf,
            voxel_scale: 1.0,
        }];
        let ray = Ray3d::new(Vec3::new(0.0, 2.0, 20.0), Dir3::NEG_Z);
        let res = resolve_pick_with_instances(
            ray,
            100.0,
            &[],
            &inst_cands,
            Some((IVec3::new(0, 2, 0), Vec3::Z, 18.0)),
        );
        assert!(matches!(res, PickResult::Entity { entity: e, t } if e == entity && (t - 8.0).abs() < 1e-3));
    }

    #[test]
    fn pick_passes_through_hollow_instance_aabb() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        let red = VoxelMaterial::new(220, 40, 40, 12);

        // 4x4x1 hollow frame in XY (center 2x2 is empty).
        let mut vw = VoxelWorld::new(4);
        for x in 0..4 {
            for y in 0..4 {
                if x == 0 || x == 3 || y == 0 || y == 3 {
                    vw.set_voxel(IVec3::new(x, y, 0), red);
                }
            }
        }
        let asset = VoxelVolumeAsset::from_world_region(
            &vw,
            IVec3::ZERO,
            IVec3::new(3, 3, 0),
        )
        .unwrap();

        let tf = GlobalTransform::from(Transform::from_xyz(0.0, 0.0, 10.0));
        let inst_cands = [InstancePickCandidate {
            entity,
            asset: &asset,
            global_tf: tf,
            voxel_scale: 1.0,
        }];
        // Aim straight through the hollow hole at (0.0, 2.0, 10.0) -> hits world voxel behind!
        let ray = Ray3d::new(Vec3::new(0.0, 2.0, 20.0), Dir3::NEG_Z);
        let res = resolve_pick_with_instances(
            ray,
            100.0,
            &[],
            &inst_cands,
            Some((IVec3::new(0, 2, 0), Vec3::Z, 18.0)),
        );
        assert!(matches!(res, PickResult::Voxel { cell, .. } if cell == IVec3::new(0, 2, 0)));
    }

    #[test]
    fn detach_and_undo_restores_exact_world_voxels() {
        let mut world = World::new();
        let mut vw = VoxelWorld::new(5);
        let red = VoxelMaterial::new(210, 50, 50, 12);
        for x in 4..8 {
            for y in 2..6 {
                for z in 4..8 {
                    vw.set_voxel(IVec3::new(x, y, z), red);
                }
            }
        }
        world.insert_resource(vw);
        world.init_resource::<Assets<VoxelVolumeAsset>>();
        world.init_resource::<VoxelUndoStack>();
        world.init_resource::<SelectedEntities>();

        let (entity, count) = detach_voxel_region_to_entity(
            &mut world,
            IVec3::new(4, 2, 4),
            IVec3::new(7, 5, 7),
        )
        .expect("detach succeeds");
        assert_eq!(count, 64);
        assert_eq!(
            world.resource::<VoxelWorld>().get_voxel(IVec3::new(5, 3, 5)),
            None
        );
        assert_eq!(
            world.resource::<SelectedEntities>().primary(),
            Some(entity)
        );
        let tf = world.get::<Transform>(entity).unwrap();
        assert_eq!(tf.translation, Vec3::new(6.0, 2.0, 6.0));

        assert!(VoxelUndoStack::undo_exclusive(&mut world));
        assert!(world.get_entity(entity).is_err());
        assert_eq!(
            world.resource::<VoxelWorld>().get_voxel(IVec3::new(5, 3, 5)),
            Some(red)
        );
    }

    #[test]
    fn bake_rotated_entity_has_no_holes_and_undoes_cleanly() {
        let mut world = World::new();
        let mut vw = VoxelWorld::new(6);
        let blue = VoxelMaterial::new(40, 120, 220, 14);
        for x in 0..6 {
            for y in 0..6 {
                for z in 0..6 {
                    vw.set_voxel(IVec3::new(x, y, z), blue);
                }
            }
        }
        let asset = VoxelVolumeAsset::from_world_region(
            &vw,
            IVec3::ZERO,
            IVec3::splat(5),
        )
        .unwrap();

        world.insert_resource(VoxelWorld::new(6));
        let mut assets = Assets::<VoxelVolumeAsset>::default();
        let handle = assets.add(asset);
        world.insert_resource(assets);
        world.init_resource::<VoxelUndoStack>();
        world.init_resource::<SelectedEntities>();

        let tf = Transform::from_xyz(16.0, 8.0, 16.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4));
        let entity = world
            .spawn((
                Name::new("Rotated Crate"),
                tf,
                GlobalTransform::from(tf),
                VoxelVolumeInstance::new(handle.clone()),
            ))
            .id();

        let written = bake_entity_to_world(&mut world, entity).expect("bake");
        assert!(written > 100, "expected solid baked cube, got {written}");
        assert!(world.get_entity(entity).is_err());
        // Interior center must be solid (zero inverse-mapping holes).
        for dx in -1..=1 {
            for dy in 1..=4 {
                for dz in -1..=1 {
                    assert_eq!(
                        world
                            .resource::<VoxelWorld>()
                            .get_voxel(IVec3::new(16 + dx, 8 + dy, 16 + dz)),
                        Some(blue),
                        "hole detected at ({}, {}, {})",
                        16 + dx,
                        8 + dy,
                        16 + dz
                    );
                }
            }
        }

        // Undo removes baked voxels and respawns the entity.
        assert!(VoxelUndoStack::undo_exclusive(&mut world));
        assert_eq!(
            world.resource::<VoxelWorld>().get_voxel(IVec3::new(16, 10, 16)),
            None
        );
        assert!(world.resource::<SelectedEntities>().primary().is_some());
    }
}
