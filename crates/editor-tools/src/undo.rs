//! Incremental Undo/Redo command history for [`VoxelWorld`] edits.
//!
//! Each stroke records only the touched voxel coordinates and their `before` /
//! `after` [`VoxelMaterial`] values so undoing or redoing marks only those
//! voxels dirty for incremental GPU upload.

use bevy::prelude::*;
use voxel_svo::svo::{
    VoxelMaterial,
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

/// Bevy resource holding bounded undo and redo stacks for [`VoxelWorld`].
#[derive(Resource)]
pub struct VoxelUndoStack {
    undo: Vec<VoxelStroke>,
    redo: Vec<VoxelStroke>,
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
        self.redo.clear();
        self.undo.push(stroke);
        if self.undo.len() > self.max_history {
            self.undo.remove(0);
        }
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
        self.redo.clear();
        self.undo.push(stroke);
        if self.undo.len() > self.max_history {
            self.undo.remove(0);
        }
    }

    pub fn has_active_stroke(&self) -> bool {
        self.active.is_some()
    }

    /// Undo the most recent stroke, returning `true` if a stroke was undone.
    pub fn undo(
        &mut self,
        world: &mut VoxelWorld,
    ) -> bool {
        self.commit_stroke();
        let Some(stroke) = self.undo.pop() else {
            return false;
        };
        for edit in stroke.edits.iter().rev() {
            match edit.before {
                Some(mat) => world.set_voxel(edit.pos, mat),
                None => world.remove_voxel(edit.pos),
            }
        }
        self.redo.push(stroke);
        true
    }

    /// Redo the most recently undone stroke, returning `true` if re-applied.
    pub fn redo(
        &mut self,
        world: &mut VoxelWorld,
    ) -> bool {
        let Some(stroke) = self.redo.pop() else {
            return false;
        };
        for edit in &stroke.edits {
            match edit.after {
                Some(mat) => world.set_voxel(edit.pos, mat),
                None => world.remove_voxel(edit.pos),
            }
        }
        self.undo.push(stroke);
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
