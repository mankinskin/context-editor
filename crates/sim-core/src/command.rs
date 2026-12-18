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

use crate::{
    archetype::RecipeId,
    entity::{
        AvatarStance,
        ControlMode,
        EntityFlags,
        SimEntityId,
    },
};

/// Faction identifier (`0` = neutral/environment, `1+` = player/AI factions).
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
pub struct FactionId(pub u16);

/// Data-driven entity archetype identifier (covers both mobile units and stationary structures).
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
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
    CancelConstruction { site_id: SimEntityId },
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

    pub fn pending_commands(&self) -> &[StampedCommand] {
        &self.pending
    }

    pub fn hash_into(
        &self,
        mut mix: impl FnMut(&[u8]),
    ) {
        fn mix_id(
            mix: &mut impl FnMut(&[u8]),
            id: SimEntityId,
        ) {
            mix(&id.index.to_le_bytes());
            mix(&id.generation.to_le_bytes());
        }
        fn mix_pos(
            mix: &mut impl FnMut(&[u8]),
            p: WorldPos,
        ) {
            mix(&p.x.to_le_bytes());
            mix(&p.y.to_le_bytes());
            mix(&p.z.to_le_bytes());
        }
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
                    for &id in entity_ids {
                        mix_id(&mut mix, id);
                    }
                    mix_pos(&mut mix, *target);
                },
                SimCommand::PlaceStructure {
                    archetype_id,
                    pos,
                    yaw,
                    snap_grid_fp,
                } => {
                    mix(&[1]);
                    mix(&archetype_id.0.to_le_bytes());
                    mix_pos(&mut mix, *pos);
                    mix(&yaw.0.to_le_bytes());
                    if let Some(g) = snap_grid_fp {
                        mix(&[1]);
                        mix(&g.to_le_bytes());
                    } else {
                        mix(&[0]);
                    }
                },
                SimCommand::SpawnEntity {
                    archetype_id,
                    pos,
                    yaw,
                    flags,
                    max_speed_units_s,
                    radius_units,
                } => {
                    mix(&[2]);
                    mix(&archetype_id.0.to_le_bytes());
                    mix_pos(&mut mix, *pos);
                    mix(&yaw.0.to_le_bytes());
                    mix(&flags.0.to_le_bytes());
                    mix(&max_speed_units_s.to_le_bytes());
                    mix(&radius_units.to_le_bytes());
                },
                SimCommand::SetClock {
                    time_of_day_bam,
                    day_of_year,
                } => {
                    mix(&[3]);
                    if let Some(b) = time_of_day_bam {
                        mix(&[1]);
                        mix(&b.0.to_le_bytes());
                    } else {
                        mix(&[0]);
                    }
                    if let Some(d) = day_of_year {
                        mix(&[1]);
                        mix(&d.to_le_bytes());
                    } else {
                        mix(&[0]);
                    }
                },
                SimCommand::DirectInput {
                    entity_id,
                    move_dir_q15,
                    aim_yaw,
                    primary_act,
                    secondary_act,
                } => {
                    mix(&[4]);
                    mix_id(&mut mix, *entity_id);
                    mix(&move_dir_q15[0].to_le_bytes());
                    mix(&move_dir_q15[1].to_le_bytes());
                    mix(&aim_yaw.0.to_le_bytes());
                    mix(&[*primary_act as u8, *secondary_act as u8]);
                },
                SimCommand::SetControlMode { entity_id, mode } => {
                    mix(&[5]);
                    mix_id(&mut mix, *entity_id);
                    mix(&[*mode as u8]);
                },
                SimCommand::SetAvatarStance { entity_id, stance } => {
                    mix(&[6]);
                    mix_id(&mut mix, *entity_id);
                    mix(&[*stance as u8]);
                },
                SimCommand::ApplyTerrainEdit(op) => {
                    mix(&[7]);
                    match *op {
                        TerrainEditOp::SphereCarve { center, radius_fp } => {
                            mix(&[0]);
                            mix_pos(&mut mix, center);
                            mix(&radius_fp.to_le_bytes());
                        },
                        TerrainEditOp::CraterImpact {
                            center,
                            radius_fp,
                            depth_fp,
                            rim_height_fp,
                        } => {
                            mix(&[1]);
                            mix_pos(&mut mix, center);
                            mix(&radius_fp.to_le_bytes());
                            mix(&depth_fp.to_le_bytes());
                            mix(&rim_height_fp.to_le_bytes());
                        },
                        TerrainEditOp::FlattenPad {
                            center,
                            half_extents_fp,
                            target_y,
                            yaw,
                        } => {
                            mix(&[2]);
                            mix_pos(&mut mix, center);
                            mix(&half_extents_fp[0].to_le_bytes());
                            mix(&half_extents_fp[1].to_le_bytes());
                            mix(&target_y.to_le_bytes());
                            mix(&yaw.0.to_le_bytes());
                        },
                        TerrainEditOp::VoxelDelta { pos, material_id } => {
                            mix(&[3]);
                            mix_pos(&mut mix, pos);
                            mix(&material_id.to_le_bytes());
                        },
                    }
                },
                SimCommand::PlaceBlueprint {
                    archetype_id,
                    pos,
                    yaw,
                    snap_grid_fp,
                } => {
                    mix(&[8]);
                    mix(&archetype_id.0.to_le_bytes());
                    mix_pos(&mut mix, *pos);
                    mix(&yaw.0.to_le_bytes());
                    if let Some(g) = snap_grid_fp {
                        mix(&[1]);
                        mix(&g.to_le_bytes());
                    } else {
                        mix(&[0]);
                    }
                },
                SimCommand::CancelConstruction { site_id } => {
                    mix(&[9]);
                    mix_id(&mut mix, *site_id);
                },
                SimCommand::CraftHandRecipe { unit_id, recipe_id } => {
                    mix(&[10]);
                    mix_id(&mut mix, *unit_id);
                    mix(&recipe_id.0.to_le_bytes());
                },
                SimCommand::SetBuildingRecipe {
                    building_id,
                    recipe_id,
                } => {
                    mix(&[11]);
                    mix_id(&mut mix, *building_id);
                    mix(&recipe_id.0.to_le_bytes());
                },
                SimCommand::RepairTool {
                    unit_id,
                    workbench_id,
                } => {
                    mix(&[12]);
                    mix_id(&mut mix, *unit_id);
                    mix_id(&mut mix, *workbench_id);
                },
                SimCommand::ContextualOrder {
                    unit_ids,
                    target_entity,
                    target_pos,
                } => {
                    mix(&[13]);
                    mix(&(unit_ids.len() as u32).to_le_bytes());
                    for &id in unit_ids {
                        mix_id(&mut mix, id);
                    }
                    if let Some(tid) = target_entity {
                        mix(&[1]);
                        mix_id(&mut mix, *tid);
                    } else {
                        mix(&[0]);
                    }
                    mix_pos(&mut mix, *target_pos);
                },
                SimCommand::PossessedAction {
                    entity_id,
                    interact_act,
                    drop_act,
                } => {
                    mix(&[14]);
                    mix_id(&mut mix, *entity_id);
                    mix(&[*interact_act as u8, *drop_act as u8]);
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash_log(log: &CommandLog) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        log.hash_into(|bytes| {
            for &b in bytes {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        });
        h
    }

    #[test]
    fn p1_7_command_log_hash_payload_sensitivity() {
        let mut baseline = Vec::new();
        let eid_a = SimEntityId {
            index: 1,
            generation: 0,
        };
        let eid_b = SimEntityId {
            index: 1,
            generation: 1,
        };
        let pos_a = WorldPos::new(1024, 512, -2048);

        let pairs: Vec<(&str, SimCommand, SimCommand)> = vec![
            (
                "MoveUnits target_y",
                SimCommand::MoveUnits {
                    entity_ids: vec![eid_a],
                    target: pos_a,
                },
                SimCommand::MoveUnits {
                    entity_ids: vec![eid_a],
                    target: WorldPos::new(1024, 513, -2048),
                },
            ),
            (
                "PlaceStructure yaw",
                SimCommand::PlaceStructure {
                    archetype_id: ArchetypeId::STOCKPILE,
                    pos: pos_a,
                    yaw: Bam16(0),
                    snap_grid_fp: None,
                },
                SimCommand::PlaceStructure {
                    archetype_id: ArchetypeId::STOCKPILE,
                    pos: pos_a,
                    yaw: Bam16(1),
                    snap_grid_fp: None,
                },
            ),
            (
                "SpawnEntity speed",
                SimCommand::SpawnEntity {
                    archetype_id: ArchetypeId::PIONEER,
                    pos: pos_a,
                    yaw: Bam16(0),
                    flags: EntityFlags::MOBILE,
                    max_speed_units_s: 4000,
                    radius_units: 450,
                },
                SimCommand::SpawnEntity {
                    archetype_id: ArchetypeId::PIONEER,
                    pos: pos_a,
                    yaw: Bam16(0),
                    flags: EntityFlags::MOBILE,
                    max_speed_units_s: 4001,
                    radius_units: 450,
                },
            ),
            (
                "SpawnEntity radius",
                SimCommand::SpawnEntity {
                    archetype_id: ArchetypeId::PIONEER,
                    pos: pos_a,
                    yaw: Bam16(0),
                    flags: EntityFlags::MOBILE,
                    max_speed_units_s: 4000,
                    radius_units: 450,
                },
                SimCommand::SpawnEntity {
                    archetype_id: ArchetypeId::PIONEER,
                    pos: pos_a,
                    yaw: Bam16(0),
                    flags: EntityFlags::MOBILE,
                    max_speed_units_s: 4000,
                    radius_units: 451,
                },
            ),
            (
                "SetClock Option discriminant None vs Some(0)",
                SimCommand::SetClock {
                    time_of_day_bam: None,
                    day_of_year: None,
                },
                SimCommand::SetClock {
                    time_of_day_bam: Some(Bam16(0)),
                    day_of_year: None,
                },
            ),
            (
                "DirectInput generation",
                SimCommand::DirectInput {
                    entity_id: eid_a,
                    move_dir_q15: [0, 0],
                    aim_yaw: Bam16(0),
                    primary_act: false,
                    secondary_act: false,
                },
                SimCommand::DirectInput {
                    entity_id: eid_b,
                    move_dir_q15: [0, 0],
                    aim_yaw: Bam16(0),
                    primary_act: false,
                    secondary_act: false,
                },
            ),
            (
                "SetControlMode generation",
                SimCommand::SetControlMode {
                    entity_id: eid_a,
                    mode: ControlMode::Autonomous,
                },
                SimCommand::SetControlMode {
                    entity_id: eid_b,
                    mode: ControlMode::Autonomous,
                },
            ),
            (
                "SetAvatarStance generation",
                SimCommand::SetAvatarStance {
                    entity_id: eid_a,
                    stance: AvatarStance::HoldAndGuard,
                },
                SimCommand::SetAvatarStance {
                    entity_id: eid_b,
                    stance: AvatarStance::HoldAndGuard,
                },
            ),
            (
                "ApplyTerrainEdit payload",
                SimCommand::ApplyTerrainEdit(TerrainEditOp::CraterImpact {
                    center: pos_a,
                    radius_fp: 4096,
                    depth_fp: 2048,
                    rim_height_fp: 512,
                }),
                SimCommand::ApplyTerrainEdit(TerrainEditOp::CraterImpact {
                    center: pos_a,
                    radius_fp: 4096,
                    depth_fp: 2049,
                    rim_height_fp: 512,
                }),
            ),
            (
                "PlaceBlueprint snap_grid_fp Option",
                SimCommand::PlaceBlueprint {
                    archetype_id: ArchetypeId::WELL,
                    pos: pos_a,
                    yaw: Bam16(0),
                    snap_grid_fp: None,
                },
                SimCommand::PlaceBlueprint {
                    archetype_id: ArchetypeId::WELL,
                    pos: pos_a,
                    yaw: Bam16(0),
                    snap_grid_fp: Some(0),
                },
            ),
            (
                "CancelConstruction generation",
                SimCommand::CancelConstruction { site_id: eid_a },
                SimCommand::CancelConstruction { site_id: eid_b },
            ),
            (
                "CraftHandRecipe generation",
                SimCommand::CraftHandRecipe {
                    unit_id: eid_a,
                    recipe_id: RecipeId::CRAFT_STONE_AXE,
                },
                SimCommand::CraftHandRecipe {
                    unit_id: eid_b,
                    recipe_id: RecipeId::CRAFT_STONE_AXE,
                },
            ),
            (
                "SetBuildingRecipe generation",
                SimCommand::SetBuildingRecipe {
                    building_id: eid_a,
                    recipe_id: RecipeId::COOK_BERRIES_RATIONS,
                },
                SimCommand::SetBuildingRecipe {
                    building_id: eid_b,
                    recipe_id: RecipeId::COOK_BERRIES_RATIONS,
                },
            ),
            (
                "RepairTool workbench generation",
                SimCommand::RepairTool {
                    unit_id: eid_a,
                    workbench_id: eid_a,
                },
                SimCommand::RepairTool {
                    unit_id: eid_a,
                    workbench_id: eid_b,
                },
            ),
            (
                "ContextualOrder target_pos.y",
                SimCommand::ContextualOrder {
                    unit_ids: vec![eid_a],
                    target_entity: Some(eid_a),
                    target_pos: pos_a,
                },
                SimCommand::ContextualOrder {
                    unit_ids: vec![eid_a],
                    target_entity: Some(eid_a),
                    target_pos: WorldPos::new(1024, 513, -2048),
                },
            ),
            (
                "ContextualOrder target_entity generation",
                SimCommand::ContextualOrder {
                    unit_ids: vec![eid_a],
                    target_entity: Some(eid_a),
                    target_pos: pos_a,
                },
                SimCommand::ContextualOrder {
                    unit_ids: vec![eid_a],
                    target_entity: Some(eid_b),
                    target_pos: pos_a,
                },
            ),
            (
                "PossessedAction generation",
                SimCommand::PossessedAction {
                    entity_id: eid_a,
                    interact_act: true,
                    drop_act: false,
                },
                SimCommand::PossessedAction {
                    entity_id: eid_b,
                    interact_act: true,
                    drop_act: false,
                },
            ),
        ];

        for (label, cmd_a, cmd_b) in pairs {
            let mut log_a = CommandLog::default();
            let mut log_b = CommandLog::default();
            log_a.push(10, FactionId(1), cmd_a);
            log_b.push(10, FactionId(1), cmd_b);
            assert_eq!(log_a.pending_commands().len(), 1);
            let ha = hash_log(&log_a);
            let hb = hash_log(&log_b);
            assert_ne!(ha, hb, "hash must differ for {label}");
            baseline.push((label, ha));
        }
    }
}
