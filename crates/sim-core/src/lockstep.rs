//! Canonical `P0` deterministic lockstep parity fixture (`P0.6a`).
//!
//! Provides a shared, zero-float, theme-agnostic scenario builder and headless runner
//! used by Native `x86_64` verification, `p0_lockstep_hash` CLI, and Browser WASM
//! `apps/econ-rts` (`#btn-rts-lockstep-p0`).

use world_geo::fixed_math::FIXED_SCALE;
use world_geo::{
    Bam16,
    GeologyConfig,
    ProceduralGeology,
    TerrainEditLog,
    TerrainEditOp,
    WorldPos,
};

use crate::{
    command::{
        ArchetypeId,
        FactionId,
        SimCommand,
    },
    entity::{
        AvatarStance,
        ControlMode,
        EntityFlags,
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

#[cfg(test)]
mod tests {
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
}
