//! Zero-float deterministic lockstep commands and command log.

use serde::{
    Deserialize,
    Serialize,
};
use world_geo::{
    Bam16,
    TerrainEditOp,
    WorldPos,
};

use crate::archetype::RecipeId;
use crate::entity::{
    AvatarStance,
    ControlMode,
    EntityFlags,
    SimEntityId,
};

/// Faction identifier (`0` = neutral/environment, `1+` = player/AI factions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FactionId(pub u16);

/// Data-driven entity archetype identifier (covers both mobile units and stationary structures).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ArchetypeId(pub u32);

/// Built-in R0/P0 + P1 canonical archetype IDs (backed by `p1_archetypes.ron`).
impl ArchetypeId {
    pub const WORKER_UNIT: Self = Self(1);
    pub const PIONEER: Self = Self(1);
    pub const COMMAND_UNIT: Self = Self(2);
    pub const PROTAGONIST: Self = Self(2);

    pub const TIMBER_TREE: Self = Self(10);
    pub const BERRY_BUSH: Self = Self(11);
    pub const STONE_OUTCROP: Self = Self(12);
    pub const IRON_OUTCROP: Self = Self(13);
    pub const FARM_PLOT: Self = Self(14);
    pub const LOOSE_STONE: Self = Self(15);
    pub const FALLEN_BRANCH: Self = Self(16);
    pub const REEDS: Self = Self(17);
    pub const TREE_SAPLING: Self = Self(18);
    pub const TREE_STUMP: Self = Self(19);
    pub const EXHAUSTED_VEIN: Self = Self(20);

    pub const STRUCTURE_STOCKPILE: Self = Self(100);
    pub const STOCKPILE: Self = Self(100);
    pub const STRUCTURE_HOUSE: Self = Self(101);
    pub const SHELTER: Self = Self(101);
    pub const WELL: Self = Self(109);
    pub const CAMPFIRE: Self = Self(110);
    pub const HANDCART: Self = Self(112);
    pub const WORKBENCH: Self = Self(114);

    pub const GROUND_PILE: Self = Self(200);
}

/// Player, AI, or editor command submitted to [`crate::SimWorld`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimCommand {
    /// Order one or more mobile units to move freely to a continuous fixed-point world target.
    MoveUnits {
        entity_ids: Vec<SimEntityId>,
        target: WorldPos,
    },
    /// Place a stationary structure freely or snapped to an optional fixed-point grid size (`1/1024 m`).
    PlaceStructure {
        archetype_id: ArchetypeId,
        pos: WorldPos,
        yaw: Bam16,
        snap_grid_fp: Option<i64>,
    },
    /// Spawn a mobile unit, flora, fauna, ground pile, or stationary structure directly.
    SpawnEntity {
        archetype_id: ArchetypeId,
        pos: WorldPos,
        yaw: Bam16,
        flags: EntityFlags,
        max_speed_units_s: i32,
        radius_units: i32,
    },
    /// Jump the calendar clock (editor scrubber / debug command) using [`Bam16`] time of day.
    SetClock {
        time_of_day_bam: Option<Bam16>,
        day_of_year: Option<u32>,
    },
    /// Direct fixed-point protagonist control input (`ControlMode::Possessed`).
    DirectInput {
        entity_id: SimEntityId,
        move_dir_q15: [i16; 2],
        aim_yaw: Bam16,
        primary_act: bool,
        secondary_act: bool,
    },
    /// Switch an entity's control mode (`Autonomous | DirectSquad | Possessed`).
    SetControlMode {
        entity_id: SimEntityId,
        mode: ControlMode,
    },
    /// Set an entity's autonomous handoff stance when leaving `Possessed` mode.
    SetAvatarStance {
        entity_id: SimEntityId,
        stance: AvatarStance,
    },
    /// Apply a deterministic parametric terrain edit (logged & hashed into `SimWorld::state_hash()`).
    ApplyTerrainEdit(TerrainEditOp),
    /// Place a `P1` construction blueprint (`Blueprint -> UnderConstruction -> Active`).
    PlaceBlueprint {
        archetype_id: ArchetypeId,
        pos: WorldPos,
        yaw: Bam16,
        snap_grid_fp: Option<i64>,
    },
    /// Cancel an active construction site, spilling delivered materials into a `GroundPile`.
    CancelConstruction {
        site_id: SimEntityId,
    },
    /// Queue or execute a hand-craft recipe on a unit (`CraftStoneAxe`, `CraftStonePick`).
    CraftHandRecipe {
        unit_id: SimEntityId,
        recipe_id: RecipeId,
    },
    /// Set the active production recipe on a building (`Campfire`, `Workbench`, `FarmPlot`, `Well`).
    SetBuildingRecipe {
        building_id: SimEntityId,
        recipe_id: RecipeId,
    },
    /// Repair a unit's equipped tool at a workbench (`25%` repair rule).
    RepairTool {
        unit_id: SimEntityId,
        workbench_id: SimEntityId,
    },
    /// Context-sensitive RMB order for one or more units.
    ContextualOrder {
        unit_ids: Vec<SimEntityId>,
        target_entity: Option<SimEntityId>,
        target_pos: WorldPos,
    },
    /// Possessed-mode tap actions (`E` interact, `Q` drop) without breaking `DirectInput` parity.
    PossessedAction {
        entity_id: SimEntityId,
        interact_act: bool,
        drop_act: bool,
    },
}

