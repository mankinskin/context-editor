//! Editor blueprint library & undoable extract / stamp commands.

use bevy::prelude::*;
use voxel_svo::svo::{
    AssetBlueprint,
    BlueprintSocket,
    VoxelWorld,
};

use crate::undo::VoxelUndoStack;

/// In-memory library of reusable `.svo` [`AssetBlueprint`]s available to the
/// Asset Browser and `CommandPalette`.
#[derive(Resource, Default)]
pub struct BlueprintLibrary {
    pub items: Vec<AssetBlueprint>,
    pub selected_id: Option<String>,
    next_seq: u32,
}

impl BlueprintLibrary {
    pub fn insert(
        &mut self,
        bp: AssetBlueprint,
    ) {
        let id = bp.id.clone();
        if let Some(existing) = self.items.iter_mut().find(|b| b.id == id) {
            *existing = bp;
        } else {
            self.items.push(bp);
        }
        self.selected_id = Some(id);
    }

    pub fn get(
        &self,
        id: &str,
    ) -> Option<&AssetBlueprint> {
        self.items.iter().find(|b| b.id == id)
    }

    pub fn selected(&self) -> Option<&AssetBlueprint> {
        let id = self.selected_id.as_deref()?;
        self.get(id)
    }

    pub fn remove(
        &mut self,
        id: &str,
    ) -> bool {
        let before = self.items.len();
        self.items.retain(|b| b.id != id);
        if self.selected_id.as_deref() == Some(id) {
            self.selected_id = self.items.first().map(|b| b.id.clone());
        }
        self.items.len() != before
    }

    /// Generate a unique sequential `(id, name)` pair for newly extracted
    /// blueprints.
    pub fn next_generated_identity(&mut self) -> (String, String) {
        self.next_seq += 1;
        (
            format!("blueprint-{}", self.next_seq),
            format!("Blueprint #{}", self.next_seq),
        )
    }
}

/// Extract an [`AssetBlueprint`] from the inclusive `[min, max]` region of
/// `world`.
pub fn extract_blueprint_from_region(
    world: &VoxelWorld,
    min: IVec3,
    max: IVec3,
    id: impl Into<String>,
    name: impl Into<String>,
    tags: Vec<String>,
    sockets: Vec<BlueprintSocket>,
) -> Option<AssetBlueprint> {
    AssetBlueprint::from_world_region(world, min, max, id, name, tags, sockets)
}

/// Stamp `blueprint` into `world` starting at `origin` as a single undoable
/// stroke on `undo`. Returns the number of voxels written.
pub fn stamp_blueprint_into_world(
    world: &mut VoxelWorld,
    undo: &mut VoxelUndoStack,
    blueprint: &AssetBlueprint,
    origin: IVec3,
) -> usize {
    let voxels = blueprint.collect_voxels();
    if voxels.is_empty() {
        return 0;
    }
    undo.begin_stroke(format!("Stamp {}", blueprint.name));
    for (offset, mat) in &voxels {
        undo.apply_and_record(world, origin + *offset, Some(*mat));
    }
    undo.commit_stroke();
    voxels.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_svo::svo::VoxelMaterial;

    #[test]
    fn extract_and_stamp_blueprint_undoes_and_redoes_cleanly() {
        let mut svo = VoxelWorld::new(6);
        let mut undo = VoxelUndoStack::default();
        let mat = VoxelMaterial::new(180, 120, 60, 18);

        let src = IVec3::new(10, 10, 10);
        for x in 0..3 {
            for y in 0..2 {
                svo.set_voxel(src + IVec3::new(x, y, 0), mat);
            }
        }

        let bp = extract_blueprint_from_region(
            &svo,
            src,
            src + IVec3::new(2, 1, 0),
            "wall-seg",
            "Wall Segment",
            vec!["structure".into()],
            vec![],
        )
        .expect("blueprint extracted");

        let dst = IVec3::new(25, 10, 10);
        let stamped = stamp_blueprint_into_world(&mut svo, &mut undo, &bp, dst);
        assert_eq!(stamped, 6);
        assert_eq!(svo.get_voxel(dst), Some(mat));
        assert_eq!(svo.get_voxel(dst + IVec3::new(2, 1, 0)), Some(mat));
        assert_eq!(undo.undo_len(), 1);

        assert!(undo.undo(&mut svo));
        assert_eq!(svo.get_voxel(dst), None);
        assert_eq!(svo.get_voxel(dst + IVec3::new(2, 1, 0)), None);

        assert!(undo.redo(&mut svo));
        assert_eq!(svo.get_voxel(dst), Some(mat));
    }
}
