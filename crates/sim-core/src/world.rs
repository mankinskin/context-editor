//! Zero-float deterministic simulation world (`SimWorld`), tick loop,
//! `SpatialHashGrid` separation, and FNV-1a state hashing.

use serde::{
    Deserialize,
    Serialize,
};
use world_geo::fixed_math::{
    atan2_bam16,
    isqrt_u128,
    FIXED_SCALE,
    Q15_ONE,
};
use world_geo::{
    SurfaceTopology,
    TerrainEditLog,
    WorldPos,
    WorldVel,
    DEFAULT_SECTOR_SIZE_M,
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
        AvatarStance,
        ControlMode,
        DirectInputState,
        EntityFlags,
        EntitySpawnSpec,
        EntityTable,
        OwnerId,
        SimEntityId,
    },
    rng::SimRng,
    spatial_hash::SpatialHashGrid,
    terrain_query::TerrainQuery,
};

/// Configuration for initializing a [`SimWorld`] (all integer/fixed-point fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SimConfig {
    pub tick_hz: u32,
    pub ticks_per_day: u32,
    pub days_per_year: u32,
    /// Arrival threshold in fixed-point units (`1/1024 m`) before a unit stops steering.
    pub arrival_tolerance_units: i32,
    pub topology: SurfaceTopology,
    /// Sector edge size in fixed-point units (`1/1024 m`).
    pub sector_size_fp: i64,
}

