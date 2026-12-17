//! Canonical `P0` & `P1` deterministic lockstep parity fixtures (`P0.6a`, `P1.2`).
//!
//! Provides shared, zero-float, theme-agnostic scenario builders and headless runners
//! used by Native `x86_64` verification, `p0_lockstep_hash` CLI, and Browser WASM
//! `apps/econ-rts`.

use world_geo::fixed_math::FIXED_SCALE;
use world_geo::{
    Bam16,
    GeologyConfig,
    ProceduralGeology,
    SubstrateKind,
    TerrainEditLog,
    TerrainEditOp,
    WorldPos,
};

use crate::{
    archetype::{
        ItemKind,
        RecipeId,
    },
    command::{
        ArchetypeId,
        FactionId,
        SimCommand,
    },
    economy::DepositEcologyState,
    entity::{
        AvatarStance,
        ControlMode,
        EntityFlags,
        EntitySpawnSpec,
        OwnerId,
        SimEntityId,
    },
    terrain_query::{
        GeologyTerrainQuery,
        TerrainQuery,
    },
    world::{
        SimConfig,
        SimWorld,
    },
};

/// Canonical seed for the `P0` upland river valley lockstep parity fixture.
pub const P0_LOCKSTEP_SEED: u64 = 0x5030_4C4F_434B_5354;

/// Target tick for the canonical `P0` lockstep parity trace (`180` ticks = 9.0s @ 20 Hz).
pub const P0_LOCKSTEP_TARGET_TICK: u64 = 180;

const PROTAGONIST_ID: SimEntityId = SimEntityId {
    index: 0,
    generation: 0,
};
const WORKER_1_ID: SimEntityId = SimEntityId {
    index: 1,
    generation: 0,
};
const WORKER_2_ID: SimEntityId = SimEntityId {
    index: 2,
    generation: 0,
};
const WORKER_3_ID: SimEntityId = SimEntityId {
    index: 3,
    generation: 0,
};

fn find_walkable_pos(terrain: &dyn TerrainQuery, start_x_m: i64, start_z_m: i64) -> WorldPos {
    let radius = (FIXED_SCALE as i32) / 2;
    for ring in 0..=32i64 {
        for dz in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dz.abs() != ring {
                    continue;
                }
                let candidate =
                    WorldPos::from_whole_meters(start_x_m + dx * 2, 0, start_z_m + dz * 2);
                if let Some(sample) = terrain.sample_surface(candidate) {
                    if sample.water_depth() == 0 && terrain.is_walkable(candidate, radius) {
                        return WorldPos::new(candidate.x, sample.ground_y, candidate.z);
                    }
                }
            }
        }
    }
    WorldPos::from_whole_meters(start_x_m, 0, start_z_m)
}

fn find_buildable_pos(terrain: &dyn TerrainQuery, start_x_m: i64, start_z_m: i64) -> WorldPos {
    let half_extents = WorldPos::from_whole_meters(1, 1, 1);
    for ring in 0..=32i64 {
        for dz in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dz.abs() != ring {
                    continue;
                }
                let candidate =
                    WorldPos::from_whole_meters(start_x_m + dx * 2, 0, start_z_m + dz * 2);
                if let Some(sample) = terrain.sample_surface(candidate) {
                    let pos = WorldPos::new(candidate.x, sample.ground_y, candidate.z);
                    if sample.water_depth() == 0 && terrain.can_place_footprint(pos, half_extents)
                    {
                        return pos;
                    }
                }
            }
        }
    }
    find_walkable_pos(terrain, start_x_m, start_z_m)
}

