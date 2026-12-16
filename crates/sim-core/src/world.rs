//! Core deterministic simulation world (`SimWorld`), tick loop, and state hashing.

use glam::Vec3;
use serde::{
    Deserialize,
    Serialize,
};

use crate::{
    clock::{
        CycleMultipliers,
        SimClock,
    },
    command::{
        CommandLog,
        FactionId,
        SimCommand,
    },
    entity::{
        snap_to_grid,
        EntitySpawnSpec,
        EntityTable,
        SimEntityId,
    },
    rng::SimRng,
    terrain_query::TerrainQuery,
};

/// Configuration for initializing a [`SimWorld`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SimConfig {
    pub tick_hz: u32,
    pub ticks_per_day: u32,
    pub days_per_year: u32,
    /// Arrival threshold in meters before a unit stops steering toward its target.
    pub arrival_tolerance: f32,
}

impl Default for SimConfig {
    fn default() -> Self {
        let clock = SimClock::default();
        Self {
            tick_hz: clock.tick_hz,
            ticks_per_day: clock.ticks_per_day,
            days_per_year: clock.days_per_year,
            arrival_tolerance: 0.15,
        }
    }
}

/// Complete deterministic simulation state.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimWorld {
    pub seed: u64,
    pub config: SimConfig,
    pub clock: SimClock,
    pub multipliers: CycleMultipliers,
    pub rng: SimRng,
    pub entities: EntityTable,
    pub commands: CommandLog,
}

impl SimWorld {
    pub fn new(
        seed: u64,
        config: SimConfig,
    ) -> Self {
        let clock = SimClock::new(config.tick_hz, config.ticks_per_day, config.days_per_year);
        let multipliers = clock.multipliers();
        Self {
            seed,
            config,
            clock,
            multipliers,
            rng: SimRng::from_seed(seed),
            entities: EntityTable::default(),
            commands: CommandLog::default(),
        }
    }

    /// Schedule a deterministic command for execution on `exec_tick`.
    pub fn enqueue_command(
        &mut self,
        exec_tick: u64,
        faction: FactionId,
        command: SimCommand,
    ) {
        self.commands.push(exec_tick, faction, command);
    }

    /// Advance the simulation by exactly one fixed deterministic tick.
    pub fn step(
        &mut self,
        terrain: &dyn TerrainQuery,
    ) {
        let current_tick = self.clock.tick;

        // 1. Apply due commands in deterministic (exec_tick, faction, sequence) order.
        let due = self.commands.drain_due(current_tick);
        for stamped in due {
            self.apply_command(stamped.faction, stamped.command, terrain);
        }

        // 2. Advance clock and recompute diurnal/seasonal economic multipliers.
        self.clock.advance();
        self.multipliers = self.clock.multipliers();

        // 3. Step free-moving mobile units with local separation and terrain clamping.
        let dt = self.clock.dt_secs();
        self.step_movement(dt, terrain);
    }

    fn apply_command(
        &mut self,
        faction: FactionId,
        command: SimCommand,
        terrain: &dyn TerrainQuery,
    ) {
        match command {
            SimCommand::MoveUnits {
                mut entity_ids,
                target,
            } => {
                entity_ids.sort();
                entity_ids.dedup();
                for id in entity_ids {
                    if let Some(slot) = self.entities.slot_of(id) {
                        if !self.entities.is_stationary[slot] {
                            self.entities.move_targets[slot] = Some(target);
                        }
                    }
                }
            }
            SimCommand::PlaceStructure {
                archetype_id,
                pos,
                yaw,
                snap_grid,
            } => {
                let mut placed = snap_to_grid(pos, snap_grid);
                if let Some(ground_y) = terrain.surface_height(placed.x, placed.z) {
                    placed.y = ground_y;
                }
                let half_extents = Vec3::new(1.0, 1.0, 1.0);
                if terrain.can_place_footprint(placed, half_extents) {
                    self.entities.spawn(EntitySpawnSpec {
                        archetype_id,
                        faction,
                        pos: placed,
                        yaw,
                        is_stationary: true,
                        max_speed: 0.0,
                        radius: 1.0,
                    });
                }
            }
            SimCommand::SpawnEntity {
                archetype_id,
                mut pos,
                yaw,
                is_stationary,
                max_speed,
                radius,
            } => {
                if let Some(ground_y) = terrain.surface_height(pos.x, pos.z) {
                    pos.y = ground_y;
                }
                self.entities.spawn(EntitySpawnSpec {
                    archetype_id,
                    faction,
                    pos,
                    yaw,
                    is_stationary,
                    max_speed,
                    radius,
                });
            }
            SimCommand::SetClock {
                time_of_day,
                day_of_year,
            } => {
                self.clock.set_calendar(time_of_day, day_of_year);
                self.multipliers = self.clock.multipliers();
            }
        }
    }