impl Default for SimConfig {
    fn default() -> Self {
        let clock = SimClock::default();
        Self {
            tick_hz: clock.tick_hz,
            ticks_per_day: clock.ticks_per_day,
            days_per_year: clock.days_per_year,
            arrival_tolerance_units: (15 * FIXED_SCALE as i32) / 100, // ~0.15 m
            topology: SurfaceTopology::FlatPlane,
            sector_size_fp: DEFAULT_SECTOR_SIZE_M * FIXED_SCALE,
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
    pub terrain_edits: TerrainEditLog,
    pub entities: EntityTable,
    pub commands: CommandLog,
    #[serde(skip)]
    spatial_hash: SpatialHashGrid,
    #[serde(skip)]
    prev_positions: Vec<WorldPos>,
}

impl SimWorld {
    pub fn new(seed: u64, config: SimConfig) -> Self {
        let clock = SimClock::new(config.tick_hz, config.ticks_per_day, config.days_per_year);
        let multipliers = clock.multipliers();
        Self {
            seed,
            config,
            clock,
            multipliers,
            rng: SimRng::from_seed(seed),
            terrain_edits: TerrainEditLog::new(),
            entities: EntityTable::default(),
            commands: CommandLog::default(),
            spatial_hash: SpatialHashGrid::default(),
            prev_positions: Vec::new(),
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

    /// Advance the simulation by exactly one fixed deterministic tick (zero `f32`/`f64` ops).
    pub fn step(&mut self, terrain: &dyn TerrainQuery) {
        let current_tick = self.clock.tick;

        // 1. Apply due commands in deterministic (exec_tick, faction, sequence) order.
        let due = self.commands.drain_due(current_tick);
        for stamped in due {
            self.apply_command(stamped.faction, stamped.command, terrain);
        }

        // 2. Advance clock and recompute diurnal/seasonal economic multipliers.
        self.clock.advance();
        self.multipliers = self.clock.multipliers();

        // 3. Update sector IDs and step free-moving mobile units with SpatialHashGrid separation.
        self.update_sector_ids();
        self.step_movement(terrain);
    }

    fn update_sector_ids(&mut self) {
        let topo = self.config.topology;
        let sector_size = self.config.sector_size_fp;
        for i in 0..self.entities.capacity_len() {
            if self.entities.alive[i] {
                self.entities.sector_ids[i] =
                    topo.sector_id_of(self.entities.positions[i], sector_size);
            }
        }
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
                        if !self.entities.flags[slot].is_stationary() {
                            self.entities.move_targets[slot] = Some(target);
                        }
                    }
                }
            }
            SimCommand::PlaceStructure {
                archetype_id,
                pos,
                yaw,
                snap_grid_fp,
            } => {
                let mut placed = snap_to_grid(pos, snap_grid_fp);
                if let Some(sample) = terrain.sample_surface(placed) {
                    placed.y = sample.ground_y;
                }
                let half_extents = WorldPos::from_whole_meters(1, 1, 1);
                if terrain.can_place_footprint(placed, half_extents) {
                    let sector_id = self
                        .config
                        .topology
                        .sector_id_of(placed, self.config.sector_size_fp);
                    self.entities.spawn(EntitySpawnSpec {
                        archetype_id,
                        faction,
                        owner: OwnerId::Faction(faction),
                        flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
                        pos: placed,
                        yaw,
                        max_speed_units_s: 0,
                        radius_units: FIXED_SCALE as i32,
                        sector_id,
                        control_mode: ControlMode::Autonomous,
                        avatar_stance: AvatarStance::HoldAndGuard,
                    });
                }
            }
            SimCommand::SpawnEntity {
                archetype_id,
                mut pos,
                yaw,
                flags,
                max_speed_units_s,
                radius_units,
            } => {
                if let Some(sample) = terrain.sample_surface(pos) {
                    pos.y = sample.ground_y;
                }
                let sector_id = self
                    .config
                    .topology
                    .sector_id_of(pos, self.config.sector_size_fp);
                self.entities.spawn(EntitySpawnSpec {
                    archetype_id,
                    faction,
                    owner: OwnerId::Faction(faction),
                    flags,
                    pos,
                    yaw,
                    max_speed_units_s,
                    radius_units,
                    sector_id,
                    control_mode: ControlMode::Autonomous,
                    avatar_stance: AvatarStance::SelfCareAndLocalLead,
                });
            }
            SimCommand::SetClock {
                time_of_day_bam,
                day_of_year,
            } => {
                let tpd = (self.clock.ticks_per_day as u64).max(1);
                let dpy = (self.clock.days_per_year as u64).max(1);
                let cur_year_zero = self.clock.total_days() / dpy;
                let target_day = day_of_year
                    .map(|d| (d as u64) % dpy)
                    .unwrap_or_else(|| self.clock.day_of_year() as u64);
                let target_tick_in_day = match time_of_day_bam {
                    Some(bam) => ((bam.0 as u64 * tpd) / 65_536).min(tpd - 1),
                    None => (self.clock.tick.saturating_add(self.clock.start_tick_offset)) % tpd,
                };
                let target_calendar = (cur_year_zero * dpy + target_day) * tpd + target_tick_in_day;
                let ticks_per_year = dpy * tpd;
                let mut adjusted = target_calendar;
                while adjusted < self.clock.tick {
                    adjusted = adjusted.saturating_add(ticks_per_year);
                }
                self.clock.start_tick_offset = adjusted - self.clock.tick;
                self.multipliers = self.clock.multipliers();
            }
            SimCommand::DirectInput {
                entity_id,
                move_dir_q15,
                aim_yaw,
                primary_act,
                secondary_act,
            } => {
                if let Some(slot) = self.entities.slot_of(entity_id) {
                    if self.entities.control_modes[slot] == ControlMode::Possessed {
                        self.entities.direct_inputs[slot] = Some(DirectInputState {
                            move_dir_q15,
                            aim_yaw,
                            primary_act,
                            secondary_act,
                        });
                        self.entities.move_targets[slot] = None;
                        self.entities.yaws[slot] = aim_yaw;
                    }
                }
            }
            SimCommand::SetControlMode { entity_id, mode } => {
                if let Some(slot) = self.entities.slot_of(entity_id) {
                    let prev_mode = self.entities.control_modes[slot];
                    self.entities.control_modes[slot] = mode;
                    if prev_mode == ControlMode::Possessed && mode != ControlMode::Possessed {
                        self.entities.direct_inputs[slot] = None;
                        match self.entities.avatar_stances[slot] {
                            AvatarStance::HoldAndGuard => {
                                self.entities.move_targets[slot] = None;
                                self.entities.velocities[slot] = WorldVel::ZERO;
                            }
                            AvatarStance::SelfCareAndLocalLead
                            | AvatarStance::FollowActiveOrder => {}
                        }
                    }
                }
            }
            SimCommand::SetAvatarStance { entity_id, stance } => {
                if let Some(slot) = self.entities.slot_of(entity_id) {
                    self.entities.avatar_stances[slot] = stance;
                }
            }
            SimCommand::ApplyTerrainEdit(op) => {
                self.terrain_edits.push(op);
            }
        }
    }