/// Construct a fresh [`SimWorld`] at `tick = 0` over the canonical `P0` upland river
/// valley [`ProceduralGeology`] (`P0_LOCKSTEP_SEED`) with a pre-scheduled deterministic
/// multi-stage [`CommandLog`](crate::CommandLog) across ticks `0..=160`.
pub fn build_p0_lockstep_world() -> (SimWorld, GeologyConfig) {
    let geology_cfg = GeologyConfig {
        world_seed: P0_LOCKSTEP_SEED,
        ..GeologyConfig::default()
    };
    let geology = ProceduralGeology::new(geology_cfg);
    let empty_edits = TerrainEditLog::new();
    let terrain = GeologyTerrainQuery::new(&geology, &empty_edits);

    let mut world = SimWorld::new(P0_LOCKSTEP_SEED, SimConfig::default());
    world.p0_compat_mode = true;

    let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
    let prot_pos = find_walkable_pos(&terrain, river_x_m - 8, 0);
    let w1_pos = find_walkable_pos(&terrain, river_x_m + 8, 2);
    let w2_pos = find_walkable_pos(&terrain, river_x_m + 10, 2);
    let w3_pos = find_walkable_pos(&terrain, river_x_m + 10, -2);

    let rally_pos = find_walkable_pos(&terrain, river_x_m + 14, 6);
    let flank_pos = find_walkable_pos(&terrain, river_x_m - 12, 8);
    let stockpile_pos = find_buildable_pos(&terrain, river_x_m - 10, -8);
    let house_pos = find_buildable_pos(&terrain, river_x_m + 12, -8);
    let crater_pos = find_walkable_pos(&terrain, river_x_m + 12, 8);
    let pad_pos = find_walkable_pos(&terrain, river_x_m - 14, -10);

    let faction = FactionId(1);

    // Stage 1 (tick 0): Spawn protagonist + 3 workers on walkable valley ground.
    world.enqueue_command(
        0,
        faction,
        SimCommand::SpawnEntity {
            archetype_id: ArchetypeId::COMMAND_UNIT,
            pos: prot_pos,
            yaw: Bam16::ZERO,
            flags: EntityFlags::MOBILE,
            max_speed_units_s: 6 * FIXED_SCALE as i32,
            radius_units: (FIXED_SCALE as i32) / 2,
        },
    );
    for wpos in [w1_pos, w2_pos, w3_pos] {
        world.enqueue_command(
            0,
            faction,
            SimCommand::SpawnEntity {
                archetype_id: ArchetypeId::WORKER_UNIT,
                pos: wpos,
                yaw: Bam16::ZERO,
                flags: EntityFlags::MOBILE,
                max_speed_units_s: (9 * FIXED_SCALE as i32) / 2,
                radius_units: (45 * FIXED_SCALE as i32) / 100,
            },
        );
    }

    // Stage 2 (ticks 5..=25): DirectSquad MoveUnits across valley & SpatialHashGrid separation.
    for id in [WORKER_1_ID, WORKER_2_ID, WORKER_3_ID] {
        world.enqueue_command(
            5,
            faction,
            SimCommand::SetControlMode {
                entity_id: id,
                mode: ControlMode::DirectSquad,
            },
        );
    }
    world.enqueue_command(
        5,
        faction,
        SimCommand::MoveUnits {
            entity_ids: vec![WORKER_1_ID, WORKER_2_ID, WORKER_3_ID],
            target: rally_pos,
        },
    );
    world.enqueue_command(
        25,
        faction,
        SimCommand::MoveUnits {
            entity_ids: vec![WORKER_2_ID, WORKER_3_ID],
            target: flank_pos,
        },
    );

    // Stage 3 (ticks 35..=50): PlaceStructure (Stockpile grid-snapped, House free-placed).
    world.enqueue_command(
        35,
        faction,
        SimCommand::PlaceStructure {
            archetype_id: ArchetypeId::STRUCTURE_STOCKPILE,
            pos: stockpile_pos,
            yaw: Bam16::ZERO,
            snap_grid_fp: Some(FIXED_SCALE),
        },
    );
    world.enqueue_command(
        50,
        faction,
        SimCommand::PlaceStructure {
            archetype_id: ArchetypeId::STRUCTURE_HOUSE,
            pos: house_pos,
            yaw: Bam16(16_384),
            snap_grid_fp: None,
        },
    );

    // Stage 4 (ticks 65..=95): Possessed protagonist DirectInput movement & aiming.
    world.enqueue_command(
        65,
        faction,
        SimCommand::SetControlMode {
            entity_id: PROTAGONIST_ID,
            mode: ControlMode::Possessed,
        },
    );
    for tick in 66..=80 {
        world.enqueue_command(
            tick,
            faction,
            SimCommand::DirectInput {
                entity_id: PROTAGONIST_ID,
                move_dir_q15: [23_170, 23_170],
                aim_yaw: Bam16(8_192),
                primary_act: tick == 70,
                secondary_act: false,
            },
        );
    }
    for tick in 81..=95 {
        world.enqueue_command(
            tick,
            faction,
            SimCommand::DirectInput {
                entity_id: PROTAGONIST_ID,
                move_dir_q15: [-23_170, 23_170],
                aim_yaw: Bam16(24_576),
                primary_act: false,
                secondary_act: tick == 85,
            },
        );
    }

    // Stage 5 (ticks 100..=110): Handoff back to Autonomous + SelfCareAndLocalLead stance.
    world.enqueue_command(
        100,
        faction,
        SimCommand::SetAvatarStance {
            entity_id: PROTAGONIST_ID,
            stance: AvatarStance::SelfCareAndLocalLead,
        },
    );
    world.enqueue_command(
        100,
        faction,
        SimCommand::SetControlMode {
            entity_id: PROTAGONIST_ID,
            mode: ControlMode::Autonomous,
        },
    );
    world.enqueue_command(
        110,
        faction,
        SimCommand::MoveUnits {
            entity_ids: vec![PROTAGONIST_ID],
            target: rally_pos,
        },
    );

    // Stage 6 (ticks 125..=160): Parametric terrain edits (CraterImpact + FlattenPad) + final move.
    world.enqueue_command(
        125,
        faction,
        SimCommand::ApplyTerrainEdit(TerrainEditOp::CraterImpact {
            center: crater_pos,
            radius_fp: 4 * FIXED_SCALE,
            depth_fp: 2 * FIXED_SCALE,
            rim_height_fp: FIXED_SCALE / 2,
        }),
    );
    world.enqueue_command(
        145,
        faction,
        SimCommand::ApplyTerrainEdit(TerrainEditOp::FlattenPad {
            center: pad_pos,
            half_extents_fp: [3 * FIXED_SCALE, 3 * FIXED_SCALE],
            target_y: pad_pos.y,
            yaw: Bam16::ZERO,
        }),
    );
    world.enqueue_command(
        160,
        faction,
        SimCommand::MoveUnits {
            entity_ids: vec![WORKER_1_ID, WORKER_2_ID, WORKER_3_ID],
            target: pad_pos,
        },
    );

    (world, geology_cfg)
}

/// Canonical scenario selector for headless lockstep verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CanonicalScenario {
    P0CanonicalLockstep,
    S01BootstrapLoop,
    S02DepletionAndFarming,
}

