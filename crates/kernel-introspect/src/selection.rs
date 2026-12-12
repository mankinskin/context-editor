//! Unified entity and voxel-region selection state (`SelectedEntities`).

use bevy::prelude::*;

/// Shared selection resource tracking primary/multi selected Bevy entities
/// and an optional normalized `(min, max)` voxel region in `IVec3` coordinates.
#[derive(Resource, Default, Clone, Debug, PartialEq, Eq)]
pub struct SelectedEntities {
    pub entities: Vec<Entity>,
    pub voxel_region: Option<(IVec3, IVec3)>,
}

impl SelectedEntities {
    /// Primary selected entity (the first element in `entities`), if any.
    pub fn primary(&self) -> Option<Entity> {
        self.entities.first().copied()
    }

    /// Replace entity selection with a single entity.
    pub fn select_single(
        &mut self,
        entity: Entity,
    ) {
        self.entities.clear();
        self.entities.push(entity);
    }

    /// Add `entity` if absent, or remove it if already selected (Shift-click).
    pub fn toggle_entity(
        &mut self,
        entity: Entity,
    ) {
        if let Some(pos) = self.entities.iter().position(|&e| e == entity) {
            self.entities.remove(pos);
        } else {
            self.entities.push(entity);
        }
    }

    /// Set the active voxel selection region, normalizing `(min, max)`.
    pub fn set_voxel_region(
        &mut self,
        a: IVec3,
        b: IVec3,
    ) {
        self.voxel_region = Some((a.min(b), a.max(b)));
    }

    /// Clear entity selection only.
    pub fn clear_entities(&mut self) {
        self.entities.clear();
    }

    /// Clear voxel region selection only.
    pub fn clear_voxel_region(&mut self) {
        self.voxel_region = None;
    }

    /// Clear both entity and voxel region selections.
    pub fn clear_all(&mut self) {
        self.entities.clear();
        self.voxel_region = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manages_single_multi_and_normalized_voxel_region() {
        let mut world = World::new();
        let e1 = world.spawn_empty().id();
        let e2 = world.spawn_empty().id();

        let mut sel = SelectedEntities::default();
        sel.select_single(e1);
        assert_eq!(sel.primary(), Some(e1));

        sel.toggle_entity(e2);
        assert_eq!(sel.entities, vec![e1, e2]);

        sel.toggle_entity(e1);
        assert_eq!(sel.entities, vec![e2]);

        sel.set_voxel_region(IVec3::new(5, 2, -1), IVec3::new(1, 8, -4));
        assert_eq!(
            sel.voxel_region,
            Some((IVec3::new(1, 2, -4), IVec3::new(5, 8, -1)))
        );

        sel.clear_all();
        assert!(sel.entities.is_empty());
        assert!(sel.voxel_region.is_none());
    }
}