    fn step_movement(&mut self, terrain: &dyn TerrainQuery) {
        let len = self.entities.capacity_len();
        if len == 0 {
            return;
        }
        let tick_hz = (self.config.tick_hz as i64).max(1);
        let tol = self.config.arrival_tolerance_units.max(0) as u64;
        let tol_sq = (tol as u128) * (tol as u128);

        // Reuse scratch buffer for deterministic simultaneous separation.
        self.prev_positions.clear();
        self.prev_positions.extend_from_slice(&self.entities.positions);

        // Build deterministic SpatialHashGrid over all alive entities.
        self.spatial_hash.clear();
        for (i, &pos) in self.prev_positions.iter().enumerate() {
            if self.entities.alive[i] {
                self.spatial_hash.insert(pos, i as u32);
            }
        }
        self.spatial_hash.finalize();

        for i in 0..len {
            if !self.entities.alive[i] || self.entities.flags[i].is_stationary() {
                continue;
            }

            let cur = self.prev_positions[i];
            let max_speed = self.entities.max_speeds_units_s[i].max(0) as i64;
            let radius = self.entities.radii_units[i];
            let control_mode = self.entities.control_modes[i];

            let mut desired_vx: i64 = 0;
            let mut desired_vz: i64 = 0;

            if control_mode == ControlMode::Possessed {
                if let Some(input) = self.entities.direct_inputs[i] {
                    let ix = input.move_dir_q15[0] as i64;
                    let iz = input.move_dir_q15[1] as i64;
                    let mag_sq = (ix.unsigned_abs() as u128) * (ix.unsigned_abs() as u128)
                        + (iz.unsigned_abs() as u128) * (iz.unsigned_abs() as u128);
                    let mag = isqrt_u128(mag_sq);
                    if mag > 0 {
                        let denom = if mag > Q15_ONE as u64 {
                            mag as i128
                        } else {
                            Q15_ONE as i128
                        };
                        desired_vx = ((ix as i128 * max_speed as i128) / denom) as i64;
                        desired_vz = ((iz as i128 * max_speed as i128) / denom) as i64;
                    }
                    self.entities.yaws[i] = input.aim_yaw;
                }
            } else if let Some(target) = self.entities.move_targets[i] {
                let dx = target.x - cur.x;
                let dz = target.z - cur.z;
                let dist_sq = (dx.unsigned_abs() as u128).pow(2)
                    + (dz.unsigned_abs() as u128).pow(2);
                if dist_sq <= tol_sq {
                    self.entities.move_targets[i] = None;
                } else {
                    let dist = isqrt_u128(dist_sq).max(1) as i64;
                    let max_step_speed = dist.saturating_mul(tick_hz);
                    let speed = max_speed.min(max_step_speed);
                    desired_vx = ((dx as i128 * speed as i128) / dist as i128) as i64;
                    desired_vz = ((dz as i128 * speed as i128) / dist as i128) as i64;
                }
            }

            // SpatialHashGrid 3x3 neighbor separation (deterministic sorted slot order).
            let mut sep_x: i64 = 0;
            let mut sep_z: i64 = 0;
            self.spatial_hash.for_each_neighbor_3x3(cur, |j_u32| {
                let j = j_u32 as usize;
                if j == i {
                    return;
                }
                let other = self.prev_positions[j];
                let min_dist = (radius as i64 + self.entities.radii_units[j] as i64).max(1);
                let dx = cur.x - other.x;
                let dz = cur.z - other.z;
                let d_sq = (dx.unsigned_abs() as u128).pow(2)
                    + (dz.unsigned_abs() as u128).pow(2);
                let min_dist_sq = (min_dist as u128) * (min_dist as u128);
                if d_sq < min_dist_sq {
                    if d_sq == 0 {
                        // Deterministic tie-break for exact-overlapping spawns.
                        let push_mag = (max_speed * 3) / 4;
                        let dir = if i < j { 1i64 } else { -1i64 };
                        match (i ^ j) & 3 {
                            0 => sep_x += dir * push_mag,
                            1 => sep_z += dir * push_mag,
                            2 => {
                                sep_x += dir * push_mag;
                                sep_z -= dir * push_mag;
                            }
                            _ => {
                                sep_x -= dir * push_mag;
                                sep_z += dir * push_mag;
                            }
                        }
                    } else {
                        let dist = isqrt_u128(d_sq).max(1) as i64;
                        let overlap = min_dist - dist;
                        // push = (overlap / min_dist) * (max_speed * 3 / 4)
                        // sep += (d / dist) * push
                        let denom = (min_dist as i128) * (dist as i128) * 4;
                        let num_scale = (overlap as i128) * (max_speed as i128) * 3;
                        sep_x += ((dx as i128 * num_scale) / denom) as i64;
                        sep_z += ((dz as i128 * num_scale) / denom) as i64;
                    }
                }
            });

            let mut vx = desired_vx + sep_x;
            let mut vz = desired_vz + sep_z;

            // Wading drag in shallow water (60% speed).
            if let Some(sample) = terrain.sample_surface(cur) {
                if sample.water_depth() > 0 {
                    vx = (vx * 60) / 100;
                    vz = (vz * 60) / 100;
                }
            }

            // Clamp velocity magnitude to max_speed.
            let vel_sq = (vx.unsigned_abs() as u128).pow(2) + (vz.unsigned_abs() as u128).pow(2);
            let max_speed_sq = (max_speed as u128) * (max_speed as u128);
            if vel_sq > max_speed_sq && max_speed > 0 {
                let vel_len = isqrt_u128(vel_sq).max(1) as i128;
                vx = ((vx as i128 * max_speed as i128) / vel_len) as i64;
                vz = ((vz as i128 * max_speed as i128) / vel_len) as i64;
            }

            let step_x = vx / tick_hz;
            let step_z = vz / tick_hz;
            let candidate = WorldPos::new(cur.x + step_x, cur.y, cur.z + step_z);

            if terrain.is_walkable(candidate, radius) {
                let ground_y = terrain
                    .sample_surface(candidate)
                    .map_or(candidate.y, |s| s.ground_y);
                self.entities.positions[i] = WorldPos::new(candidate.x, ground_y, candidate.z);
                self.entities.velocities[i] = WorldVel::new(vx as i32, 0, vz as i32);
                if control_mode != ControlMode::Possessed && (vx != 0 || vz != 0) {
                    self.entities.yaws[i] = atan2_bam16(vz, vx);
                }
            } else {
                self.entities.velocities[i] = WorldVel::ZERO;
            }
        }
    }