    fn step_movement(
        &mut self,
        dt: f32,
        terrain: &dyn TerrainQuery,
    ) {
        let len = self.entities.capacity_len();
        let tol_sq = self.config.arrival_tolerance * self.config.arrival_tolerance;

        // Snapshot positions for deterministic simultaneous separation.
        let prev_positions = self.entities.positions.clone();

        for i in 0..len {
            if !self.entities.alive[i] || self.entities.is_stationary[i] {
                continue;
            }

            let cur = prev_positions[i];
            let max_speed = self.entities.max_speeds[i];
            let radius = self.entities.radii[i];

            let mut desired_vel = Vec3::ZERO;
            if let Some(target) = self.entities.move_targets[i] {
                let delta = Vec3::new(target.x - cur.x, 0.0, target.z - cur.z);
                let dist_sq = delta.length_squared();
                if dist_sq <= tol_sq {
                    self.entities.move_targets[i] = None;
                } else {
                    let dist = dist_sq.sqrt();
                    let speed = max_speed.min(dist / dt.max(1e-4));
                    desired_vel = (delta / dist) * speed;
                }
            }

            // Simple deterministic pairwise separation against overlapping active entities.
            let mut sep = Vec3::ZERO;
            for j in 0..len {
                if i == j || !self.entities.alive[j] {
                    continue;
                }
                let other = prev_positions[j];
                let min_dist = radius + self.entities.radii[j];
                let d = Vec3::new(cur.x - other.x, 0.0, cur.z - other.z);
                let d_sq = d.length_squared();
                if d_sq > 1e-6 && d_sq < min_dist * min_dist {
                    let dist = d_sq.sqrt();
                    let push = (min_dist - dist) / min_dist;
                    sep += (d / dist) * (push * max_speed * 0.75);
                }
            }

            let mut vel = desired_vel + sep;
            let vel_len = vel.length();
            if vel_len > max_speed && max_speed > 0.0 {
                vel *= max_speed / vel_len;
            }

            let candidate = cur + vel * dt;
            if terrain.is_walkable(candidate.x, candidate.z, radius) {
                let y = terrain
                    .surface_height(candidate.x, candidate.z)
                    .unwrap_or(candidate.y);
                self.entities.positions[i] = Vec3::new(candidate.x, y, candidate.z);
                self.entities.velocities[i] = vel;
                if vel.length_squared() > 1e-5 {
                    self.entities.yaws[i] = vel.x.atan2(vel.z);
                }
            } else {
                self.entities.velocities[i] = Vec3::ZERO;
            }
        }
    }

    /// Deterministic FNV-1a 64-bit state digest over tick, RNG, and all active entity columns.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };

        mix(&mut h, &self.clock.tick.to_le_bytes());
        mix(&mut h, &self.clock.start_tick_offset.to_le_bytes());
        mix(&mut h, &self.rng.state().to_le_bytes());

        for i in 0..self.entities.capacity_len() {
            if !self.entities.alive[i] {
                continue;
            }
            mix(&mut h, &(i as u32).to_le_bytes());
            mix(&mut h, &self.entities.generations[i].to_le_bytes());
            mix(&mut h, &self.entities.archetype_ids[i].0.to_le_bytes());
            mix(&mut h, &self.entities.factions[i].0.to_le_bytes());
            let p = self.entities.positions[i];
            mix(&mut h, &canonical_f32_bits(p.x).to_le_bytes());
            mix(&mut h, &canonical_f32_bits(p.y).to_le_bytes());
            mix(&mut h, &canonical_f32_bits(p.z).to_le_bytes());
            let v = self.entities.velocities[i];
            mix(&mut h, &canonical_f32_bits(v.x).to_le_bytes());
            mix(&mut h, &canonical_f32_bits(v.z).to_le_bytes());
            mix(
                &mut h,
                &canonical_f32_bits(self.entities.yaws[i]).to_le_bytes(),
            );
            mix(&mut h, &[self.entities.is_stationary[i] as u8]);
        }
        h
    }

    /// Convenience helper to query an entity's world position by [`SimEntityId`].
    pub fn entity_position(
        &self,
        id: SimEntityId,
    ) -> Option<Vec3> {
        self.entities.slot_of(id).map(|i| self.entities.positions[i])
    }
}