/// Command stamped with its deterministic execution tick, issuing faction, and tie-break sequence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StampedCommand {
    pub exec_tick: u64,
    pub faction: FactionId,
    pub sequence: u32,
    pub command: SimCommand,
}

/// Ordered log of stamped commands for deterministic lockstep execution and replay.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CommandLog {
    pending: Vec<StampedCommand>,
    next_sequence: u32,
}

impl CommandLog {
    pub fn push(
        &mut self,
        exec_tick: u64,
        faction: FactionId,
        command: SimCommand,
    ) {
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.wrapping_add(1);
        self.pending.push(StampedCommand {
            exec_tick,
            faction,
            sequence,
            command,
        });
    }

    /// Drain all commands scheduled at or before `tick`, sorted deterministically by
    /// `(exec_tick, faction, sequence)`.
    pub fn drain_due(
        &mut self,
        tick: u64,
    ) -> Vec<StampedCommand> {
        let mut due = Vec::new();
        let mut remaining = Vec::with_capacity(self.pending.len());
        for cmd in self.pending.drain(..) {
            if cmd.exec_tick <= tick {
                due.push(cmd);
            } else {
                remaining.push(cmd);
            }
        }
        self.pending = remaining;
        due.sort_by_key(|c| (c.exec_tick, c.faction, c.sequence));
        due
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub fn hash_into(&self, mut mix: impl FnMut(&[u8])) {
        mix(&(self.pending.len() as u32).to_le_bytes());
        mix(&self.next_sequence.to_le_bytes());
        for sc in &self.pending {
            mix(&sc.exec_tick.to_le_bytes());
            mix(&sc.faction.0.to_le_bytes());
            mix(&sc.sequence.to_le_bytes());
            match &sc.command {
                SimCommand::MoveUnits { entity_ids, target } => {
                    mix(&[0]);
                    mix(&(entity_ids.len() as u32).to_le_bytes());
                    for id in entity_ids {
                        mix(&id.index.to_le_bytes());
                        mix(&id.generation.to_le_bytes());
                    }
                    mix(&target.x.to_le_bytes());
                    mix(&target.y.to_le_bytes());
                    mix(&target.z.to_le_bytes());
                }
                SimCommand::PlaceStructure { archetype_id, pos, yaw, snap_grid_fp } => {
                    mix(&[1]);
                    mix(&archetype_id.0.to_le_bytes());
                    mix(&pos.x.to_le_bytes());
                    mix(&pos.y.to_le_bytes());
                    mix(&pos.z.to_le_bytes());
                    mix(&yaw.0.to_le_bytes());
                    if let Some(g) = snap_grid_fp {
                        mix(&[1]);
                        mix(&g.to_le_bytes());
                    } else {
                        mix(&[0]);
                    }
                }
                SimCommand::SpawnEntity { archetype_id, pos, yaw, flags, .. } => {
                    mix(&[2]);
                    mix(&archetype_id.0.to_le_bytes());
                    mix(&pos.x.to_le_bytes());
                    mix(&pos.y.to_le_bytes());
                    mix(&pos.z.to_le_bytes());
                    mix(&yaw.0.to_le_bytes());
                    mix(&flags.0.to_le_bytes());
                }
                SimCommand::SetClock { time_of_day_bam, day_of_year } => {
                    mix(&[3]);
                    mix(&time_of_day_bam.map_or(0, |b| b.0).to_le_bytes());
                    mix(&day_of_year.unwrap_or(0).to_le_bytes());
                }
                SimCommand::DirectInput { entity_id, move_dir_q15, aim_yaw, primary_act, secondary_act } => {
                    mix(&[4]);
                    mix(&entity_id.index.to_le_bytes());
                    mix(&move_dir_q15[0].to_le_bytes());
                    mix(&move_dir_q15[1].to_le_bytes());
                    mix(&aim_yaw.0.to_le_bytes());
                    mix(&[*primary_act as u8, *secondary_act as u8]);
                }
                SimCommand::SetControlMode { entity_id, mode } => {
                    mix(&[5]);
                    mix(&entity_id.index.to_le_bytes());
                    mix(&[*mode as u8]);
                }
                SimCommand::SetAvatarStance { entity_id, stance } => {
                    mix(&[6]);
                    mix(&entity_id.index.to_le_bytes());
                    mix(&[*stance as u8]);
                }
                SimCommand::ApplyTerrainEdit(_) => {
                    mix(&[7]);
                }
                SimCommand::PlaceBlueprint { archetype_id, pos, yaw, .. } => {
                    mix(&[8]);
                    mix(&archetype_id.0.to_le_bytes());
                    mix(&pos.x.to_le_bytes());
                    mix(&pos.y.to_le_bytes());
                    mix(&pos.z.to_le_bytes());
                    mix(&yaw.0.to_le_bytes());
                }
                SimCommand::CancelConstruction { site_id } => {
                    mix(&[9]);
                    mix(&site_id.index.to_le_bytes());
                    mix(&site_id.generation.to_le_bytes());
                }
                SimCommand::CraftHandRecipe { unit_id, recipe_id } => {
                    mix(&[10]);
                    mix(&unit_id.index.to_le_bytes());
                    mix(&recipe_id.0.to_le_bytes());
                }
                SimCommand::SetBuildingRecipe { building_id, recipe_id } => {
                    mix(&[11]);
                    mix(&building_id.index.to_le_bytes());
                    mix(&recipe_id.0.to_le_bytes());
                }
                SimCommand::RepairTool { unit_id, workbench_id } => {
                    mix(&[12]);
                    mix(&unit_id.index.to_le_bytes());
                    mix(&workbench_id.index.to_le_bytes());
                }
                SimCommand::ContextualOrder { unit_ids, target_entity, target_pos } => {
                    mix(&[13]);
                    mix(&(unit_ids.len() as u32).to_le_bytes());
                    for id in unit_ids {
                        mix(&id.index.to_le_bytes());
                    }
                    mix(&target_entity.map_or(u32::MAX, |e| e.index).to_le_bytes());
                    mix(&target_pos.x.to_le_bytes());
                    mix(&target_pos.z.to_le_bytes());
                }
                SimCommand::PossessedAction { entity_id, interact_act, drop_act } => {
                    mix(&[14]);
                    mix(&entity_id.index.to_le_bytes());
                    mix(&[*interact_act as u8, *drop_act as u8]);
                }
            }
        }
    }
}
