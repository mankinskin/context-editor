//! Incremental Undo/Redo command history for [`VoxelWorld`] edits.
//!
//! Each stroke records only the touched voxel coordinates and their `before` /
//! `after` [`VoxelMaterial`] values so undoing or redoing marks only those
//! voxels dirty for incremental GPU upload.

use bevy::prelude::*;
use kernel_introspect::SelectedEntities;
use voxel_svo::svo::{
    VoxelMaterial,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
};

/// A single voxel mutation within a stroke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoxelEdit {
    pub pos: IVec3,
    pub before: Option<VoxelMaterial>,
    pub after: Option<VoxelMaterial>,
}

/// A grouped sequence of voxel mutations (e.g. one continuous brush drag).
#[derive(Clone, Debug)]
pub struct VoxelStroke {
    pub label: String,
    pub edits: Vec<VoxelEdit>,
}

/// Snapshot of a [`VoxelVolumeInstance`] entity used for atomic Detach/Bake undo.
#[derive(Clone, Debug)]
pub struct DetachedEntitySnapshot {
    pub entity: Option<Entity>,
    pub name: String,
    pub transform: Transform,
    pub instance: VoxelVolumeInstance,
}

/// Unified undo/redo entry covering static [`VoxelWorld`] strokes, CoW
/// [`VoxelVolumeInstance`] local edits, and atomic Detach/Bake conversions.
#[derive(Clone, Debug)]
pub enum UndoEntry {
    WorldStroke(VoxelStroke),
    EntityVoxelEdit {
        label: String,
        entity: Entity,
        prev_handle: Handle<VoxelVolumeAsset>,
        new_handle: Handle<VoxelVolumeAsset>,
        edits: Vec<VoxelEdit>,
    },
    DetachToEntity {
        snapshot: DetachedEntitySnapshot,
        world_edits: Vec<VoxelEdit>,
    },
    BakeEntityToWorld {
        snapshot: DetachedEntitySnapshot,
        world_edits: Vec<VoxelEdit>,
    },
}

/// Bevy resource holding bounded undo and redo stacks for [`VoxelWorld`] and
/// [`VoxelVolumeInstance`] operations.
#[derive(Resource)]
pub struct VoxelUndoStack {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
    active: Option<VoxelStroke>,
    max_history: usize,
}

impl Default for VoxelUndoStack {
    fn default() -> Self {
        Self::new(64)
    }
}