impl CanonicalScenario {
    pub const fn name(self) -> &'static str {
        match self {
            Self::P0CanonicalLockstep => "p0_canonical_lockstep",
            Self::S01BootstrapLoop => "01_bootstrap_loop",
            Self::S02DepletionAndFarming => "02_depletion_and_farming",
        }
    }

    pub const fn target_ticks(self) -> u64 {
        match self {
            Self::P0CanonicalLockstep => P0_LOCKSTEP_TARGET_TICK,
            Self::S01BootstrapLoop => 1_000,
            Self::S02DepletionAndFarming => 4_000,
        }
    }
}

/// Result of running a [`CanonicalScenario`] headlessly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanonicalScenarioResult {
    pub scenario: CanonicalScenario,
    pub ticks: u64,
    pub state_hash: u64,
}

/// Step the canonical `P0` lockstep scenario from tick `0` to `P0_LOCKSTEP_TARGET_TICK` (`180`)
/// against [`GeologyTerrainQuery`] and return the authoritative 64-bit `state_hash()`.
pub fn run_p0_lockstep_headless() -> u64 {
    let (mut world, geology_cfg) = build_p0_lockstep_world();
    let geology = ProceduralGeology::new(geology_cfg);
    for _ in 0..P0_LOCKSTEP_TARGET_TICK {
        let edits_snapshot = world.terrain_edits.clone();
        let terrain = GeologyTerrainQuery::new(&geology, &edits_snapshot);
        world.step(&terrain);
    }
    world.state_hash()
}

fn find_well_site(terrain: &dyn TerrainQuery, start_x_m: i64, start_z_m: i64) -> WorldPos {
    let half_extents = WorldPos::from_whole_meters(1, 1, 1);
    for ring in 0..=40i64 {
        for dz in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dz.abs() != ring {
                    continue;
                }
                let candidate =
                    WorldPos::from_whole_meters(start_x_m + dx * 2, 0, start_z_m + dz * 2);
                if let Some(sample) = terrain.sample_surface(candidate) {
                    let pos = WorldPos::new(candidate.x, sample.ground_y, candidate.z);
                    if sample.water_depth() == 0
                        && sample.substrate != SubstrateKind::Granite
                        && sample.water_table_depth_q8 <= 4096
                        && terrain.can_place_footprint(pos, half_extents)
                    {
                        return pos;
                    }
                }
            }
        }
    }
    find_buildable_pos(terrain, start_x_m, start_z_m)
}

fn find_farm_site(terrain: &dyn TerrainQuery, near: WorldPos) -> WorldPos {
    let half_extents = WorldPos::new(1536, 256, 1536);
    let base_x = near.x / FIXED_SCALE;
    let base_z = near.z / FIXED_SCALE;
    for ring in 2..=12i64 {
        for dz in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dz.abs() != ring {
                    continue;
                }
                let candidate = WorldPos::from_whole_meters(base_x + dx, 0, base_z + dz);
                if let Some(sample) = terrain.sample_surface(candidate) {
                    let pos = WorldPos::new(candidate.x, sample.ground_y, candidate.z);
                    if sample.water_depth() == 0
                        && sample.soil_depth_q8 >= 64
                        && terrain.can_place_footprint(pos, half_extents)
                    {
                        return pos;
                    }
                }
            }
        }
    }
    near
}

fn spawn_world_node(
    world: &mut SimWorld,
    terrain: &dyn TerrainQuery,
    arch_id: ArchetypeId,
    pos: WorldPos,
) -> SimEntityId {
    let mut placed = pos;
    if let Some(sample) = terrain.sample_surface(placed) {
        placed.y = sample.ground_y;
    }
    let radius_fp = world
        .registry
        .archetype(arch_id)
        .map_or(FIXED_SCALE as i32 / 2, |a| a.radius_fp as i32);
    let sector_id = world
        .config
        .topology
        .sector_id_of(placed, world.config.sector_size_fp);
    let eid = world.entities.spawn(EntitySpawnSpec {
        archetype_id: arch_id,
        faction: FactionId(0),
        owner: OwnerId::None,
        flags: EntityFlags::STATIONARY.union(EntityFlags::FLORA),
        pos: placed,
        yaw: Bam16::ZERO,
        max_speed_units_s: 0,
        radius_units: radius_fp,
        sector_id,
        control_mode: ControlMode::Autonomous,
        avatar_stance: AvatarStance::HoldAndGuard,
    });
    world.init_entity_economy_tables(eid, arch_id);
    eid
}