#[inline]
fn canonical_f32_bits(v: f32) -> u32 {
    if v == 0.0 {
        0.0_f32.to_bits()
    } else {
        v.to_bits()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        clock::Season,
        command::ArchetypeId,
        terrain_query::FlatTerrainQuery,
    };

    #[test]
    fn deterministic_lockstep_hash_matches_across_1000_ticks() {
        let run = || {
            let terrain = FlatTerrainQuery::bounded(2.0, 200.0);
            let mut world = SimWorld::new(0x1234_5678_ABCD_EF01, SimConfig::default());

            world.enqueue_command(
                0,
                FactionId(1),
                SimCommand::SpawnEntity {
                    archetype_id: ArchetypeId::COMMAND_UNIT,
                    pos: Vec3::new(0.0, 0.0, 0.0),
                    yaw: 0.0,
                    is_stationary: false,
                    max_speed: 6.0,
                    radius: 0.5,
                },
            );
            world.enqueue_command(
                0,
                FactionId(1),
                SimCommand::SpawnEntity {
                    archetype_id: ArchetypeId::WORKER_UNIT,
                    pos: Vec3::new(0.4, 0.0, 0.2),
                    yaw: 0.0,
                    is_stationary: false,
                    max_speed: 4.5,
                    radius: 0.45,
                },
            );
            world.enqueue_command(
                5,
                FactionId(1),
                SimCommand::MoveUnits {
                    entity_ids: vec![
                        SimEntityId {
                            index: 0,
                            generation: 0,
                        },
                        SimEntityId {
                            index: 1,
                            generation: 0,
                        },
                    ],
                    target: Vec3::new(18.75, 0.0, -11.3),
                },
            );
            world.enqueue_command(
                20,
                FactionId(1),
                SimCommand::PlaceStructure {
                    archetype_id: ArchetypeId::STRUCTURE_STOCKPILE,
                    pos: Vec3::new(5.3, 0.0, 4.8),
                    yaw: 0.0,
                    snap_grid: Some(1.0),
                },
            );

            for _ in 0..1_000 {
                world.step(&terrain);
            }
            (world.state_hash(), world)
        };

        let (hash_a, world_a) = run();
        let (hash_b, _world_b) = run();
        assert_eq!(hash_a, hash_b, "identical seed + commands must produce bit-identical state hashes");
        assert_eq!(world_a.clock.tick, 1_000);
        assert_eq!(world_a.entities.active_count(), 3);
    }

    #[test]
    fn free_unit_movement_and_free_vs_snapped_structure_placement() {
        let terrain = FlatTerrainQuery::default();
        let mut world = SimWorld::new(42, SimConfig::default());

        world.enqueue_command(
            0,
            FactionId(1),
            SimCommand::SpawnEntity {
                archetype_id: ArchetypeId::WORKER_UNIT,
                pos: Vec3::ZERO,
                yaw: 0.0,
                is_stationary: false,
                max_speed: 5.0,
                radius: 0.4,
            },
        );
        world.enqueue_command(
            0,
            FactionId(1),
            SimCommand::PlaceStructure {
                archetype_id: ArchetypeId::STRUCTURE_HOUSE,
                pos: Vec3::new(3.37, 0.0, -2.61),
                yaw: 0.0,
                snap_grid: None,
            },
        );
        world.enqueue_command(
            0,
            FactionId(1),
            SimCommand::PlaceStructure {
                archetype_id: ArchetypeId::STRUCTURE_STOCKPILE,
                pos: Vec3::new(3.37, 0.0, -2.61),
                yaw: 0.0,
                snap_grid: Some(1.0),
            },
        );

        world.step(&terrain);

        let worker_id = SimEntityId {
            index: 0,
            generation: 0,
        };
        let free_struct_id = SimEntityId {
            index: 1,
            generation: 0,
        };
        let snapped_struct_id = SimEntityId {
            index: 2,
            generation: 0,
        };

        let free_pos = world.entity_position(free_struct_id).unwrap();
        let snapped_pos = world.entity_position(snapped_struct_id).unwrap();
        assert!((free_pos.x - 3.37).abs() < 1e-4 && (free_pos.z + 2.61).abs() < 1e-4);
        assert!((snapped_pos.x - 3.0).abs() < 1e-4 && (snapped_pos.z + 3.0).abs() < 1e-4);

        let target = Vec3::new(7.42, 0.0, 5.18);
        world.enqueue_command(
            world.clock.tick,
            FactionId(1),
            SimCommand::MoveUnits {
                entity_ids: vec![worker_id],
                target,
            },
        );

        for _ in 0..80 {
            world.step(&terrain);
        }

        let final_pos = world.entity_position(worker_id).unwrap();
        assert!(
            (final_pos - target).length() < 0.25,
            "free-moving unit should converge to continuous target, got {final_pos:?}"
        );
    }

    #[test]
    fn clock_cycles_through_days_seasons_years_and_multipliers() {
        let mut clock = SimClock::new(20, 40, 8);
        clock.set_calendar(Some(0.0), Some(0));
        assert_eq!(clock.season(), Season::Spring);
        let midnight_mult = clock.multipliers();
        assert!(midnight_mult.diurnal_solar_mult <= 0.01);
        assert!(midnight_mult.diurnal_work_mult < 0.7);

        clock.set_calendar(Some(0.5), Some(2));
        assert_eq!(clock.season(), Season::Summer);
        let noon_summer = clock.multipliers();
        assert!(noon_summer.diurnal_solar_mult > 0.99);
        assert!((noon_summer.diurnal_work_mult - 1.0).abs() < 1e-4);
        assert!(noon_summer.seasonal_growth_mult > 1.0);

        clock.set_calendar(Some(0.5), Some(7));
        assert_eq!(clock.season(), Season::Winter);
        let winter = clock.multipliers();
        assert!(winter.seasonal_growth_mult < noon_summer.seasonal_growth_mult);

        let start_year = clock.year();
        for _ in 0..(40 * 8) {
            clock.advance();
        }
        assert_eq!(clock.year(), start_year + 1);
    }
}
