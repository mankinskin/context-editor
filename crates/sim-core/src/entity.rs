//! SoA entity storage for unified mobile units and stationary structures.

use glam::Vec3;
use serde::{
    Deserialize,
    Serialize,
};

use crate::command::{
    ArchetypeId,
    FactionId,
};

/// Generational entity handle with deterministic ordering by `(index, generation)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SimEntityId {
    pub index: u32,
    pub generation: u32,
}

/// Parameters for spawning an entity into [`EntityTable`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntitySpawnSpec {
    pub archetype_id: ArchetypeId,
    pub faction: FactionId,
    pub pos: Vec3,
    pub yaw: f32,
    pub is_stationary: bool,
    pub max_speed: f32,
    pub radius: f32,
}

/// Snap horizontal `(x, z)` coordinates to `grid_size` meters when `grid_size > 0`.
pub fn snap_to_grid(
    pos: Vec3,
    grid_size: Option<f32>,
) -> Vec3 {
    match grid_size {
        Some(g) if g.is_finite() && g > 0.0 => {
            Vec3::new((pos.x / g).round() * g, pos.y, (pos.z / g).round() * g)
        }
        _ => pos,
    }
}

/// Cache-friendly Structure-of-Arrays entity table.
///
/// Iteration over `0..self.len()` is always in deterministic index order,
/// skipping inactive slots via `alive[i]`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EntityTable {
    pub alive: Vec<bool>,
    pub generations: Vec<u32>,
    pub archetype_ids: Vec<ArchetypeId>,
    pub factions: Vec<FactionId>,
    pub positions: Vec<Vec3>,
    pub velocities: Vec<Vec3>,
    pub yaws: Vec<f32>,
    pub move_targets: Vec<Option<Vec3>>,
    pub max_speeds: Vec<f32>,
    pub radii: Vec<f32>,
    pub is_stationary: Vec<bool>,
    free_list: Vec<u32>,
    active_count: usize,
}

impl EntityTable {
    pub fn spawn(
        &mut self,
        spec: EntitySpawnSpec,
    ) -> SimEntityId {
        if let Some(slot) = self.free_list.pop() {
            let i = slot as usize;
            let gen = self.generations[i].wrapping_add(1);
            self.alive[i] = true;
            self.generations[i] = gen;
            self.archetype_ids[i] = spec.archetype_id;
            self.factions[i] = spec.faction;
            self.positions[i] = spec.pos;
            self.velocities[i] = Vec3::ZERO;
            self.yaws[i] = spec.yaw;
            self.move_targets[i] = None;
            self.max_speeds[i] = if spec.is_stationary {
                0.0
            } else {
                spec.max_speed.max(0.0)
            };
            self.radii[i] = spec.radius.max(0.1);
            self.is_stationary[i] = spec.is_stationary;
            self.active_count += 1;
            SimEntityId {
                index: slot,
                generation: gen,
            }
        } else {
            let index = self.alive.len() as u32;
            self.alive.push(true);
            self.generations.push(0);
            self.archetype_ids.push(spec.archetype_id);
            self.factions.push(spec.faction);
            self.positions.push(spec.pos);
            self.velocities.push(Vec3::ZERO);
            self.yaws.push(spec.yaw);
            self.move_targets.push(None);
            self.max_speeds.push(if spec.is_stationary {
                0.0
            } else {
                spec.max_speed.max(0.0)
            });
            self.radii.push(spec.radius.max(0.1));
            self.is_stationary.push(spec.is_stationary);
            self.active_count += 1;
            SimEntityId {
                index,
                generation: 0,
            }
        }
    }

    pub fn despawn(
        &mut self,
        id: SimEntityId,
    ) -> bool {
        let Some(i) = self.slot_of(id) else {
            return false;
        };
        self.alive[i] = false;
        self.move_targets[i] = None;
        self.velocities[i] = Vec3::ZERO;
        self.free_list.push(id.index);
        self.active_count = self.active_count.saturating_sub(1);
        true
    }

    #[inline]
    pub fn slot_of(
        &self,
        id: SimEntityId,
    ) -> Option<usize> {
        let i = id.index as usize;
        if i < self.alive.len() && self.alive[i] && self.generations[i] == id.generation {
            Some(i)
        } else {
            None
        }
    }

    #[inline]
    pub fn id_at(
        &self,
        slot: usize,
    ) -> Option<SimEntityId> {
        if slot < self.alive.len() && self.alive[slot] {
            Some(SimEntityId {
                index: slot as u32,
                generation: self.generations[slot],
            })
        } else {
            None
        }
    }

    #[inline]
    pub fn capacity_len(&self) -> usize {
        self.alive.len()
    }

    #[inline]
    pub fn active_count(&self) -> usize {
        self.active_count
    }

    pub fn iter_active_ids(&self) -> impl Iterator<Item = SimEntityId> + '_ {
        (0..self.alive.len()).filter_map(move |i| self.id_at(i))
    }
}