/// Build `01_bootstrap_loop`: 1 Protagonist (`Possessed`) + 2 Pioneers (`Autonomous`)
/// starting with 0 tools and 0 structures in the populated upland valley.
pub fn build_s01_bootstrap_world() -> (SimWorld, GeologyConfig) {
    let geology_cfg = GeologyConfig {
        world_seed: P0_LOCKSTEP_SEED,
        ..GeologyConfig::default()
    };
    let geology = ProceduralGeology::new(geology_cfg);
    let empty_edits = TerrainEditLog::new();
    let terrain = GeologyTerrainQuery::new(&geology, &empty_edits);

    let mut world = SimWorld::new(P0_LOCKSTEP_SEED, SimConfig::default());
    world.populate_valley_ecology(&terrain, 48);

    let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
    let base_x_m = river_x_m - 12;
    let camp_pos = find_buildable_pos(&terrain, base_x_m, 0);
    let faction = FactionId(1);

    // Spawn 1 Protagonist + 2 Pioneers (0 tools, 0 structures).
    let prot_id = world.entities.spawn(EntitySpawnSpec {
        archetype_id: ArchetypeId::PROTAGONIST,
        faction,
        owner: OwnerId::Faction(faction),
        flags: EntityFlags::MOBILE,
        pos: camp_pos,
        yaw: Bam16::ZERO,
        max_speed_units_s: 6 * FIXED_SCALE as i32,
        radius_units: (FIXED_SCALE as i32) / 2,
        sector_id: world
            .config
            .topology
            .sector_id_of(camp_pos, world.config.sector_size_fp),
        control_mode: ControlMode::Possessed,
        avatar_stance: AvatarStance::SelfCareAndLocalLead,
    });
    world.init_entity_economy_tables(prot_id, ArchetypeId::PROTAGONIST);

    let mut pioneers = Vec::new();
    for offset in [2i64, -2i64] {
        let ppos = find_walkable_pos(&terrain, base_x_m, offset);
        let pid = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction,
            owner: OwnerId::Faction(faction),
            flags: EntityFlags::MOBILE,
            pos: ppos,
            yaw: Bam16::ZERO,
            max_speed_units_s: 4608,
            radius_units: 460,
            sector_id: world
                .config
                .topology
                .sector_id_of(ppos, world.config.sector_size_fp),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });
        world.init_entity_economy_tables(pid, ArchetypeId::PIONEER);
        pioneers.push(pid);
    }

    // Ensure nearby 0-tech scatter & trees for deterministic bare-hand bootstrap.
    let scatter_d = (12 * FIXED_SCALE) / 10;
    let stone_pos = WorldPos::new(camp_pos.x + scatter_d, camp_pos.y, camp_pos.z);
    let branch_pos = WorldPos::new(camp_pos.x, camp_pos.y, camp_pos.z + scatter_d);
    let reeds_pos = WorldPos::new(camp_pos.x - scatter_d, camp_pos.y, camp_pos.z);
    let tree_1_pos = WorldPos::new(camp_pos.x, camp_pos.y, camp_pos.z - 2 * FIXED_SCALE);
    let tree_2_pos = find_walkable_pos(&terrain, base_x_m - 6, 4);
    let tree_3_pos = find_walkable_pos(&terrain, base_x_m - 6, -4);
    let tree_4_pos = find_walkable_pos(&terrain, base_x_m + 4, 6);
    let stone_2_pos = find_walkable_pos(&terrain, base_x_m - 4, 6);
    let reeds_2_pos = find_walkable_pos(&terrain, base_x_m + 4, -6);

    let _stone1 = spawn_world_node(&mut world, &terrain, ArchetypeId::LOOSE_STONE, stone_pos);
    let _branch1 = spawn_world_node(&mut world, &terrain, ArchetypeId::FALLEN_BRANCH, branch_pos);
    let _reeds1 = spawn_world_node(&mut world, &terrain, ArchetypeId::REEDS, reeds_pos);
    let tree1 = spawn_world_node(&mut world, &terrain, ArchetypeId::TIMBER_TREE, tree_1_pos);
    let tree2 = spawn_world_node(&mut world, &terrain, ArchetypeId::TIMBER_TREE, tree_2_pos);
    let tree3 = spawn_world_node(&mut world, &terrain, ArchetypeId::TIMBER_TREE, tree_3_pos);
    let _tree4 = spawn_world_node(&mut world, &terrain, ArchetypeId::TIMBER_TREE, tree_4_pos);
    let _stone2 = spawn_world_node(&mut world, &terrain, ArchetypeId::STONE_OUTCROP, stone_2_pos);
    let _reeds2 = spawn_world_node(&mut world, &terrain, ArchetypeId::REEDS, reeds_2_pos);

    // Phase A (ticks 1..=70): Protagonist bare-hand gathers LooseStone, FallenBranch, Reeds.
    for tick in 1..=22 {
        world.enqueue_command(
            tick,
            faction,
            SimCommand::DirectInput {
                entity_id: prot_id,
                move_dir_q15: [0, 0],
                aim_yaw: Bam16::ZERO,
                primary_act: true,
                secondary_act: false,
            },
        );
    }
    for tick in 23..=45 {
        world.enqueue_command(
            tick,
            faction,
            SimCommand::DirectInput {
                entity_id: prot_id,
                move_dir_q15: [0, 0],
                aim_yaw: Bam16::ZERO,
                primary_act: true,
                secondary_act: false,
            },
        );
    }
    for tick in 46..=68 {
        world.enqueue_command(
            tick,
            faction,
            SimCommand::DirectInput {
                entity_id: prot_id,
                move_dir_q15: [0, 0],
                aim_yaw: Bam16::ZERO,
                primary_act: true,
                secondary_act: false,
            },
        );
    }

    // Phase B (tick 70): Hand-craft StoneAxe (auto-equips) and fell nearby TimberTree!
    world.enqueue_command(
        70,
        faction,
        SimCommand::CraftHandRecipe {
            unit_id: prot_id,
            recipe_id: RecipeId::CRAFT_STONE_AXE,
        },
    );
    for tick in 72..=120 {
        world.enqueue_command(
            tick,
            faction,
            SimCommand::DirectInput {
                entity_id: prot_id,
                move_dir_q15: [0, 0],
                aim_yaw: Bam16::HALF_TURN,
                primary_act: true,
                secondary_act: false,
            },
        );
    }

    // Phase C (tick 130): Place Stockpile, Campfire, Workbench, Shelter blueprints,
    // hand off Protagonist to Autonomous, and direct pioneers to harvest extra wood/fiber.
    let stockpile_pos = find_buildable_pos(&terrain, base_x_m + 6, 0);
    let workbench_pos = find_buildable_pos(&terrain, base_x_m + 6, -6);
    let shelter_pos = find_buildable_pos(&terrain, base_x_m - 6, -8);
    let campfire_pos = find_buildable_pos(&terrain, base_x_m, -6);

    world.enqueue_command(
        130,
        faction,
        SimCommand::PlaceBlueprint {
            archetype_id: ArchetypeId::STOCKPILE,
            pos: stockpile_pos,
            yaw: Bam16::ZERO,
            snap_grid_fp: Some(FIXED_SCALE),
        },
    );
    world.enqueue_command(
        131,
        faction,
        SimCommand::PlaceBlueprint {
            archetype_id: ArchetypeId::WORKBENCH,
            pos: workbench_pos,
            yaw: Bam16::ZERO,
            snap_grid_fp: Some(FIXED_SCALE),
        },
    );
    world.enqueue_command(
        132,
        faction,
        SimCommand::PlaceBlueprint {
            archetype_id: ArchetypeId::SHELTER,
            pos: shelter_pos,
            yaw: Bam16::ZERO,
            snap_grid_fp: Some(FIXED_SCALE),
        },
    );
    world.enqueue_command(
        133,
        faction,
        SimCommand::PlaceBlueprint {
            archetype_id: ArchetypeId::CAMPFIRE,
            pos: campfire_pos,
            yaw: Bam16::ZERO,
            snap_grid_fp: Some(FIXED_SCALE),
        },
    );

    // Handoff Protagonist to Autonomous!
    world.enqueue_command(
        135,
        faction,
        SimCommand::SetControlMode {
            entity_id: prot_id,
            mode: ControlMode::Autonomous,
        },
    );

    // ContextualOrders (0 DirectSquad slots consumed) to fell trees for construction timber.
    world.enqueue_command(
        140,
        faction,
        SimCommand::ContextualOrder {
            unit_ids: vec![pioneers[0]],
            target_entity: Some(tree2),
            target_pos: tree_2_pos,
        },
    );
    world.enqueue_command(
        141,
        faction,
        SimCommand::ContextualOrder {
            unit_ids: vec![pioneers[1]],
            target_entity: Some(tree3),
            target_pos: tree_3_pos,
        },
    );
    let _ = tree1;

    (world, geology_cfg)
}

