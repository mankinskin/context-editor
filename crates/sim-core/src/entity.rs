//! Zero-float SoA entity storage for unified mobile units, flora, fauna,
//! ground piles, and stationary structures.

use serde::{
    Deserialize,
    Serialize,
};
use world_geo::fixed_math::FIXED_SCALE;
use world_geo::{
    Bam16,
    SectorId,
    WorldPos,
    WorldVel,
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

/// Logical ownership of an entity or ground pile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OwnerId {
    #[default]
    None,
    Faction(FactionId),
    Entity(SimEntityId),
}

/// Bitflags describing an entity's physical/behavioral class.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntityFlags(pub u32);

impl EntityFlags {
    pub const NONE: Self = Self(0);
    pub const STATIONARY: Self = Self(1 << 0);
    pub const MOBILE: Self = Self(1 << 1);
    pub const FAUNA: Self = Self(1 << 2);
    pub const FLORA: Self = Self(1 << 3);
    pub const STRUCTURE: Self = Self(1 << 4);
    pub const GROUND_PILE: Self = Self(1 << 5);

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub const fn is_stationary(self) -> bool {
        self.contains(Self::STATIONARY)
    }
}

/// Control spectrum for sentient/commandable entities (`Autonomous | DirectSquad | Possessed`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum ControlMode {
    #[default]
    Autonomous = 0,
    DirectSquad = 1,
    Possessed = 2,
}

/// Unified lifecycle state for entities (`Blueprint -> UnderConstruction -> Active -> Exhausted -> Destroyed`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum EntityLifecycle {
    Blueprint = 0,
    UnderConstruction = 1,
    #[default]
    Active = 2,
    Exhausted = 3,
    Destroyed = 4,
}

/// Behavioral stance honored when an entity switches out of `Possessed` mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum AvatarStance {
    #[default]
    SelfCareAndLocalLead = 0,
    HoldAndGuard = 1,
    FollowActiveOrder = 2,
}

/// Fixed-point direct protagonist input state (`Possessed` mode).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DirectInputState {
    pub move_dir_q15: [i16; 2],
    pub aim_yaw: Bam16,
    pub primary_act: bool,
    pub secondary_act: bool,
    #[serde(default)]
    pub interact_act: bool,
    #[serde(default)]
    pub drop_act: bool,
}

/// Parameters for spawning an entity into [`EntityTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitySpawnSpec {
    pub archetype_id: ArchetypeId,
    pub faction: FactionId,
    pub owner: OwnerId,
    pub flags: EntityFlags,
    pub pos: WorldPos,
    pub yaw: Bam16,
    pub max_speed_units_s: i32,
    pub radius_units: i32,
    pub sector_id: SectorId,
    pub control_mode: ControlMode,
    pub avatar_stance: AvatarStance,
}

/// Snap horizontal `(x, z)` coordinates to `grid_size_fp` (`1/1024 m`) when `grid_size_fp > 0`.
#[inline]
pub const fn snap_to_grid(pos: WorldPos, grid_size_fp: Option<i64>) -> WorldPos {
    match grid_size_fp {
        Some(g) if g > 0 => {
            let half = g / 2;
            let sx = if pos.x >= 0 {
                ((pos.x + half) / g) * g
            } else {
                ((pos.x - half) / g) * g
            };
            let sz = if pos.z >= 0 {
                ((pos.z + half) / g) * g
            } else {
                ((pos.z - half) / g) * g
            };
            WorldPos::new(sx, pos.y, sz)
        }
        _ => pos,
    }
}

/// Cache-friendly Structure-of-Arrays entity table (zero `f32` columns).
///
/// Iteration over `0..self.capacity_len()` is always in deterministic index order,
/// skipping inactive slots via `alive[i]`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EntityTable {
    pub alive: Vec<bool>,
    pub generations: Vec<u32>,
    pub archetype_ids: Vec<ArchetypeId>,
    pub factions: Vec<FactionId>,
    pub owners: Vec<OwnerId>,
    pub flags: Vec<EntityFlags>,
    pub positions: Vec<WorldPos>,
    pub velocities: Vec<WorldVel>,
    pub yaws: Vec<Bam16>,
    pub move_targets: Vec<Option<WorldPos>>,
    pub max_speeds_units_s: Vec<i32>,
    pub radii_units: Vec<i32>,
    pub sector_ids: Vec<SectorId>,
    pub lifecycles: Vec<EntityLifecycle>,
    pub control_modes: Vec<ControlMode>,
    pub avatar_stances: Vec<AvatarStance>,
    pub direct_inputs: Vec<Option<DirectInputState>>,
    free_list: Vec<u32>,
    active_count: usize,
}

impl EntityTable {
    pub fn spawn(&mut self, spec: EntitySpawnSpec) -> SimEntityId {
        let min_radius = (FIXED_SCALE / 10) as i32; // ~0.1 m
        let radius = if spec.radius_units > min_radius {
            spec.radius_units
        } else {
            min_radius
        };
        let max_speed = if spec.flags.is_stationary() || spec.max_speed_units_s < 0 {
            0
        } else {
            spec.max_speed_units_s
        };

        if let Some(slot) = self.free_list.pop() {
            let i = slot as usize;
            let gen = self.generations[i].wrapping_add(1);
            self.alive[i] = true;
            self.generations[i] = gen;
            self.archetype_ids[i] = spec.archetype_id;
            self.factions[i] = spec.faction;
            self.owners[i] = spec.owner;
            self.flags[i] = spec.flags;
            self.positions[i] = spec.pos;
            self.velocities[i] = WorldVel::ZERO;
            self.yaws[i] = spec.yaw;
            self.move_targets[i] = None;
            self.max_speeds_units_s[i] = max_speed;
            self.radii_units[i] = radius;
            self.sector_ids[i] = spec.sector_id;
            self.lifecycles[i] = EntityLifecycle::Active;
            self.control_modes[i] = spec.control_mode;
            self.avatar_stances[i] = spec.avatar_stance;
            self.direct_inputs[i] = None;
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
            self.owners.push(spec.owner);
            self.flags.push(spec.flags);
            self.positions.push(spec.pos);
            self.velocities.push(WorldVel::ZERO);
            self.yaws.push(spec.yaw);
            self.move_targets.push(None);
            self.max_speeds_units_s.push(max_speed);
            self.radii_units.push(radius);
            self.sector_ids.push(spec.sector_id);
            self.lifecycles.push(EntityLifecycle::Active);
            self.control_modes.push(spec.control_mode);
            self.avatar_stances.push(spec.avatar_stance);
            self.direct_inputs.push(None);
            self.active_count += 1;
            SimEntityId {
                index,
                generation: 0,
            }
        }
    }

    pub fn despawn(&mut self, id: SimEntityId) -> bool {
        let Some(i) = self.slot_of(id) else {
            return false;
        };
        self.alive[i] = false;
        self.move_targets[i] = None;
        self.velocities[i] = WorldVel::ZERO;
        self.direct_inputs[i] = None;
        self.free_list.push(id.index);
        self.active_count = self.active_count.saturating_sub(1);
        true
    }

    #[inline]
    pub fn slot_of(&self, id: SimEntityId) -> Option<usize> {
        let i = id.index as usize;
        if i < self.alive.len() && self.alive[i] && self.generations[i] == id.generation {
            Some(i)
        } else {
            None
        }
    }

    #[inline]
    pub fn id_at(&self, slot: usize) -> Option<SimEntityId> {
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