    /// Deterministic FNV-1a 64-bit state digest over seed, config, clock, RNG,
    /// `terrain_edits`, and all active `EntityTable` columns (zero `f32` bits).
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };

        // Seed & integer SimConfig
        mix(&mut h, &self.seed.to_le_bytes());
        mix(&mut h, &self.config.tick_hz.to_le_bytes());
        mix(&mut h, &self.config.ticks_per_day.to_le_bytes());
        mix(&mut h, &self.config.days_per_year.to_le_bytes());
        mix(&mut h, &self.config.arrival_tolerance_units.to_le_bytes());
        match self.config.topology {
            SurfaceTopology::FlatPlane => mix(&mut h, &[0u8]),
            SurfaceTopology::CubeSpherePlanet { radius_mm } => {
                mix(&mut h, &[1u8]);
                mix(&mut h, &radius_mm.to_le_bytes());
            }
        }
        mix(&mut h, &self.config.sector_size_fp.to_le_bytes());

        // Clock & RNG
        mix(&mut h, &self.clock.tick.to_le_bytes());
        mix(&mut h, &self.clock.start_tick_offset.to_le_bytes());
        mix(&mut h, &self.rng.state().to_le_bytes());

        // Terrain edits
        self.terrain_edits.hash_into(&mut h);

        // All authoritative EntityTable columns for active slots
        for i in 0..self.entities.capacity_len() {
            if !self.entities.alive[i] {
                continue;
            }
            mix(&mut h, &(i as u32).to_le_bytes());
            mix(&mut h, &self.entities.generations[i].to_le_bytes());
            mix(&mut h, &self.entities.archetype_ids[i].0.to_le_bytes());
            mix(&mut h, &self.entities.factions[i].0.to_le_bytes());
            match self.entities.owners[i] {
                OwnerId::None => mix(&mut h, &[0u8]),
                OwnerId::Faction(f) => {
                    mix(&mut h, &[1u8]);
                    mix(&mut h, &f.0.to_le_bytes());
                }
                OwnerId::Entity(eid) => {
                    mix(&mut h, &[2u8]);
                    mix(&mut h, &eid.index.to_le_bytes());
                    mix(&mut h, &eid.generation.to_le_bytes());
                }
            }
            mix(&mut h, &self.entities.flags[i].0.to_le_bytes());
            let p = self.entities.positions[i];
            mix(&mut h, &p.x.to_le_bytes());
            mix(&mut h, &p.y.to_le_bytes());
            mix(&mut h, &p.z.to_le_bytes());
            let v = self.entities.velocities[i];
            mix(&mut h, &v.x.to_le_bytes());
            mix(&mut h, &v.y.to_le_bytes());
            mix(&mut h, &v.z.to_le_bytes());
            mix(&mut h, &self.entities.yaws[i].0.to_le_bytes());
            match self.entities.move_targets[i] {
                None => mix(&mut h, &[0u8]),
                Some(t) => {
                    mix(&mut h, &[1u8]);
                    mix(&mut h, &t.x.to_le_bytes());
                    mix(&mut h, &t.y.to_le_bytes());
                    mix(&mut h, &t.z.to_le_bytes());
                }
            }
            mix(&mut h, &self.entities.max_speeds_units_s[i].to_le_bytes());
            mix(&mut h, &self.entities.radii_units[i].to_le_bytes());
            let sec = self.entities.sector_ids[i];
            mix(&mut h, &[sec.face]);
            mix(&mut h, &sec.gx.to_le_bytes());
            mix(&mut h, &sec.gz.to_le_bytes());
            mix(&mut h, &[self.entities.control_modes[i] as u8]);
            mix(&mut h, &[self.entities.avatar_stances[i] as u8]);
            match self.entities.direct_inputs[i] {
                None => mix(&mut h, &[0u8]),
                Some(di) => {
                    mix(&mut h, &[1u8]);
                    mix(&mut h, &di.move_dir_q15[0].to_le_bytes());
                    mix(&mut h, &di.move_dir_q15[1].to_le_bytes());
                    mix(&mut h, &di.aim_yaw.0.to_le_bytes());
                    mix(&mut h, &[di.primary_act as u8, di.secondary_act as u8]);
                }
            }
        }
        h
    }

    /// Convenience helper to query an entity's world position by [`SimEntityId`].
    pub fn entity_position(&self, id: SimEntityId) -> Option<WorldPos> {
        self.entities.slot_of(id).map(|i| self.entities.positions[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        clock::Season,
        command::ArchetypeId,
        terrain_query::{
            FlatTerrainQuery,
            GeologyTerrainQuery,
        },
    };
    use world_geo::{
        Bam16,
        ProceduralGeology,
        TerrainEditOp,
    };

    #[test]
    fn deterministic_lockstep_mixed_command_replay_1000_ticks() {
        let run = || {
            let terrain = FlatTerrainQuery::bounded(2 * FIXED_SCALE, 200 * FIXED_SCALE);
            let mut world = SimWorld::new(0x1234_5678_ABCD_EF01, SimConfig::default());

            world.enqueue_command(
                0,
                FactionId(1),
                SimCommand::SpawnEntity {
                    archetype_id: ArchetypeId::COMMAND_UNIT,
                    pos: WorldPos::ZERO,
                    yaw: Bam16::ZERO,
                    flags: EntityFlags::MOBILE,
                    max_speed_units_s: 6 * FIXED_SCALE as i32,
                    radius_units: FIXED_SCALE as i32 / 2,
                },
            );
            world.enqueue_command(
                0,
                FactionId(1),
                SimCommand::SpawnEntity {
                    archetype_id: ArchetypeId::WORKER_UNIT,
                    pos: WorldPos::new(410, 0, 205),
                    yaw: Bam16::ZERO,
                    flags: EntityFlags::MOBILE,
                    max_speed_units_s: (9 * FIXED_SCALE as i32) / 2,
                    radius_units: (45 * FIXED_SCALE as i32) / 100,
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
                    target: WorldPos::from_meters(18.75, 0.0, -11.3),
                },
            );
            world.enqueue_command(
                20,
                FactionId(1),
                SimCommand::PlaceStructure {
                    archetype_id: ArchetypeId::STRUCTURE_STOCKPILE,
                    pos: WorldPos::from_meters(5.3, 0.0, 4.8),
                    yaw: Bam16::ZERO,
                    snap_grid_fp: Some(FIXED_SCALE),
                },
            );
            // Switch unit 0 to Possessed, drive it via DirectInput, then release to Autonomous.
            let cmd_id = SimEntityId {
                index: 0,
                generation: 0,
            };
            world.enqueue_command(
                50,
                FactionId(1),
                SimCommand::SetControlMode {
                    entity_id: cmd_id,
                    mode: ControlMode::Possessed,
                },
            );
            for t in 51..100 {
                world.enqueue_command(
                    t,
                    FactionId(1),
                    SimCommand::DirectInput {
                        entity_id: cmd_id,
                        move_dir_q15: [Q15_ONE as i16, 0],
                        aim_yaw: Bam16::QUARTER_TURN,
                        primary_act: t == 60,
                        secondary_act: false,
                    },
                );
            }
            world.enqueue_command(
                100,
                FactionId(1),
                SimCommand::SetControlMode {
                    entity_id: cmd_id,
                    mode: ControlMode::Autonomous,
                },
            );
            world.enqueue_command(
                120,
                FactionId(1),
                SimCommand::ApplyTerrainEdit(TerrainEditOp::CraterImpact {
                    center: WorldPos::from_whole_meters(30, 0, 15),
                    radius_fp: 8 * FIXED_SCALE,
                    depth_fp: 4 * FIXED_SCALE,
                    rim_height_fp: FIXED_SCALE,
                }),
            );

            for _ in 0..1_000 {
                world.step(&terrain);
            }
            (world.state_hash(), world)
        };

        let (hash_a, world_a) = run();
        let (hash_b, _world_b) = run();
        assert_eq!(
            hash_a, hash_b,
            "identical seed + mixed command log must produce bit-identical state hashes"
        );
        assert_eq!(world_a.clock.tick, 1_000);
        assert_eq!(world_a.entities.active_count(), 3);
        assert_eq!(world_a.terrain_edits.len(), 1);
        assert_eq!(world_a.entities.control_modes[0], ControlMode::Autonomous);
        assert_eq!(world_a.entities.direct_inputs[0], None);
    }

    #[test]
    fn terrain_edit_crater_changes_geology_and_state_hash() {
        let geology = ProceduralGeology::default();
        let mut world_a = SimWorld::new(77, SimConfig::default());
        let mut world_b = SimWorld::new(77, SimConfig::default());

        world_b.enqueue_command(
            0,
            FactionId(1),
            SimCommand::ApplyTerrainEdit(TerrainEditOp::CraterImpact {
                center: WorldPos::from_whole_meters(40, 0, 10),
                radius_fp: 10 * FIXED_SCALE,
                depth_fp: 5 * FIXED_SCALE,
                rim_height_fp: 2 * FIXED_SCALE,
            }),
        );

        {
            let edits_a = world_a.terrain_edits.clone();
            let t_a = GeologyTerrainQuery::new(&geology, &edits_a);
            world_a.step(&t_a);
        }
        {
            let edits_clone = world_b.terrain_edits.clone();
            let t_b = GeologyTerrainQuery::new(&geology, &edits_clone);
            world_b.step(&t_b);
        }

        assert_ne!(world_a.state_hash(), world_b.state_hash());
        let sample_a = geology
            .sample_surface(WorldPos::from_whole_meters(40, 0, 10), &world_a.terrain_edits)
            .unwrap();
        let sample_b = geology
            .sample_surface(WorldPos::from_whole_meters(40, 0, 10), &world_b.terrain_edits)
            .unwrap();
        assert!(sample_b.ground_y < sample_a.ground_y);
    }

    #[test]
    fn spatial_hash_2000_unit_separation_is_deterministic_and_converges() {
        let run = || {
            let terrain = FlatTerrainQuery::bounded(0, 500 * FIXED_SCALE);
            let mut world = SimWorld::new(0x2000_CAFE, SimConfig::default());
            let radius = (35 * FIXED_SCALE as i32) / 100; // 0.35 m (min_dist = 0.70 m)
            let speed = 5 * FIXED_SCALE as i32;

            // Spawn 2,000 crowded/overlapping mobile units in a tight 20m x 20m cluster.
            for idx in 0..2_000i64 {
                let gx = (idx % 40) - 20;
                let gz = (idx / 40) - 25;
                let pos = WorldPos::new(gx * (FIXED_SCALE / 2), 0, gz * (FIXED_SCALE / 2));
                world.enqueue_command(
                    0,
                    FactionId(1),
                    SimCommand::SpawnEntity {
                        archetype_id: ArchetypeId::WORKER_UNIT,
                        pos,
                        yaw: Bam16::ZERO,
                        flags: EntityFlags::MOBILE,
                        max_speed_units_s: speed,
                        radius_units: radius,
                    },
                );
            }

            for _ in 0..100 {
                world.step(&terrain);
            }
            (world.state_hash(), world)
        };

        let (hash_a, world_a) = run();
        let (hash_b, _) = run();
        assert_eq!(hash_a, hash_b, "2,000-unit SpatialHashGrid separation must be bit-identical");
        assert_eq!(world_a.entities.active_count(), 2_000);

        // Verify units spread out significantly from initial tight 0.5m spacing toward ~1.0m separation.
        let mut min_dist_sq = u128::MAX;
        for i in 0..200 {
            for j in (i + 1)..200 {
                let d_sq = world_a.entities.positions[i]
                    .distance_xz_sq_u128(world_a.entities.positions[j]);
                if d_sq < min_dist_sq {
                    min_dist_sq = d_sq;
                }
            }
        }
        let min_dist = (world_a.entities.radii_units[0] as u128) * 2;
        assert!(
            min_dist_sq >= (min_dist * min_dist) / 2,
            "units should separate cleanly from initial overlap, min_dist_sq={min_dist_sq}"
        );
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
                pos: WorldPos::ZERO,
                yaw: Bam16::ZERO,
                flags: EntityFlags::MOBILE,
                max_speed_units_s: 5 * FIXED_SCALE as i32,
                radius_units: (4 * FIXED_SCALE as i32) / 10,
            },
        );
        world.enqueue_command(
            0,
            FactionId(1),
            SimCommand::PlaceStructure {
                archetype_id: ArchetypeId::STRUCTURE_HOUSE,
                pos: WorldPos::from_meters(3.37, 0.0, -2.61),
                yaw: Bam16::ZERO,
                snap_grid_fp: None,
            },
        );
        world.enqueue_command(
            0,
            FactionId(1),
            SimCommand::PlaceStructure {
                archetype_id: ArchetypeId::STRUCTURE_STOCKPILE,
                pos: WorldPos::from_meters(3.37, 0.0, -2.61),
                yaw: Bam16::ZERO,
                snap_grid_fp: Some(FIXED_SCALE),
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
        assert_eq!(free_pos, WorldPos::from_meters(3.37, 0.0, -2.61));
        assert_eq!(snapped_pos, WorldPos::from_whole_meters(3, 0, -3));

        let target = WorldPos::from_meters(7.42, 0.0, 5.18);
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
            final_pos.distance_fp(target) < (FIXED_SCALE as u64 / 4),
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