/// Build `02_depletion_and_farming`: Pioneers near a finite `IRON_OUTCROP`, `WELL`,
/// `FARM_PLOT`, `STOCKPILE`, and `WORKBENCH`.
pub fn build_s02_depletion_world() -> (SimWorld, GeologyConfig) {
    let geology_cfg = GeologyConfig {
        world_seed: P0_LOCKSTEP_SEED ^ 0x0202,
        ..GeologyConfig::default()
    };
    let geology = ProceduralGeology::new(geology_cfg);
    let empty_edits = TerrainEditLog::new();
    let terrain = GeologyTerrainQuery::new(&geology, &empty_edits);

    let mut world = SimWorld::new(P0_LOCKSTEP_SEED ^ 0x0202, SimConfig::default());
    let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
    let base_x_m = river_x_m - 10;
    let faction = FactionId(1);

    let stockpile_pos = find_buildable_pos(&terrain, base_x_m, 0);
    let well_pos = find_well_site(&terrain, base_x_m + 4, 2);
    let farm_pos = find_farm_site(&terrain, well_pos);
    let wb_pos = find_buildable_pos(&terrain, base_x_m, -6);
    let ore_pos = find_walkable_pos(&terrain, base_x_m - 4, 2);

    // Pre-built Stockpile & Workbench so scenario focuses on depletion, irrigation, farming & repair.
    let stockpile_id = world.entities.spawn(EntitySpawnSpec {
        archetype_id: ArchetypeId::STOCKPILE,
        faction,
        owner: OwnerId::Faction(faction),
        flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
        pos: stockpile_pos,
        yaw: Bam16::ZERO,
        max_speed_units_s: 0,
        radius_units: 2048,
        sector_id: world
            .config
            .topology
            .sector_id_of(stockpile_pos, world.config.sector_size_fp),
        control_mode: ControlMode::Autonomous,
        avatar_stance: AvatarStance::HoldAndGuard,
    });
    world.init_entity_economy_tables(stockpile_id, ArchetypeId::STOCKPILE);
    let _ = world
        .economy
        .seed_item_into_storage(&world.registry, stockpile_id, ItemKind::Timber, 12);
    let _ = world
        .economy
        .seed_item_into_storage(&world.registry, stockpile_id, ItemKind::RawStone, 12);
    let _ = world
        .economy
        .seed_item_into_storage(&world.registry, stockpile_id, ItemKind::Grain, 2);

    let wb_id = world.entities.spawn(EntitySpawnSpec {
        archetype_id: ArchetypeId::WORKBENCH,
        faction,
        owner: OwnerId::Faction(faction),
        flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
        pos: wb_pos,
        yaw: Bam16::ZERO,
        max_speed_units_s: 0,
        radius_units: 1024,
        sector_id: world
            .config
            .topology
            .sector_id_of(wb_pos, world.config.sector_size_fp),
        control_mode: ControlMode::Autonomous,
        avatar_stance: AvatarStance::HoldAndGuard,
    });
    world.init_entity_economy_tables(wb_id, ArchetypeId::WORKBENCH);

    // Iron Outcrop with 8 RawOre so it exhausts cleanly.
    let ore_id = spawn_world_node(&mut world, &terrain, ArchetypeId::IRON_OUTCROP, ore_pos);
    world.economy.deposit_ecology.insert(
        ore_id,
        DepositEcologyState {
            remaining_yields: vec![(ItemKind::RawOre, 8)],
            growth_accum_units: 0,
            fruit_regrow_ticks: 0,
        },
    );

    // Spawn 3 Pioneers with StonePick / StoneAxe.
    let mut pioneers = Vec::new();
    for (idx, off) in [-2i64, 0, 2].iter().enumerate() {
        let ppos = find_walkable_pos(&terrain, base_x_m - 2, *off);
        let pid = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction,
            owner: OwnerId::Faction(faction),
            flags: EntityFlags::MOBILE,
            pos: ppos,
            yaw: Bam16::ZERO,
            max_speed_units_s: 4608,
            radius_units: 460,
            sector_id: world
                .config
                .topology
                .sector_id_of(ppos, world.config.sector_size_fp),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });
        world.init_entity_economy_tables(pid, ArchetypeId::PIONEER);
        let tool = if idx < 2 {
            ItemKind::StonePick
        } else {
            ItemKind::StoneAxe
        };
        let _ = world
            .economy
            .seed_tool_into_equipment(&world.registry, pid, tool);
        pioneers.push(pid);
    }

    // Place Well & FarmPlot blueprints.
    world.enqueue_command(
        1,
        faction,
        SimCommand::PlaceBlueprint {
            archetype_id: ArchetypeId::WELL,
            pos: well_pos,
            yaw: Bam16::ZERO,
            snap_grid_fp: Some(FIXED_SCALE),
        },
    );
    world.enqueue_command(
        2,
        faction,
        SimCommand::PlaceBlueprint {
            archetype_id: ArchetypeId::FARM_PLOT,
            pos: farm_pos,
            yaw: Bam16::ZERO,
            snap_grid_fp: Some(FIXED_SCALE),
        },
    );
    // Order Pioneer 0 to mine IronOutcrop until exhausted.
    world.enqueue_command(
        10,
        faction,
        SimCommand::ContextualOrder {
            unit_ids: vec![pioneers[0]],
            target_entity: Some(ore_id),
            target_pos: ore_pos,
        },
    );
    // Repair Pioneer 0's StonePick at Workbench after mining.
    world.enqueue_command(
        600,
        faction,
        SimCommand::RepairTool {
            unit_id: pioneers[0],
            workbench_id: wb_id,
        },
    );

    (world, geology_cfg)
}