impl VoxelUndoStack {
    pub fn new(max_history: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            active: None,
            max_history: max_history.max(1),
        }
    }

    fn push_entry(&mut self, entry: UndoEntry) {
        self.redo.clear();
        self.undo.push(entry);
        if self.undo.len() > self.max_history {
            self.undo.remove(0);
        }
    }

    /// Start accumulating edits for a new stroke. If a stroke is already open,
    /// commits it first.
    pub fn begin_stroke(
        &mut self,
        label: impl Into<String>,
    ) {
        if self.active.is_some() {
            self.commit_stroke();
        }
        self.active = Some(VoxelStroke {
            label: label.into(),
            edits: Vec::new(),
        });
    }

    /// Apply `after` at `pos` on `world` and record the diff in the active
    /// stroke (no-op if the voxel already has `after`).
    pub fn apply_and_record(
        &mut self,
        world: &mut VoxelWorld,
        pos: IVec3,
        after: Option<VoxelMaterial>,
    ) {
        let before = world.get_voxel(pos);
        if before == after {
            return;
        }
        match after {
            Some(mat) => world.set_voxel(pos, mat),
            None => world.remove_voxel(pos),
        }
        if let Some(stroke) = self.active.as_mut() {
            stroke.edits.push(VoxelEdit { pos, before, after });
        }
    }

    /// Finish the active stroke and push it onto the undo stack if non-empty.
    pub fn commit_stroke(&mut self) {
        let Some(stroke) = self.active.take() else {
            return;
        };
        if stroke.edits.is_empty() {
            return;
        }
        self.push_entry(UndoEntry::WorldStroke(stroke));
    }

    /// Push a pre-built stroke onto the undo stack if non-empty.
    pub fn push_stroke(
        &mut self,
        stroke: VoxelStroke,
    ) {
        self.commit_stroke();
        if stroke.edits.is_empty() {
            return;
        }
        self.push_entry(UndoEntry::WorldStroke(stroke));
    }

    /// Push a CoW local edit on a [`VoxelVolumeInstance`] onto the undo stack.
    pub fn push_entity_voxel_edit(
        &mut self,
        label: impl Into<String>,
        entity: Entity,
        prev_handle: Handle<VoxelVolumeAsset>,
        new_handle: Handle<VoxelVolumeAsset>,
        edits: Vec<VoxelEdit>,
    ) {
        self.commit_stroke();
        if edits.is_empty() && prev_handle.id() == new_handle.id() {
            return;
        }
        self.push_entry(UndoEntry::EntityVoxelEdit {
            label: label.into(),
            entity,
            prev_handle,
            new_handle,
            edits,
        });
    }

    /// Push an atomic Detach Selection → Voxel Entity action onto the undo stack.
    pub fn push_detach_to_entity(
        &mut self,
        snapshot: DetachedEntitySnapshot,
        world_edits: Vec<VoxelEdit>,
    ) {
        self.commit_stroke();
        self.push_entry(UndoEntry::DetachToEntity {
            snapshot,
            world_edits,
        });
    }

    /// Push an atomic Bake Entity → World SVO action onto the undo stack.
    pub fn push_bake_entity_to_world(
        &mut self,
        snapshot: DetachedEntitySnapshot,
        world_edits: Vec<VoxelEdit>,
    ) {
        self.commit_stroke();
        self.push_entry(UndoEntry::BakeEntityToWorld {
            snapshot,
            world_edits,
        });
    }

    pub fn has_active_stroke(&self) -> bool {
        self.active.is_some()
    }

    /// Undo the most recent world stroke, returning `true` if undone.
    ///
    /// For entries that also mutate [`VoxelVolumeInstance`] assets or spawn/
    /// despawn entities, prefer [`Self::undo_full`] or [`Self::undo_exclusive`].
    pub fn undo(
        &mut self,
        world: &mut VoxelWorld,
    ) -> bool {
        self.commit_stroke();
        let Some(entry) = self.undo.pop() else {
            return false;
        };
        match entry {
            UndoEntry::WorldStroke(stroke) => {
                for edit in stroke.edits.iter().rev() {
                    match edit.before {
                        Some(mat) => world.set_voxel(edit.pos, mat),
                        None => world.remove_voxel(edit.pos),
                    }
                }
                self.redo.push(UndoEntry::WorldStroke(stroke));
                true
            },
            other => {
                self.undo.push(other);
                false
            },
        }
    }

    /// Redo the most recently undone world stroke, returning `true` if re-applied.
    pub fn redo(
        &mut self,
        world: &mut VoxelWorld,
    ) -> bool {
        let Some(entry) = self.redo.pop() else {
            return false;
        };
        match entry {
            UndoEntry::WorldStroke(stroke) => {
                for edit in &stroke.edits {
                    match edit.after {
                        Some(mat) => world.set_voxel(edit.pos, mat),
                        None => world.remove_voxel(edit.pos),
                    }
                }
                self.undo.push(UndoEntry::WorldStroke(stroke));
                true
            },
            other => {
                self.redo.push(other);
                false
            },
        }
    }

    /// Undo the most recent entry (WorldStroke, EntityVoxelEdit, Detach, or Bake).
    pub fn undo_full(
        &mut self,
        world: &mut VoxelWorld,
        assets: Option<&mut Assets<VoxelVolumeAsset>>,
        commands: &mut Commands,
        instances: &mut Query<&mut VoxelVolumeInstance>,
        mut selected: Option<&mut SelectedEntities>,
    ) -> bool {
        self.commit_stroke();
        let Some(mut entry) = self.undo.pop() else {
            return false;
        };
        match &mut entry {
            UndoEntry::WorldStroke(stroke) => {
                for edit in stroke.edits.iter().rev() {
                    match edit.before {
                        Some(mat) => world.set_voxel(edit.pos, mat),
                        None => world.remove_voxel(edit.pos),
                    }
                }
            },
            UndoEntry::EntityVoxelEdit {
                entity,
                prev_handle,
                new_handle,
                edits,
                ..
            } => {
                let forked = prev_handle.id() != new_handle.id();
                if let Ok(mut inst) = instances.get_mut(*entity) {
                    if forked {
                        inst.asset = prev_handle.clone();
                    } else if let Some(assets) = assets {
                        if let Some(asset) = assets.get_mut(&inst.asset) {
                            let revert = edits
                                .iter()
                                .rev()
                                .map(|e| (e.pos, e.before));
                            asset.apply_local_edits(revert);
                        }
                    }
                }
            },
            UndoEntry::DetachToEntity {
                snapshot,
                world_edits,
            } => {
                if let Some(e) = snapshot.entity.take() {
                    commands.entity(e).despawn();
                    if let Some(sel) = selected.as_deref_mut() {
                        sel.clear_entities();
                    }
                }
                for edit in world_edits.iter().rev() {
                    match edit.before {
                        Some(mat) => world.set_voxel(edit.pos, mat),
                        None => world.remove_voxel(edit.pos),
                    }
                }
            },
            UndoEntry::BakeEntityToWorld {
                snapshot,
                world_edits,
            } => {
                for edit in world_edits.iter().rev() {
                    match edit.before {
                        Some(mat) => world.set_voxel(edit.pos, mat),
                        None => world.remove_voxel(edit.pos),
                    }
                }
                let e = commands
                    .spawn((
                        Name::new(snapshot.name.clone()),
                        snapshot.transform,
                        snapshot.instance.clone(),
                    ))
                    .id();
                snapshot.entity = Some(e);
                if let Some(sel) = selected.as_deref_mut() {
                    sel.select_single(e);
                }
            },
        }
        self.redo.push(entry);
        true
    }

    /// Redo the most recently undone entry (WorldStroke, EntityVoxelEdit, Detach, or Bake).
    pub fn redo_full(
        &mut self,
        world: &mut VoxelWorld,
        assets: Option<&mut Assets<VoxelVolumeAsset>>,
        commands: &mut Commands,
        instances: &mut Query<&mut VoxelVolumeInstance>,
        mut selected: Option<&mut SelectedEntities>,
    ) -> bool {
        let Some(mut entry) = self.redo.pop() else {
            return false;
        };
        match &mut entry {
            UndoEntry::WorldStroke(stroke) => {
                for edit in &stroke.edits {
                    match edit.after {
                        Some(mat) => world.set_voxel(edit.pos, mat),
                        None => world.remove_voxel(edit.pos),
                    }
                }
            },
            UndoEntry::EntityVoxelEdit {
                entity,
                prev_handle,
                new_handle,
                edits,
                ..
            } => {
                let forked = prev_handle.id() != new_handle.id();
                if let Ok(mut inst) = instances.get_mut(*entity) {
                    if forked {
                        inst.asset = new_handle.clone();
                    } else if let Some(assets) = assets {
                        if let Some(asset) = assets.get_mut(&inst.asset) {
                            let reapply =
                                edits.iter().map(|e| (e.pos, e.after));
                            asset.apply_local_edits(reapply);
                        }
                    }
                }
            },
            UndoEntry::DetachToEntity {
                snapshot,
                world_edits,
            } => {
                for edit in world_edits.iter() {
                    match edit.after {
                        Some(mat) => world.set_voxel(edit.pos, mat),
                        None => world.remove_voxel(edit.pos),
                    }
                }
                let e = commands
                    .spawn((
                        Name::new(snapshot.name.clone()),
                        snapshot.transform,
                        snapshot.instance.clone(),
                    ))
                    .id();
                snapshot.entity = Some(e);
                if let Some(sel) = selected.as_deref_mut() {
                    sel.select_single(e);
                }
            },
            UndoEntry::BakeEntityToWorld {
                snapshot,
                world_edits,
            } => {
                if let Some(e) = snapshot.entity.take() {
                    commands.entity(e).despawn();
                    if let Some(sel) = selected.as_deref_mut() {
                        sel.clear_entities();
                    }
                }
                for edit in world_edits.iter() {
                    match edit.after {
                        Some(mat) => world.set_voxel(edit.pos, mat),
                        None => world.remove_voxel(edit.pos),
                    }
                }
            },
        }
        self.undo.push(entry);
        true
    }

    /// Exclusive-world undo helper for HUD/command-palette dispatchers.
    pub fn undo_exclusive(world: &mut World) -> bool {
        let mut entry = {
            let mut stack = world.resource_mut::<VoxelUndoStack>();
            stack.commit_stroke();
            let Some(e) = stack.undo.pop() else {
                return false;
            };
            e
        };
        match &mut entry {
            UndoEntry::WorldStroke(stroke) => {
                let mut vw = world.resource_mut::<VoxelWorld>();
                for edit in stroke.edits.iter().rev() {
                    match edit.before {
                        Some(mat) => vw.set_voxel(edit.pos, mat),
                        None => vw.remove_voxel(edit.pos),
                    }
                }
            },
            UndoEntry::EntityVoxelEdit {
                entity,
                prev_handle,
                new_handle,
                edits,
                ..
            } => {
                let forked = prev_handle.id() != new_handle.id();
                if forked {
                    if let Some(mut inst) =
                        world.get_mut::<VoxelVolumeInstance>(*entity)
                    {
                        inst.asset = prev_handle.clone();
                    }
                } else {
                    let handle = world
                        .get::<VoxelVolumeInstance>(*entity)
                        .map(|i| i.asset.clone());
                    if let (Some(h), Some(mut assets)) = (
                        handle,
                        world.get_resource_mut::<Assets<VoxelVolumeAsset>>(),
                    ) {
                        if let Some(asset) = assets.get_mut(&h) {
                            let revert = edits
                                .iter()
                                .rev()
                                .map(|e| (e.pos, e.before));
                            asset.apply_local_edits(revert);
                        }
                    }
                }
            },
            UndoEntry::DetachToEntity {
                snapshot,
                world_edits,
            } => {
                if let Some(e) = snapshot.entity.take() {
                    if let Ok(ec) = world.get_entity_mut(e) {
                        ec.despawn();
                    }
                    if let Some(mut sel) =
                        world.get_resource_mut::<SelectedEntities>()
                    {
                        sel.clear_entities();
                    }
                }
                let mut vw = world.resource_mut::<VoxelWorld>();
                for edit in world_edits.iter().rev() {
                    match edit.before {
                        Some(mat) => vw.set_voxel(edit.pos, mat),
                        None => vw.remove_voxel(edit.pos),
                    }
                }
            },
            UndoEntry::BakeEntityToWorld {
                snapshot,
                world_edits,
            } => {
                {
                    let mut vw = world.resource_mut::<VoxelWorld>();
                    for edit in world_edits.iter().rev() {
                        match edit.before {
                            Some(mat) => vw.set_voxel(edit.pos, mat),
                            None => vw.remove_voxel(edit.pos),
                        }
                    }
                }
                let e = world
                    .spawn((
                        Name::new(snapshot.name.clone()),
                        snapshot.transform,
                        snapshot.instance.clone(),
                    ))
                    .id();
                snapshot.entity = Some(e);
                if let Some(mut sel) =
                    world.get_resource_mut::<SelectedEntities>()
                {
                    sel.select_single(e);
                }
            },
        }
        world.resource_mut::<VoxelUndoStack>().redo.push(entry);
        true
    }

    /// Exclusive-world redo helper for HUD/command-palette dispatchers.
    pub fn redo_exclusive(world: &mut World) -> bool {
        let mut entry = {
            let mut stack = world.resource_mut::<VoxelUndoStack>();
            let Some(e) = stack.redo.pop() else {
                return false;
            };
            e
        };
        match &mut entry {
            UndoEntry::WorldStroke(stroke) => {
                let mut vw = world.resource_mut::<VoxelWorld>();
                for edit in &stroke.edits {
                    match edit.after {
                        Some(mat) => vw.set_voxel(edit.pos, mat),
                        None => vw.remove_voxel(edit.pos),
                    }
                }
            },
            UndoEntry::EntityVoxelEdit {
                entity,
                prev_handle,
                new_handle,
                edits,
                ..
            } => {
                let forked = prev_handle.id() != new_handle.id();
                if forked {
                    if let Some(mut inst) =
                        world.get_mut::<VoxelVolumeInstance>(*entity)
                    {
                        inst.asset = new_handle.clone();
                    }
                } else {
                    let handle = world
                        .get::<VoxelVolumeInstance>(*entity)
                        .map(|i| i.asset.clone());
                    if let (Some(h), Some(mut assets)) = (
                        handle,
                        world.get_resource_mut::<Assets<VoxelVolumeAsset>>(),
                    ) {
                        if let Some(asset) = assets.get_mut(&h) {
                            let reapply =
                                edits.iter().map(|e| (e.pos, e.after));
                            asset.apply_local_edits(reapply);
                        }
                    }
                }
            },
            UndoEntry::DetachToEntity {
                snapshot,
                world_edits,
            } => {
                {
                    let mut vw = world.resource_mut::<VoxelWorld>();
                    for edit in world_edits.iter() {
                        match edit.after {
                            Some(mat) => vw.set_voxel(edit.pos, mat),
                            None => vw.remove_voxel(edit.pos),
                        }
                    }
                }
                let e = world
                    .spawn((
                        Name::new(snapshot.name.clone()),
                        snapshot.transform,
                        snapshot.instance.clone(),
                    ))
                    .id();
                snapshot.entity = Some(e);
                if let Some(mut sel) =
                    world.get_resource_mut::<SelectedEntities>()
                {
                    sel.select_single(e);
                }
            },
            UndoEntry::BakeEntityToWorld {
                snapshot,
                world_edits,
            } => {
                if let Some(e) = snapshot.entity.take() {
                    if let Ok(ec) = world.get_entity_mut(e) {
                        ec.despawn();
                    }
                    if let Some(mut sel) =
                        world.get_resource_mut::<SelectedEntities>()
                    {
                        sel.clear_entities();
                    }
                }
                let mut vw = world.resource_mut::<VoxelWorld>();
                for edit in world_edits.iter() {
                    match edit.after {
                        Some(mat) => vw.set_voxel(edit.pos, mat),
                        None => vw.remove_voxel(edit.pos),
                    }
                }
            },
        }
        world.resource_mut::<VoxelUndoStack>().undo.push(entry);
        true
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.active = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_restore_exact_voxels() {
        let mut world = VoxelWorld::new(6);
        let stone = VoxelMaterial::new(120, 120, 120, 1);
        let gold = VoxelMaterial::new(240, 200, 60, 2);
        let p0 = IVec3::new(4, 4, 4);
        let p1 = IVec3::new(5, 4, 4);
        world.set_voxel(p0, stone);

        let mut stack = VoxelUndoStack::new(16);
        stack.begin_stroke("Paint");
        stack.apply_and_record(&mut world, p0, Some(gold));
        stack.apply_and_record(&mut world, p1, Some(gold));
        stack.commit_stroke();

        assert_eq!(world.get_voxel(p0), Some(gold));
        assert_eq!(world.get_voxel(p1), Some(gold));
        assert_eq!(stack.undo_len(), 1);
        assert_eq!(stack.redo_len(), 0);

        assert!(stack.undo(&mut world));
        assert_eq!(world.get_voxel(p0), Some(stone));
        assert_eq!(world.get_voxel(p1), None);
        assert_eq!(stack.undo_len(), 0);
        assert_eq!(stack.redo_len(), 1);

        assert!(stack.redo(&mut world));
        assert_eq!(world.get_voxel(p0), Some(gold));
        assert_eq!(world.get_voxel(p1), Some(gold));
    }

    #[test]
    fn new_edit_clears_redo_and_respects_max_history() {
        let mut world = VoxelWorld::new(6);
        let mat = VoxelMaterial::new(10, 20, 30, 1);
        let mut stack = VoxelUndoStack::new(2);

        for i in 0..3 {
            stack.begin_stroke(format!("s{i}"));
            stack.apply_and_record(&mut world, IVec3::new(i, 0, 0), Some(mat));
            stack.commit_stroke();
        }
        assert_eq!(stack.undo_len(), 2);

        assert!(stack.undo(&mut world));
        assert_eq!(stack.redo_len(), 1);

        stack.begin_stroke("branch");
        stack.apply_and_record(&mut world, IVec3::new(9, 0, 0), Some(mat));
        stack.commit_stroke();
        assert_eq!(stack.redo_len(), 0);
    }
}