/// Build any [`CanonicalScenario`] at `tick = 0`.
pub fn build_canonical_scenario(scenario: CanonicalScenario) -> (SimWorld, GeologyConfig) {
    match scenario {
        CanonicalScenario::P0CanonicalLockstep => build_p0_lockstep_world(),
        CanonicalScenario::S01BootstrapLoop => build_s01_bootstrap_world(),
        CanonicalScenario::S02DepletionAndFarming => build_s02_depletion_world(),
    }
}

/// Step `world` forward by up to `max_steps` ticks toward `scenario.target_ticks()`,
/// using the exact same [`GeologyTerrainQuery`] construction as [`run_canonical_scenario_headless`].
/// Returns `true` once `world.clock.tick >= scenario.target_ticks()`.
pub fn step_canonical_scenario_batch(
    world: &mut SimWorld,
    geology: &ProceduralGeology,
    scenario: CanonicalScenario,
    max_steps: u32,
) -> bool {
    let target = scenario.target_ticks();
    let mut steps = 0u32;
    while world.clock.tick < target && steps < max_steps {
        let edits_snapshot = world.terrain_edits.clone();
        if scenario == CanonicalScenario::P0CanonicalLockstep {
            let terrain = GeologyTerrainQuery::new(geology, &edits_snapshot);
            world.step(&terrain);
        } else {
            let wear_snapshot = world.surface_wear.clone();
            let terrain = GeologyTerrainQuery::with_wear(geology, &edits_snapshot, &wear_snapshot);
            world.step(&terrain);
        }
        steps += 1;
    }
    world.clock.tick >= target
}

/// Run any [`CanonicalScenario`] headlessly to completion and return its deterministic hash.
pub fn run_canonical_scenario_headless(scenario: CanonicalScenario) -> CanonicalScenarioResult {
    let ticks = scenario.target_ticks();
    if scenario == CanonicalScenario::P0CanonicalLockstep {
        return CanonicalScenarioResult {
            scenario,
            ticks,
            state_hash: run_p0_lockstep_headless(),
        };
    }
    let (mut world, geology_cfg) = build_canonical_scenario(scenario);
    let geology = ProceduralGeology::new(geology_cfg);
    let _ = step_canonical_scenario_batch(&mut world, &geology, scenario, ticks as u32);
    CanonicalScenarioResult {
        scenario,
        ticks,
        state_hash: world.state_hash(),
    }
}

#[cfg(test)]
mod tests {
    #[cfg(test)]
    use crate::entity::EntityLifecycle;
    use super::*;

    #[test]
    fn p0_lockstep_headless_is_repeatable_and_exercises_subsystems() {
        let h1 = run_p0_lockstep_headless();
        let h2 = run_p0_lockstep_headless();
        assert_eq!(h1, h2);
        assert_ne!(h1, 0);

        let (mut world, geology_cfg) = build_p0_lockstep_world();
        assert_eq!(world.clock.tick, 0);
        let geology = ProceduralGeology::new(geology_cfg);
        for _ in 0..P0_LOCKSTEP_TARGET_TICK {
            let edits_snapshot = world.terrain_edits.clone();
            let terrain = GeologyTerrainQuery::new(&geology, &edits_snapshot);
            world.step(&terrain);
        }
        assert_eq!(world.clock.tick, P0_LOCKSTEP_TARGET_TICK);
        assert_eq!(world.state_hash(), h1);
        // 4 mobile units + 2 structures = 6 active entities.
        assert_eq!(world.entities.active_count(), 6);
        assert_eq!(world.terrain_edits.ops().len(), 2);
        assert_eq!(world.commands.pending_len(), 0);
    }

    #[test]
    fn p1_l1_01_03_s01_bootstrap_loop_milestones_and_per_tick_conservation() {
        let (mut world, geology_cfg) = build_s01_bootstrap_world();
        let geology = ProceduralGeology::new(geology_cfg);
        let ticks = CanonicalScenario::S01BootstrapLoop.target_ticks();

        for _ in 0..ticks {
            let edits_snapshot = world.terrain_edits.clone();
            let wear_snapshot = world.surface_wear.clone();
            let terrain = GeologyTerrainQuery::with_wear(&geology, &edits_snapshot, &wear_snapshot);
            world.step(&terrain);
            world
                .verify_mass_conservation()
                .expect("mass conservation must hold on every tick of 01_bootstrap_loop");
        }

        // Repeatability check.
        let res2 = run_canonical_scenario_headless(CanonicalScenario::S01BootstrapLoop);
        assert_eq!(world.state_hash(), res2.state_hash);
        assert_ne!(res2.state_hash, 0);

        // Protagonist crafted & auto-equipped StoneAxe (or has one).
        let prot_id = (0..world.entities.capacity_len())
            .find_map(|i| {
                if world.entities.alive[i]
                    && world.entities.archetype_ids[i] == ArchetypeId::PROTAGONIST
                {
                    world.entities.id_at(i)
                } else {
                    None
                }
            })
            .expect("Protagonist must exist");
        let has_axe = world
            .economy
            .equipment
            .get(&prot_id)
            .and_then(|e| e.equipped_tool)
            .is_some_and(|t| t.item() == ItemKind::StoneAxe);
        assert!(
            has_axe,
            "Protagonist must craft and auto-equip StoneAxe (inv={:?}, eq={:?}, pos={:?})",
            world.economy.storage.get(&prot_id).map(|i| &i.slots),
            world.economy.equipment.get(&prot_id),
            world.entity_position(prot_id),
        );

        // At least 1 TREE_STUMP created from felling a TimberTree.
        let has_stump = (0..world.entities.capacity_len()).any(|i| {
            world.entities.alive[i] && world.entities.archetype_ids[i] == ArchetypeId::TREE_STUMP
        });
        assert!(has_stump, "Felling a TimberTree must create a TREE_STUMP");

        // FlattenPad TerrainEditOp triggered on first construction work tick.
        let has_flatten = world
            .terrain_edits
            .ops()
            .iter()
            .any(|op| matches!(op, TerrainEditOp::FlattenPad { .. }));
        assert!(has_flatten, "First construction work tick must append FlattenPad");

        // At least 1 completed active structure (Stockpile / Workbench / Campfire / Shelter).
        let active_structures = (0..world.entities.capacity_len())
            .filter(|&i| {
                world.entities.alive[i]
                    && world.entities.lifecycles[i] == EntityLifecycle::Active
                    && (world.entities.archetype_ids[i] == ArchetypeId::STOCKPILE
                        || world.entities.archetype_ids[i] == ArchetypeId::WORKBENCH
                        || world.entities.archetype_ids[i] == ArchetypeId::CAMPFIRE
                        || world.entities.archetype_ids[i] == ArchetypeId::SHELTER)
            })
            .count();
        assert!(
            active_structures >= 1,
            "At least one structure must complete in 01_bootstrap_loop (got {active_structures})"
        );

        // SurfaceWearMap accumulated trample wear > 0.
        let prot_pos = world.entity_position(prot_id).unwrap();
        let any_wear =
            world.surface_wear.active_sector_count() > 0 || world.surface_wear.get_wear_q8(prot_pos) > 0;
        assert!(any_wear, "Moving pioneers must accumulate SurfaceWearMap trample wear");
    }

    #[test]
    fn p1_l1_04_05_s02_depletion_and_farming_milestones_and_conservation() {
        let (mut world, geology_cfg) = build_s02_depletion_world();
        let geology = ProceduralGeology::new(geology_cfg);
        let ticks = CanonicalScenario::S02DepletionAndFarming.target_ticks();

        for _ in 0..ticks {
            let edits_snapshot = world.terrain_edits.clone();
            let wear_snapshot = world.surface_wear.clone();
            let terrain = GeologyTerrainQuery::with_wear(&geology, &edits_snapshot, &wear_snapshot);
            world.step(&terrain);
            world
                .verify_mass_conservation()
                .expect("mass conservation must hold on every tick of 02_depletion_and_farming");
        }

        let res2 = run_canonical_scenario_headless(CanonicalScenario::S02DepletionAndFarming);
        assert_eq!(world.state_hash(), res2.state_hash);
        assert_ne!(res2.state_hash, 0);

        // IRON_OUTCROP exhausted -> EXHAUSTED_VEIN + EntityLifecycle::Exhausted.
        let has_exhausted = (0..world.entities.capacity_len()).any(|i| {
            world.entities.alive[i]
                && world.entities.archetype_ids[i] == ArchetypeId::EXHAUSTED_VEIN
                && world.entities.lifecycles[i] == EntityLifecycle::Exhausted
        });
        assert!(has_exhausted, "IRON_OUTCROP must transition to EXHAUSTED_VEIN + Exhausted");

        // WELL completed.
        let well_active = (0..world.entities.capacity_len()).any(|i| {
            world.entities.alive[i]
                && world.entities.archetype_ids[i] == ArchetypeId::WELL
                && world.entities.lifecycles[i] == EntityLifecycle::Active
        });
        assert!(well_active, "WELL must complete in 02_depletion_and_farming");

        // FARM_PLOT completed and produced Grain via u128 growth formula.
        let grain_produced = world
            .economy
            .ledger
            .get(&ItemKind::Grain)
            .map_or(0, |c| c.produced_by_recipes);
        assert!(
            grain_produced >= 6,
            "FARM_PLOT must ripen and produce >= 6 Grain (got {grain_produced})"
        );
    }

    #[test]
    fn p1_l1_06_contract_ledger_perturbation_changes_state_hash() {
        let mut world = SimWorld::new(42, SimConfig::default());
        let h_before = world.state_hash();
        world.contracts.insert(
            FactionId(1),
            crate::contracts::ContractKind::BuildStructure {
                site_id: SimEntityId {
                    index: 0,
                    generation: 0,
                },
            },
            WorldPos::ZERO,
            100,
            None,
            0,
        );
        let h_after = world.state_hash();
        assert_ne!(h_before, h_after, "ContractLedger must be included in SimWorld::state_hash()");
    }

    #[test]
    fn p1_l1_contextual_order_consumes_zero_direct_squad_slots_and_move_respects_retinue_cap() {
        let terrain = crate::terrain_query::FlatTerrainQuery::default();
        let mut world = SimWorld::new(99, SimConfig::default());
        let faction = FactionId(1);

        let mut units = Vec::new();
        for x in 0..7 {
            let id = world.entities.spawn(EntitySpawnSpec {
                archetype_id: ArchetypeId::PIONEER,
                faction,
                owner: OwnerId::Faction(faction),
                flags: EntityFlags::MOBILE,
                pos: WorldPos::from_whole_meters(x * 2, 0, 0),
                yaw: Bam16::ZERO,
                max_speed_units_s: 4608,
                radius_units: 460,
                sector_id: world_geo::SectorId::new(0, 0, 0),
                control_mode: ControlMode::Autonomous,
                avatar_stance: AvatarStance::SelfCareAndLocalLead,
            });
            world.init_entity_economy_tables(id, ArchetypeId::PIONEER);
            units.push(id);
        }
        let tree_id = spawn_world_node(
            &mut world,
            &terrain,
            ArchetypeId::TIMBER_TREE,
            WorldPos::from_whole_meters(10, 0, 10),
        );

        // ContextualOrder targeting a TimberTree -> 0 DirectSquad slots consumed.
        world.enqueue_command(
            0,
            faction,
            SimCommand::ContextualOrder {
                unit_ids: units.clone(),
                target_entity: Some(tree_id),
                target_pos: WorldPos::from_whole_meters(10, 0, 10),
            },
        );
        world.step(&terrain);
        assert_eq!(
            world
                .economy
                .faction_influence
                .get(&faction)
                .map_or(0, |f| f.direct_squad_members.len()),
            0
        );

        // MoveUnits promotes up to retinue_cap (5) into DirectSquad.
        world.enqueue_command(
            1,
            faction,
            SimCommand::MoveUnits {
                entity_ids: units.clone(),
                target: WorldPos::from_whole_meters(20, 0, 20),
            },
        );
        world.step(&terrain);
        assert_eq!(
            world
                .economy
                .faction_influence
                .get(&faction)
                .map(|f| f.direct_squad_members.len()),
            Some(5)
        );
    }

    #[test]
    fn p1_l1_07_zero_float_tokens_in_authoritative_sim_modules() {
        let strict_files = [
            ("archetype.rs", include_str!("archetype.rs")),
            ("economy.rs", include_str!("economy.rs")),
            ("contracts.rs", include_str!("contracts.rs")),
            ("behavior.rs", include_str!("behavior.rs")),
            ("entity.rs", include_str!("entity.rs")),
            ("command.rs", include_str!("command.rs")),
            ("world.rs", include_str!("world.rs")),
        ];
        for (name, src) in strict_files {
            // Scan non-test, non-comment lines for forbidden `f32` / `f64` tokens.
            let code_only = src.split("#[cfg(test)]").next().unwrap_or(src);
            for (line_no, line) in code_only.lines().enumerate() {
                let stripped = line.split("//").next().unwrap_or("");
                for tok in stripped.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                    assert!(
                        tok != "f32" && tok != "f64",
                        "forbidden float token `{tok}` found in {name}:{}",
                        line_no + 1
                    );
                }
            }
        }
    }
}
