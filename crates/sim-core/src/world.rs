//! Zero-float deterministic simulation world (`SimWorld`), tick loop,
//! `SpatialHashGrid` separation, and FNV-1a state hashing.

use serde::{
    Deserialize,
    Serialize,
};
use world_geo::{
    fixed_math::{
        atan2_bam16,
        isqrt_u128,
        sin_cos_q15,
        FIXED_SCALE,
        Q15_ONE,
    },
    Bam16,
    SubstrateKind,
    SurfaceTopology,
    SurfaceWearMap,
    TerrainEditLog,
    TerrainEditOp,
    WorldPos,
    WorldVel,
    DEFAULT_SECTOR_SIZE_M,
};

use crate::{
    archetype::{
        ArchetypeCategory,
        ArchetypeRegistry,
        ItemKind,
        RecipeId,
    },
    behavior::{
        dist_sq_xz,
        hash_worker_jobs,
        WorkerJobState,
        WorkerJobTable,
        WorkerTask,
        CART_TRAIL_DIST_FP,
        HAND_CRAFT_PILE_RANGE_SQ,
        INTERACT_RANGE_SQ,
    },
    clock::{
        CycleMultipliers,
        SimClock,
    },
    command::{
        ArchetypeId,
        CommandLog,
        FactionId,
        SimCommand,
        StampedCommand,
    },
    contracts::{
        ContractKind,
        ContractLedger,
    },
    economy::{
        push_merged_stack,
        ConstructionSiteState,
        DepositEcologyState,
        EconomyState,
        GroundPileState,
        Inventory,
        ItemStack,
        MassConservationError,
        ProductionState,
    },
    entity::{
        snap_to_grid,
        AvatarStance,
        ControlMode,
        DirectInputState,
        EntityFlags,
        EntityLifecycle,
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

/// Reason a construction blueprint placement was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlacementInvalidReason {
    NotBuildable,
    OutOfBounds,
    BlockedWater,
    BlockedSteepSlope,
    DryAquifer,
    BarrenSoil,
}

impl PlacementInvalidReason {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotBuildable => "Blocked: Not Buildable",
            Self::OutOfBounds => "Blocked: Out of Bounds",
            Self::BlockedWater => "Blocked: Water",
            Self::BlockedSteepSlope => "Blocked: Steep Slope",
            Self::DryAquifer => "Blocked: Dry Aquifer",
            Self::BarrenSoil => "Blocked: Barren Soil",
        }
    }
}

/// Authoritative deterministic placement check shared by `SimCommand::PlaceBlueprint`,
/// blueprint ghost previews, and UI pending-blueprint projection.
pub fn validate_blueprint_placement(
    registry: &ArchetypeRegistry,
    terrain: &dyn TerrainQuery,
    archetype_id: ArchetypeId,
    pos: WorldPos,
    snap_grid_fp: Option<i64>,
    p0_compat_mode: bool,
) -> Result<WorldPos, PlacementInvalidReason> {
    let Some(arch) = registry.archetype(archetype_id) else {
        return Err(PlacementInvalidReason::NotBuildable);
    };
    let Some(spec) = arch.build_spec.as_ref() else {
        return Err(PlacementInvalidReason::NotBuildable);
    };

    let mut placed = snap_to_grid(pos, snap_grid_fp);
    let Some(center_sample) = terrain.sample_surface(placed) else {
        return Err(PlacementInvalidReason::OutOfBounds);
    };
    placed.y = center_sample.ground_y;

    let hx = arch.footprint_half_extents_fp[0].abs();
    let hy = arch.footprint_half_extents_fp[1].abs();
    let hz = arch.footprint_half_extents_fp[2].abs();
    let half_extents = WorldPos::new(hx, hy, hz);

    let probes = [
        placed,
        WorldPos::new(placed.x - hx, placed.y, placed.z - hz),
        WorldPos::new(placed.x + hx, placed.y, placed.z - hz),
        WorldPos::new(placed.x - hx, placed.y, placed.z + hz),
        WorldPos::new(placed.x + hx, placed.y, placed.z + hz),
    ];
    let mut min_y = i64::MAX;
    let mut max_y = i64::MIN;
    for p in probes {
        let Some(s) = terrain.sample_surface(p) else {
            return Err(PlacementInvalidReason::OutOfBounds);
        };
        if s.water_depth() > 0 {
            return Err(PlacementInvalidReason::BlockedWater);
        }
        if s.ground_y < min_y {
            min_y = s.ground_y;
        }
        if s.ground_y > max_y {
            max_y = s.ground_y;
        }
    }
    if max_y - min_y > 2 * FIXED_SCALE
        || !terrain.can_place_footprint(placed, half_extents)
    {
        return Err(PlacementInvalidReason::BlockedSteepSlope);
    }

    if !p0_compat_mode {
        if archetype_id == ArchetypeId::WELL
            || spec.requires_water_table_max_q8.is_some()
        {
            if center_sample.substrate == SubstrateKind::Granite
                || center_sample.water_table_depth_q8 > 4096
            {
                return Err(PlacementInvalidReason::DryAquifer);
            }
        }
        if let Some(min_soil) = spec.requires_min_soil_depth_q8 {
            if center_sample.soil_depth_q8 < min_soil {
                return Err(PlacementInvalidReason::BarrenSoil);
            }
        }
    }

    Ok(placed)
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
    pub registry: ArchetypeRegistry,
    pub surface_wear: SurfaceWearMap,
    pub economy: EconomyState,
    pub contracts: ContractLedger,
    pub worker_jobs: WorkerJobTable,
    /// When `true` (set only by `build_p0_lockstep_world()`), `state_hash()` runs the exact `P0`
    /// byte sequence (`0x94119e1ba1ce9a8d`).
    pub p0_compat_mode: bool,
    #[serde(skip)]
    spatial_hash: SpatialHashGrid,
    #[serde(skip)]
    resource_grid: SpatialHashGrid,
    #[serde(skip)]
    pile_grid: SpatialHashGrid,
    #[serde(skip)]
    stockpile_grid: SpatialHashGrid,
    #[serde(skip)]
    stockpile_slots: Vec<u32>,
    #[serde(skip)]
    available_source_item_counts: [u32; 16],
    #[serde(skip)]
    unclaimed_contracts: Vec<(
        crate::contracts::ContractId,
        ContractKind,
        WorldPos,
        i64,
        bool,
    )>,
    #[serde(skip)]
    well_emitters: Vec<(WorldPos, i64, u8)>,
    #[serde(skip)]
    prev_positions: Vec<WorldPos>,
}

impl SimWorld {
    pub fn new(
        seed: u64,
        config: SimConfig,
    ) -> Self {
        let clock = SimClock::new(
            config.tick_hz,
            config.ticks_per_day,
            config.days_per_year,
        );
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
            registry: ArchetypeRegistry::default_p1(),
            surface_wear: SurfaceWearMap::new(),
            economy: EconomyState::default(),
            contracts: ContractLedger::default(),
            worker_jobs: WorkerJobTable::default(),
            p0_compat_mode: false,
            spatial_hash: SpatialHashGrid::default(),
            resource_grid: SpatialHashGrid::new(16 * FIXED_SCALE),
            pile_grid: SpatialHashGrid::new(16 * FIXED_SCALE),
            stockpile_grid: SpatialHashGrid::new(32 * FIXED_SCALE),
            stockpile_slots: Vec::new(),
            available_source_item_counts: [0; 16],
            unclaimed_contracts: Vec::new(),
            well_emitters: Vec::new(),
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

    /// Read-only view of commands still queued in [`CommandLog`].
    #[inline]
    pub fn pending_commands(&self) -> &[StampedCommand] {
        self.commands.pending_commands()
    }

    /// Return `true` if `target_id` is a valid target for an economic `ContextualOrder`
    /// (handcart, active harvestable deposit, ground pile, construction site, production
    /// building/workbench, or public stockpile).
    pub fn is_economic_order_target(
        &self,
        target_id: SimEntityId,
    ) -> bool {
        let Some(slot) = self.entities.slot_of(target_id) else {
            return false;
        };
        let tarch = self.entities.archetype_ids[slot];
        let lc = self.entities.lifecycles[slot];
        if tarch == ArchetypeId::HANDCART {
            return true;
        }
        if lc == EntityLifecycle::Active
            && self
                .economy
                .deposit_ecology
                .get(&target_id)
                .is_some_and(|d| {
                    d.remaining_yields.iter().any(|&(_, rem)| rem > 0)
                })
        {
            return true;
        }
        if self.economy.ground_piles.contains_key(&target_id)
            || self.economy.construction_sites.contains_key(&target_id)
            || self.economy.production.contains_key(&target_id)
        {
            return true;
        }
        self.registry
            .archetype(tarch)
            .and_then(|a| a.storage_spec)
            .is_some_and(|s| s.is_public_stockpile)
    }

    /// Advance the simulation by exactly one fixed deterministic tick (zero float ops).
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

        if !self.p0_compat_mode {
            // 3. Build O(N) spatial lookup grids once per tick.
            self.rebuild_economy_spatial_grids();

            // 4. Process Possessed LMB/E/Q interactions.
            self.step_possessed_actions(terrain);

            // 5. Reconcile Day-1 ContractLedger and step staggered O(N) worker AI.
            self.contracts.reconcile(
                &self.entities,
                &self.economy,
                &self.registry,
                current_tick,
            );
            self.unclaimed_contracts.clear();
            for (&cid, entry) in &self.contracts.entries {
                if entry.claimed_by.is_none() {
                    self.unclaimed_contracts.push((
                        cid,
                        entry.kind,
                        entry.target_pos,
                        (entry.priority as i64) * 10,
                        false,
                    ));
                }
            }
            self.step_worker_jobs(terrain, current_tick);

            // 6. Advance production buildings & pure-integer u128 ecology growth.
            self.step_production_and_ecology(terrain, current_tick);

            // 7. Periodic SurfaceWearMap decay every 400 ticks.
            if current_tick > 0 && current_tick % 400 == 0 {
                self.surface_wear.decay_step(1);
            }
        }

        // 8. Update sector IDs and step free-moving mobile units with SpatialHashGrid separation.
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
                            if !self.p0_compat_mode {
                                if self.entities.control_modes[slot]
                                    == ControlMode::Autonomous
                                {
                                    let fi = self
                                        .economy
                                        .faction_influence
                                        .entry(self.entities.factions[slot])
                                        .or_default();
                                    if fi.direct_squad_members.len()
                                        < fi.retinue_cap as usize
                                    {
                                        self.entities.control_modes[slot] =
                                            ControlMode::DirectSquad;
                                        if !fi
                                            .direct_squad_members
                                            .contains(&id)
                                        {
                                            fi.direct_squad_members.push(id);
                                        }
                                    }
                                }
                                self.contracts.release_claims_for_worker(
                                    id,
                                    &mut self.economy,
                                );
                                self.worker_jobs.insert(
                                    id,
                                    WorkerJobState {
                                        task: WorkerTask::Idle,
                                        last_assigned_tick: self.clock.tick,
                                    },
                                );
                            }
                            self.entities.move_targets[slot] = Some(target);
                        }
                    }
                }
            },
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
                        flags: EntityFlags::STATIONARY
                            .union(EntityFlags::STRUCTURE),
                        pos: placed,
                        yaw,
                        max_speed_units_s: 0,
                        radius_units: FIXED_SCALE as i32,
                        sector_id,
                        control_mode: ControlMode::Autonomous,
                        avatar_stance: AvatarStance::HoldAndGuard,
                    });
                }
            },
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
                let id = self.entities.spawn(EntitySpawnSpec {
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
                if !self.p0_compat_mode {
                    self.init_entity_economy_tables(id, archetype_id);
                }
            },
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
                    None =>
                        (self
                            .clock
                            .tick
                            .saturating_add(self.clock.start_tick_offset))
                            % tpd,
                };
                let target_calendar = (cur_year_zero * dpy + target_day) * tpd
                    + target_tick_in_day;
                let ticks_per_year = dpy * tpd;
                let mut adjusted = target_calendar;
                while adjusted < self.clock.tick {
                    adjusted = adjusted.saturating_add(ticks_per_year);
                }
                self.clock.start_tick_offset = adjusted - self.clock.tick;
                self.multipliers = self.clock.multipliers();
            },
            SimCommand::DirectInput {
                entity_id,
                move_dir_q15,
                aim_yaw,
                primary_act,
                secondary_act,
            } =>
                if let Some(slot) = self.entities.slot_of(entity_id) {
                    if self.entities.control_modes[slot]
                        == ControlMode::Possessed
                    {
                        let prev = self.entities.direct_inputs[slot]
                            .unwrap_or_default();
                        self.entities.direct_inputs[slot] =
                            Some(DirectInputState {
                                move_dir_q15,
                                aim_yaw,
                                primary_act,
                                secondary_act,
                                interact_act: prev.interact_act,
                                drop_act: prev.drop_act,
                            });
                        self.entities.move_targets[slot] = None;
                        self.entities.yaws[slot] = aim_yaw;
                    }
                },
            SimCommand::PossessedAction {
                entity_id,
                interact_act,
                drop_act,
            } =>
                if let Some(slot) = self.entities.slot_of(entity_id) {
                    if self.entities.control_modes[slot]
                        == ControlMode::Possessed
                    {
                        let mut st = self.entities.direct_inputs[slot]
                            .unwrap_or_default();
                        st.interact_act |= interact_act;
                        st.drop_act |= drop_act;
                        self.entities.direct_inputs[slot] = Some(st);
                    }
                },
            SimCommand::SetControlMode { entity_id, mode } => {
                if let Some(slot) = self.entities.slot_of(entity_id) {
                    let prev_mode = self.entities.control_modes[slot];
                    self.entities.control_modes[slot] = mode;
                    if !self.p0_compat_mode {
                        let faction = self.entities.factions[slot];
                        if prev_mode == ControlMode::DirectSquad
                            && mode != ControlMode::DirectSquad
                        {
                            if let Some(fi) =
                                self.economy.faction_influence.get_mut(&faction)
                            {
                                fi.direct_squad_members
                                    .retain(|&m| m != entity_id);
                            }
                        } else if mode == ControlMode::DirectSquad
                            && prev_mode != ControlMode::DirectSquad
                        {
                            let fi = self
                                .economy
                                .faction_influence
                                .entry(faction)
                                .or_default();
                            if fi.direct_squad_members.len()
                                < fi.retinue_cap as usize
                                && !fi.direct_squad_members.contains(&entity_id)
                            {
                                fi.direct_squad_members.push(entity_id);
                            }
                        }
                        if mode == ControlMode::Possessed {
                            self.contracts.release_claims_for_worker(
                                entity_id,
                                &mut self.economy,
                            );
                            self.worker_jobs.insert(
                                entity_id,
                                WorkerJobState {
                                    task: WorkerTask::Idle,
                                    last_assigned_tick: self.clock.tick,
                                },
                            );
                        }
                    }
                    if prev_mode == ControlMode::Possessed
                        && mode != ControlMode::Possessed
                    {
                        self.entities.direct_inputs[slot] = None;
                        match self.entities.avatar_stances[slot] {
                            AvatarStance::HoldAndGuard => {
                                self.entities.move_targets[slot] = None;
                                self.entities.velocities[slot] = WorldVel::ZERO;
                            },
                            AvatarStance::SelfCareAndLocalLead
                            | AvatarStance::FollowActiveOrder => {},
                        }
                    }
                }
            },
            SimCommand::SetAvatarStance { entity_id, stance } => {
                if let Some(slot) = self.entities.slot_of(entity_id) {
                    self.entities.avatar_stances[slot] = stance;
                }
            },
            SimCommand::ApplyTerrainEdit(op) => {
                self.terrain_edits.push(op);
            },
            SimCommand::PlaceBlueprint {
                archetype_id,
                pos,
                yaw,
                snap_grid_fp,
            } => {
                if let Ok(placed) = validate_blueprint_placement(
                    &self.registry,
                    terrain,
                    archetype_id,
                    pos,
                    snap_grid_fp,
                    self.p0_compat_mode,
                ) {
                    if let Some(arch) = self.registry.archetype(archetype_id) {
                        if let Some(spec) = arch.build_spec.clone() {
                            let radius_fp = arch.radius_fp as i32;
                            let sector_id = self.config.topology.sector_id_of(
                                placed,
                                self.config.sector_size_fp,
                            );
                            let site_id =
                                self.entities.spawn(EntitySpawnSpec {
                                    archetype_id,
                                    faction,
                                    owner: OwnerId::Faction(faction),
                                    flags: EntityFlags::STATIONARY
                                        .union(EntityFlags::STRUCTURE),
                                    pos: placed,
                                    yaw,
                                    max_speed_units_s: 0,
                                    radius_units: radius_fp,
                                    sector_id,
                                    control_mode: ControlMode::Autonomous,
                                    avatar_stance: AvatarStance::HoldAndGuard,
                                });
                            if let Some(slot) = self.entities.slot_of(site_id) {
                                self.entities.lifecycles[slot] =
                                    EntityLifecycle::Blueprint;
                            }
                            self.economy.construction_sites.insert(
                                site_id,
                                ConstructionSiteState {
                                    target_archetype: archetype_id,
                                    required: spec.costs,
                                    delivered: Vec::new(),
                                    reserved_incoming: Default::default(),
                                    work_done_ticks: 0,
                                    work_total_ticks: spec.work_ticks,
                                    pad_flattened: false,
                                    prioritized: false,
                                },
                            );
                        }
                    }
                }
            },
            SimCommand::CancelConstruction { site_id } => {
                if let Some(slot) = self.entities.slot_of(site_id) {
                    let pos = self.entities.positions[slot];
                    let sector_id = self.entities.sector_ids[slot];
                    let has_delivered = self
                        .economy
                        .construction_sites
                        .get(&site_id)
                        .is_some_and(|s| !s.delivered.is_empty());
                    if has_delivered {
                        let pile_id = self.entities.spawn(EntitySpawnSpec {
                            archetype_id: ArchetypeId::GROUND_PILE,
                            faction: FactionId(0),
                            owner: OwnerId::None,
                            flags: EntityFlags::STATIONARY
                                .union(EntityFlags::GROUND_PILE),
                            pos,
                            yaw: world_geo::Bam16::ZERO,
                            max_speed_units_s: 0,
                            radius_units: (FIXED_SCALE as i32) / 3,
                            sector_id,
                            control_mode: ControlMode::Autonomous,
                            avatar_stance: AvatarStance::HoldAndGuard,
                        });
                        let _ = self
                            .economy
                            .cancel_construction_spill(site_id, pile_id);
                    } else {
                        self.economy.construction_sites.remove(&site_id);
                    }
                    self.entities.despawn(site_id);
                }
            },
            SimCommand::CraftHandRecipe { unit_id, recipe_id } => {
                if let Some(slot) = self.entities.slot_of(unit_id) {
                    if self
                        .registry
                        .recipe(recipe_id)
                        .is_some_and(|r| r.is_hand_craft)
                    {
                        let pos = self.entities.positions[slot];
                        let mut nearby_piles = Vec::new();
                        for (&pid, pile) in &self.economy.ground_piles {
                            if pile.stacks.is_empty() {
                                continue;
                            }
                            if let Some(pslot) = self.entities.slot_of(pid) {
                                if dist_sq_xz(
                                    pos,
                                    self.entities.positions[pslot],
                                ) <= HAND_CRAFT_PILE_RANGE_SQ
                                {
                                    nearby_piles.push(pid);
                                }
                            }
                        }
                        let _ = self.economy.execute_hand_craft(
                            &self.registry,
                            unit_id,
                            recipe_id,
                            &nearby_piles,
                            None,
                        );
                        // Despawn any emptied ground piles.
                        for pid in nearby_piles {
                            if self
                                .economy
                                .ground_piles
                                .get(&pid)
                                .is_some_and(|p| p.stacks.is_empty())
                            {
                                self.economy.ground_piles.remove(&pid);
                                self.entities.despawn(pid);
                            }
                        }
                    }
                }
            },
            SimCommand::SetBuildingRecipe {
                building_id,
                recipe_id,
            } => {
                if self.entities.slot_of(building_id).is_some()
                    && self.registry.recipe(recipe_id).is_some()
                {
                    if let Some(prod) =
                        self.economy.production.get_mut(&building_id)
                    {
                        prod.active_recipe = Some(recipe_id);
                        prod.progress_ticks = 0;
                    }
                }
            },
            SimCommand::RepairTool {
                unit_id,
                workbench_id,
            } => {
                if let (Some(uslot), Some(wslot)) = (
                    self.entities.slot_of(unit_id),
                    self.entities.slot_of(workbench_id),
                ) {
                    let upos = self.entities.positions[uslot];
                    let wpos = self.entities.positions[wslot];
                    if dist_sq_xz(upos, wpos) <= INTERACT_RANGE_SQ {
                        self.try_repair_unit_tool_near_workbench(
                            unit_id,
                            workbench_id,
                        );
                    } else {
                        self.contracts.release_claims_for_worker(
                            unit_id,
                            &mut self.economy,
                        );
                        self.worker_jobs.insert(
                            unit_id,
                            WorkerJobState {
                                task: WorkerTask::RepairingAtWorkbench {
                                    workbench_id,
                                },
                                last_assigned_tick: self.clock.tick,
                            },
                        );
                        self.entities.move_targets[uslot] = Some(wpos);
                    }
                }
            },
            SimCommand::ContextualOrder {
                mut unit_ids,
                target_entity,
                target_pos,
            } => {
                unit_ids.sort();
                unit_ids.dedup();
                self.handle_contextual_order(
                    &unit_ids,
                    target_entity,
                    target_pos,
                );
            },
        }
    }

    fn step_movement(
        &mut self,
        terrain: &dyn TerrainQuery,
    ) {
        let len = self.entities.capacity_len();
        if len == 0 {
            return;
        }
        let tick_hz = (self.config.tick_hz as i64).max(1);
        let tol = self.config.arrival_tolerance_units.max(0) as u64;
        let tol_sq = (tol as u128) * (tol as u128);

        // Reuse scratch buffer for deterministic simultaneous separation.
        self.prev_positions.clear();
        self.prev_positions
            .extend_from_slice(&self.entities.positions);

        // Build deterministic SpatialHashGrid over all alive entities.
        self.spatial_hash.clear();
        for (i, &pos) in self.prev_positions.iter().enumerate() {
            if self.entities.alive[i] {
                self.spatial_hash.insert(pos, i as u32);
            }
        }
        self.spatial_hash.finalize();

        for i in 0..len {
            if !self.entities.alive[i] || self.entities.flags[i].is_stationary()
            {
                continue;
            }

            let cur = self.prev_positions[i];
            let base_max_speed =
                self.entities.max_speeds_units_s[i].max(0) as i64;
            let mut has_hitched_cart = false;
            let max_speed = if !self.p0_compat_mode {
                let id = self.entities.id_at(i);
                let mut road_bonus_pm = self
                    .registry
                    .archetype(self.entities.archetype_ids[i])
                    .and_then(|a| a.mobility_spec)
                    .map_or(0, |m| m.road_bonus_permille as i64);
                if let Some(eid) = id {
                    if self
                        .economy
                        .equipment
                        .get(&eid)
                        .and_then(|e| e.hitched_cart)
                        .is_some()
                    {
                        has_hitched_cart = true;
                        road_bonus_pm = road_bonus_pm.max(350);
                    }
                }
                let wear = self.surface_wear.get_wear_q8(cur) as i64;
                (base_max_speed * (1000 + (road_bonus_pm * wear) / 255)) / 1000
            } else {
                base_max_speed
            };
            let radius = self.entities.radii_units[i];
            let control_mode = self.entities.control_modes[i];

            let mut desired_vx: i64 = 0;
            let mut desired_vz: i64 = 0;

            if control_mode == ControlMode::Possessed {
                if let Some(input) = self.entities.direct_inputs[i] {
                    let ix = input.move_dir_q15[0] as i64;
                    let iz = input.move_dir_q15[1] as i64;
                    let mag_sq = (ix.unsigned_abs() as u128)
                        * (ix.unsigned_abs() as u128)
                        + (iz.unsigned_abs() as u128)
                            * (iz.unsigned_abs() as u128);
                    let mag = isqrt_u128(mag_sq);
                    if mag > 0 {
                        let denom = if mag > Q15_ONE as u64 {
                            mag as i128
                        } else {
                            Q15_ONE as i128
                        };
                        desired_vx =
                            ((ix as i128 * max_speed as i128) / denom) as i64;
                        desired_vz =
                            ((iz as i128 * max_speed as i128) / denom) as i64;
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
                    desired_vx =
                        ((dx as i128 * speed as i128) / dist as i128) as i64;
                    desired_vz =
                        ((dz as i128 * speed as i128) / dist as i128) as i64;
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
                let min_dist = (radius as i64
                    + self.entities.radii_units[j] as i64)
                    .max(1);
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
                            },
                            _ => {
                                sep_x -= dir * push_mag;
                                sep_z += dir * push_mag;
                            },
                        }
                    } else {
                        let dist = isqrt_u128(d_sq).max(1) as i64;
                        let overlap = min_dist - dist;
                        // push = (overlap / min_dist) * (max_speed * 3 / 4)
                        // sep += (d / dist) * push
                        let denom = (min_dist as i128) * (dist as i128) * 4;
                        let num_scale =
                            (overlap as i128) * (max_speed as i128) * 3;
                        sep_x += ((dx as i128 * num_scale) / denom) as i64;
                        sep_z += ((dz as i128 * num_scale) / denom) as i64;
                    }
                }
            });

            let mut vx = desired_vx + sep_x;
            let mut vz = desired_vz + sep_z;

            if vx != 0 || vz != 0 {
                // Wading drag in shallow water (60% speed).
                if let Some(sample) = terrain.sample_surface(cur) {
                    if sample.water_depth() > 0 {
                        vx = (vx * 60) / 100;
                        vz = (vz * 60) / 100;
                    }
                }

                // Clamp velocity magnitude to max_speed.
                let vel_sq = (vx.unsigned_abs() as u128).pow(2)
                    + (vz.unsigned_abs() as u128).pow(2);
                let max_speed_sq = (max_speed as u128) * (max_speed as u128);
                if vel_sq > max_speed_sq && max_speed > 0 {
                    let vel_len = isqrt_u128(vel_sq).max(1) as i128;
                    vx = ((vx as i128 * max_speed as i128) / vel_len) as i64;
                    vz = ((vz as i128 * max_speed as i128) / vel_len) as i64;
                }
            }

            let step_x = vx / tick_hz;
            let step_z = vz / tick_hz;
            if step_x == 0
                && step_z == 0
                && self.clock.tick > 1
                && self.terrain_edits.is_empty()
            {
                self.entities.velocities[i] =
                    WorldVel::new(vx as i32, 0, vz as i32);
                continue;
            }
            let candidate =
                WorldPos::new(cur.x + step_x, cur.y, cur.z + step_z);

            if terrain.is_walkable(candidate, radius) {
                let ground_y = terrain
                    .sample_surface(candidate)
                    .map_or(candidate.y, |s| s.ground_y);
                let new_pos = WorldPos::new(candidate.x, ground_y, candidate.z);
                self.entities.positions[i] = new_pos;
                self.entities.velocities[i] =
                    WorldVel::new(vx as i32, 0, vz as i32);
                if control_mode != ControlMode::Possessed
                    && (vx != 0 || vz != 0)
                {
                    self.entities.yaws[i] = atan2_bam16(vz, vx);
                }
                if !self.p0_compat_mode {
                    if (vx != 0 || vz != 0)
                        && (self.clock.tick + i as u64) % 4 == 0
                    {
                        let wear_delta = if has_hitched_cart { 3 } else { 1 };
                        self.surface_wear.add_wear(new_pos, wear_delta);
                    }
                    if has_hitched_cart {
                        if let Some(eid) = self.entities.id_at(i) {
                            if let Some(cart_id) = self
                                .economy
                                .equipment
                                .get(&eid)
                                .and_then(|e| e.hitched_cart)
                            {
                                if let Some(cslot) =
                                    self.entities.slot_of(cart_id)
                                {
                                    let yaw = self.entities.yaws[i];
                                    let (sin_q15, cos_q15) = sin_cos_q15(yaw);
                                    let cx = new_pos.x
                                        - (cos_q15 as i64 * CART_TRAIL_DIST_FP)
                                            / Q15_ONE as i64;
                                    let cz = new_pos.z
                                        - (sin_q15 as i64 * CART_TRAIL_DIST_FP)
                                            / Q15_ONE as i64;
                                    let cprobe =
                                        WorldPos::new(cx, new_pos.y, cz);
                                    let cy = terrain
                                        .sample_surface(cprobe)
                                        .map_or(new_pos.y, |s| s.ground_y);
                                    self.entities.positions[cslot] =
                                        WorldPos::new(cx, cy, cz);
                                    self.entities.yaws[cslot] = yaw;
                                }
                            }
                        }
                    }
                }
            } else {
                self.entities.velocities[i] = WorldVel::ZERO;
            }
        }
    }

    /// Deterministic FNV-1a 64-bit state digest over seed, config, clock, RNG,
    /// `terrain_edits`, and all active `EntityTable` columns (zero float bits).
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
            },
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
                },
                OwnerId::Entity(eid) => {
                    mix(&mut h, &[2u8]);
                    mix(&mut h, &eid.index.to_le_bytes());
                    mix(&mut h, &eid.generation.to_le_bytes());
                },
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
                },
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
                    mix(
                        &mut h,
                        &[di.primary_act as u8, di.secondary_act as u8],
                    );
                    if !self.p0_compat_mode {
                        mix(
                            &mut h,
                            &[di.interact_act as u8, di.drop_act as u8],
                        );
                    }
                },
            }
            if !self.p0_compat_mode {
                mix(&mut h, &[self.entities.lifecycles[i] as u8]);
            }
        }

        if !self.p0_compat_mode {
            mix(&mut h, &self.registry.registry_hash().to_le_bytes());
            h = self.surface_wear.fnv1a_mix(h);
            self.economy.hash_into(|bytes| mix(&mut h, bytes));
            self.contracts.hash_into(|bytes| mix(&mut h, bytes));
            hash_worker_jobs(&self.worker_jobs, |bytes| mix(&mut h, bytes));
            self.commands.hash_into(|bytes| mix(&mut h, bytes));
        }
        h
    }

    /// Despawn an entity while conserving all physical items and detaching hitch links.
    ///
    /// Any items held in `storage`, `equipment.equipped_tool`, `production` buffers, or
    /// `construction_sites.delivered` are spilled into a physical `GROUND_PILE` at the
    /// entity's position so `verify_mass_conservation()` remains exact.
    pub fn despawn_entity_conserved(
        &mut self,
        id: SimEntityId,
    ) -> bool {
        let Some(slot) = self.entities.slot_of(id) else {
            return false;
        };
        let pos = self.entities.positions[slot];
        let sector_id = self.entities.sector_ids[slot];

        // Detach hitch links on both sides.
        if let Some(eq) = self.economy.equipment.get(&id).cloned() {
            if let Some(cart_id) = eq.hitched_cart {
                if let Some(cart_eq) = self.economy.equipment.get_mut(&cart_id)
                {
                    cart_eq.hitch_owner = None;
                }
            }
            if let Some(owner_id) = eq.hitch_owner {
                if let Some(owner_eq) =
                    self.economy.equipment.get_mut(&owner_id)
                {
                    owner_eq.hitched_cart = None;
                }
            }
        }

        let mut spilled: Vec<ItemStack> = Vec::new();
        if let Some(inv) = self.economy.storage.remove(&id) {
            for s in inv.slots {
                push_merged_stack(&mut spilled, s);
            }
        }
        if let Some(eq) = self.economy.equipment.remove(&id) {
            if let Some(tool) = eq.equipped_tool {
                push_merged_stack(&mut spilled, tool);
            }
        }
        if let Some(prod) = self.economy.production.remove(&id) {
            for s in prod.input_buffer {
                push_merged_stack(&mut spilled, s);
            }
            for s in prod.output_buffer {
                push_merged_stack(&mut spilled, s);
            }
        }
        if let Some(site) = self.economy.construction_sites.remove(&id) {
            for s in site.delivered {
                push_merged_stack(&mut spilled, s);
            }
        }
        if let Some(pile) = self.economy.ground_piles.remove(&id) {
            for s in pile.stacks {
                push_merged_stack(&mut spilled, s);
            }
        }
        self.economy.deposit_ecology.remove(&id);
        self.contracts
            .release_claims_for_worker(id, &mut self.economy);
        self.worker_jobs.remove(&id);
        for fi in self.economy.faction_influence.values_mut() {
            fi.direct_squad_members.retain(|&m| m != id);
        }

        if !spilled.is_empty() {
            let pile_id = self.entities.spawn(EntitySpawnSpec {
                archetype_id: ArchetypeId::GROUND_PILE,
                faction: FactionId(0),
                owner: OwnerId::None,
                flags: EntityFlags::STATIONARY.union(EntityFlags::GROUND_PILE),
                pos,
                yaw: world_geo::Bam16::ZERO,
                max_speed_units_s: 0,
                radius_units: (FIXED_SCALE as i32) / 3,
                sector_id,
                control_mode: ControlMode::Autonomous,
                avatar_stance: AvatarStance::HoldAndGuard,
            });
            self.economy.ground_piles.insert(
                pile_id,
                GroundPileState {
                    stacks: spilled,
                    dragged_by: None,
                    decay_ticks_remaining: None,
                },
            );
        }

        self.entities.despawn(id)
    }

    /// Verify exact integer mass conservation across `MassLedger` and all live physical holdings.
    #[inline]
    pub fn verify_mass_conservation(
        &self
    ) -> Result<(), MassConservationError> {
        self.economy.verify_mass_conservation()
    }

    /// Convenience helper to query an entity's world position by [`SimEntityId`].
    pub fn entity_position(
        &self,
        id: SimEntityId,
    ) -> Option<WorldPos> {
        self.entities
            .slot_of(id)
            .map(|i| self.entities.positions[i])
    }

    pub fn init_entity_economy_tables(
        &mut self,
        id: SimEntityId,
        archetype_id: ArchetypeId,
    ) {
        let Some(arch) = self.registry.archetype(archetype_id).cloned() else {
            return;
        };
        if let Some(ss) = arch.storage_spec {
            self.economy
                .storage
                .entry(id)
                .or_insert_with(|| Inventory::new(ss.max_slots, ss.max_mass));
        }
        if arch.category == ArchetypeCategory::Unit
            || arch.mobility_spec.is_some_and(|m| m.hitchable)
        {
            self.economy.equipment.entry(id).or_default();
        }
        if let Some(hs) = arch.harvest_spec {
            self.economy.deposit_ecology.entry(id).or_insert_with(|| {
                DepositEcologyState {
                    remaining_yields: hs.yields,
                    growth_accum_units: 0,
                    fruit_regrow_ticks: 0,
                }
            });
        }
        if let Some(ps) = arch.production_spec {
            if !ps.is_hand_craft {
                let default_recipe = if ps.is_farm_crop {
                    Some(RecipeId::CULTIVATE_GRAIN_FROM_GRAIN)
                } else if ps.is_well_pump {
                    Some(RecipeId::DRAW_WELL_WATER)
                } else {
                    None
                };
                self.economy.production.entry(id).or_insert_with(|| {
                    ProductionState {
                        active_recipe: default_recipe,
                        input_buffer: Vec::new(),
                        output_buffer: Vec::new(),
                        progress_ticks: 0,
                        assigned_workers: Vec::new(),
                        craft_quota: None,
                    }
                });
            }
        }
    }

    fn rebuild_economy_spatial_grids(&mut self) {
        self.resource_grid.clear();
        self.pile_grid.clear();
        self.stockpile_grid.clear();
        self.stockpile_slots.clear();
        self.available_source_item_counts = [0; 16];
        self.well_emitters.clear();

        let len = self.entities.capacity_len();
        for i in 0..len {
            if !self.entities.alive[i] {
                continue;
            }
            let pos = self.entities.positions[i];
            let arch_id = self.entities.archetype_ids[i];
            let lc = self.entities.lifecycles[i];
            if arch_id == ArchetypeId::GROUND_PILE {
                if let Some(id) = self.entities.id_at(i) {
                    if let Some(pile) = self.economy.ground_piles.get(&id) {
                        if !pile.stacks.is_empty() {
                            self.pile_grid.insert(pos, i as u32);
                            for s in &pile.stacks {
                                let idx = s.item().as_u16() as usize;
                                if idx < 16 {
                                    self.available_source_item_counts[idx] =
                                        self.available_source_item_counts[idx]
                                            .saturating_add(s.amount());
                                }
                            }
                        }
                    }
                }
            } else if lc == EntityLifecycle::Active {
                if let Some(arch) = self.registry.archetype(arch_id) {
                    if arch.harvest_spec.is_some() {
                        if let Some(id) = self.entities.id_at(i) {
                            if self
                                .economy
                                .deposit_ecology
                                .get(&id)
                                .is_some_and(|d| !d.remaining_yields.is_empty())
                            {
                                self.resource_grid.insert(pos, i as u32);
                            }
                        }
                    }
                    if arch.storage_spec.is_some_and(|s| s.is_public_stockpile)
                    {
                        self.stockpile_grid.insert(pos, i as u32);
                        self.stockpile_slots.push(i as u32);
                        if let Some(id) = self.entities.id_at(i) {
                            if let Some(inv) = self.economy.storage.get(&id) {
                                for item in ItemKind::ALL {
                                    let avail = inv.available_to_take(item);
                                    if avail > 0 {
                                        let idx = item.as_u16() as usize;
                                        self.available_source_item_counts
                                            [idx] = self
                                            .available_source_item_counts[idx]
                                            .saturating_add(avail);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(em) = arch.emitter_spec {
                        if em.moisture_floor_q8 > 0
                            && em.moisture_aura_radius_fp > 0
                        {
                            let radius = em
                                .moisture_aura_radius_fp
                                .max(10 * FIXED_SCALE);
                            let floor = em.moisture_floor_q8.max(160);
                            self.well_emitters.push((pos, radius, floor));
                        }
                    }
                }
            }
        }
        self.resource_grid.finalize();
        self.pile_grid.finalize();
        self.stockpile_grid.finalize();
    }

    fn find_nearest_stockpile(
        &self,
        pos: WorldPos,
    ) -> Option<SimEntityId> {
        let mut best: Option<(u128, SimEntityId)> = None;
        self.stockpile_grid.for_each_neighbor_3x3(pos, |slot_u32| {
            let slot = slot_u32 as usize;
            if let Some(id) = self.entities.id_at(slot) {
                let d2 = dist_sq_xz(pos, self.entities.positions[slot]);
                if best.is_none_or(|(bd, bid)| (d2, id) < (bd, bid)) {
                    best = Some((d2, id));
                }
            }
        });
        if best.is_some() {
            return best.map(|(_, id)| id);
        }
        // Fallback deterministic scan over active stockpiles if > 48m away.
        for &slot_u32 in &self.stockpile_slots {
            let i = slot_u32 as usize;
            if let Some(id) = self.entities.id_at(i) {
                let d2 = dist_sq_xz(pos, self.entities.positions[i]);
                if best.is_none_or(|(bd, bid)| (d2, id) < (bd, bid)) {
                    best = Some((d2, id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    fn find_nearest_source_with_item(
        &self,
        pos: WorldPos,
        item: ItemKind,
    ) -> Option<(SimEntityId, bool)> {
        if self.available_source_item_counts[item.as_u16() as usize] == 0 {
            return None;
        }
        // Returns (source_id, is_ground_pile).
        let mut best: Option<(u128, SimEntityId, bool)> = None;
        self.pile_grid.for_each_neighbor_3x3(pos, |slot_u32| {
            let slot = slot_u32 as usize;
            if let Some(id) = self.entities.id_at(slot) {
                if self.economy.ground_piles.get(&id).is_some_and(|p| {
                    p.stacks.iter().any(|s| s.item() == item && s.amount() > 0)
                }) {
                    let d2 = dist_sq_xz(pos, self.entities.positions[slot]);
                    if best.is_none_or(|(bd, bid, _)| (d2, id) < (bd, bid)) {
                        best = Some((d2, id, true));
                    }
                }
            }
        });
        self.stockpile_grid.for_each_neighbor_3x3(pos, |slot_u32| {
            let slot = slot_u32 as usize;
            if let Some(id) = self.entities.id_at(slot) {
                if self
                    .economy
                    .storage
                    .get(&id)
                    .is_some_and(|inv| inv.available_to_take(item) > 0)
                {
                    let d2 = dist_sq_xz(pos, self.entities.positions[slot]);
                    if best.is_none_or(|(bd, bid, _)| (d2, id) < (bd, bid)) {
                        best = Some((d2, id, false));
                    }
                }
            }
        });
        if best.is_some() {
            return best.map(|(_, id, is_pile)| (id, is_pile));
        }
        // Fallback scan for distant sources.
        for (&pid, pile) in &self.economy.ground_piles {
            if pile
                .stacks
                .iter()
                .any(|s| s.item() == item && s.amount() > 0)
            {
                if let Some(slot) = self.entities.slot_of(pid) {
                    let d2 = dist_sq_xz(pos, self.entities.positions[slot]);
                    if best.is_none_or(|(bd, bid, _)| (d2, pid) < (bd, bid)) {
                        best = Some((d2, pid, true));
                    }
                }
            }
        }
        for &slot_u32 in &self.stockpile_slots {
            let i = slot_u32 as usize;
            if let Some(id) = self.entities.id_at(i) {
                if self
                    .economy
                    .storage
                    .get(&id)
                    .is_some_and(|inv| inv.available_to_take(item) > 0)
                {
                    let d2 = dist_sq_xz(pos, self.entities.positions[i]);
                    if best.is_none_or(|(bd, bid, _)| (d2, id) < (bd, bid)) {
                        best = Some((d2, id, false));
                    }
                }
            }
        }
        best.map(|(_, id, is_pile)| (id, is_pile))
    }

    fn spawn_or_merge_ground_pile(
        &mut self,
        pos: WorldPos,
        stack: ItemStack,
        terrain: &dyn TerrainQuery,
    ) {
        if stack.amount() == 0 {
            return;
        }
        // Merge into an existing GroundPile within 1.0 m if present.
        let one_m_sq = (FIXED_SCALE as u128) * (FIXED_SCALE as u128);
        let mut target_pile: Option<SimEntityId> = None;
        self.pile_grid.for_each_neighbor_3x3(pos, |slot_u32| {
            let slot = slot_u32 as usize;
            if let Some(pid) = self.entities.id_at(slot) {
                if dist_sq_xz(pos, self.entities.positions[slot]) <= one_m_sq {
                    if target_pile.is_none_or(|cur| pid < cur) {
                        target_pile = Some(pid);
                    }
                }
            }
        });
        if let Some(pid) = target_pile {
            let pile = self.economy.ground_piles.entry(pid).or_default();
            push_merged_stack(&mut pile.stacks, stack);
            return;
        }
        let mut spawn_pos = pos;
        if let Some(sample) = terrain.sample_surface(spawn_pos) {
            spawn_pos.y = sample.ground_y;
        }
        let sector_id = self
            .config
            .topology
            .sector_id_of(spawn_pos, self.config.sector_size_fp);
        let pile_id = self.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::GROUND_PILE,
            faction: FactionId(0),
            owner: OwnerId::None,
            flags: EntityFlags::STATIONARY.union(EntityFlags::GROUND_PILE),
            pos: spawn_pos,
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: (FIXED_SCALE as i32) / 3,
            sector_id,
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        self.economy.ground_piles.insert(
            pile_id,
            GroundPileState {
                stacks: vec![stack],
                dragged_by: None,
                decay_ticks_remaining: None,
            },
        );
    }

    fn try_repair_unit_tool_near_workbench(
        &mut self,
        unit_id: SimEntityId,
        workbench_id: SimEntityId,
    ) -> bool {
        let mut sources = vec![unit_id, workbench_id];
        if let Some(slot) = self.entities.slot_of(workbench_id) {
            if let Some(sp) =
                self.find_nearest_stockpile(self.entities.positions[slot])
            {
                sources.push(sp);
            }
        }
        for src in sources {
            if self
                .economy
                .repair_equipped_tool(&self.registry, unit_id, src)
                .is_ok()
            {
                return true;
            }
        }
        false
    }

    fn step_possessed_actions(
        &mut self,
        terrain: &dyn TerrainQuery,
    ) {
        let len = self.entities.capacity_len();
        for i in 0..len {
            if !self.entities.alive[i]
                || self.entities.control_modes[i] != ControlMode::Possessed
            {
                continue;
            }
            let Some(mut di) = self.entities.direct_inputs[i] else {
                continue;
            };
            let Some(unit_id) = self.entities.id_at(i) else {
                continue;
            };
            let pos = self.entities.positions[i];

            if di.drop_act {
                di.drop_act = false;
                self.entities.direct_inputs[i] = Some(di);
                if let Some(inv) = self.economy.storage.get_mut(&unit_id) {
                    if let Some(stack) = inv.slots.pop() {
                        self.spawn_or_merge_ground_pile(pos, stack, terrain);
                    }
                }
            }

            if di.interact_act {
                di.interact_act = false;
                self.entities.direct_inputs[i] = Some(di);
                self.handle_possessed_interact(unit_id, pos);
            }

            if di.primary_act {
                self.handle_possessed_primary(unit_id, pos, terrain);
            }
        }
    }

    fn handle_possessed_interact(
        &mut self,
        unit_id: SimEntityId,
        pos: WorldPos,
    ) {
        // Find nearest interactable within INTERACT_RANGE_SQ (2.8m).
        let mut best_pile: Option<(u128, SimEntityId)> = None;
        self.pile_grid.for_each_neighbor_3x3(pos, |slot_u32| {
            let slot = slot_u32 as usize;
            if let Some(pid) = self.entities.id_at(slot) {
                let d2 = dist_sq_xz(pos, self.entities.positions[slot]);
                if d2 <= INTERACT_RANGE_SQ
                    && best_pile.is_none_or(|(bd, bid)| (d2, pid) < (bd, bid))
                {
                    best_pile = Some((d2, pid));
                }
            }
        });
        if let Some((_, pile_id)) = best_pile {
            let items: Vec<(ItemKind, u32)> = self
                .economy
                .ground_piles
                .get(&pile_id)
                .map(|p| {
                    p.stacks.iter().map(|s| (s.item(), s.amount())).collect()
                })
                .unwrap_or_default();
            let cart_id = self
                .economy
                .equipment
                .get(&unit_id)
                .and_then(|e| e.hitched_cart);
            for (item, amt) in items {
                let taken = self.economy.transfer_pile_to_storage(
                    &self.registry,
                    pile_id,
                    unit_id,
                    item,
                    amt,
                );
                let rem = amt.saturating_sub(taken);
                if rem > 0 {
                    if let Some(cid) = cart_id {
                        self.economy.transfer_pile_to_storage(
                            &self.registry,
                            pile_id,
                            cid,
                            item,
                            rem,
                        );
                    }
                }
            }
            if self
                .economy
                .ground_piles
                .get(&pile_id)
                .is_some_and(|p| p.stacks.is_empty())
            {
                self.economy.ground_piles.remove(&pile_id);
                self.entities.despawn(pile_id);
            }
            return;
        }

        // Check nearest Handcart, ConstructionSite, Production building, or Stockpile within 2.8m.
        let mut best_other: Option<(u128, SimEntityId)> = None;
        for j in 0..self.entities.capacity_len() {
            if !self.entities.alive[j] {
                continue;
            }
            let Some(tid) = self.entities.id_at(j) else {
                continue;
            };
            if tid == unit_id {
                continue;
            }
            let arch_id = self.entities.archetype_ids[j];
            let is_interactable = arch_id == ArchetypeId::HANDCART
                || self.economy.construction_sites.contains_key(&tid)
                || self.economy.production.contains_key(&tid)
                || self
                    .registry
                    .archetype(arch_id)
                    .and_then(|a| a.storage_spec)
                    .is_some_and(|s| s.is_public_stockpile);
            if !is_interactable {
                continue;
            }
            let d2 = dist_sq_xz(pos, self.entities.positions[j]);
            if d2 <= INTERACT_RANGE_SQ
                && best_other.is_none_or(|(bd, bid)| (d2, tid) < (bd, bid))
            {
                best_other = Some((d2, tid));
            }
        }

        let Some((_, tid)) = best_other else {
            return;
        };
        let Some(tslot) = self.entities.slot_of(tid) else {
            return;
        };
        if self.entities.archetype_ids[tslot] == ArchetypeId::HANDCART {
            self.toggle_hitch_cart(unit_id, tid);
            return;
        }
        if self.economy.construction_sites.contains_key(&tid) {
            self.deposit_carried_to_construction(unit_id, tid);
            return;
        }
        if self.economy.production.contains_key(&tid) {
            self.deposit_carried_to_production(unit_id, tid);
            self.economy.transfer_production_output_to_storage(
                &self.registry,
                tid,
                unit_id,
            );
            return;
        }
        // Public stockpile: deposit non-tool resources, or withdraw if carrying none.
        let non_tools: Vec<(ItemKind, u32)> = self
            .economy
            .storage
            .get(&unit_id)
            .map(|inv| {
                inv.slots
                    .iter()
                    .filter(|s| !s.item().is_tool())
                    .map(|s| (s.item(), s.amount()))
                    .collect()
            })
            .unwrap_or_default();
        if !non_tools.is_empty() {
            for (item, amt) in non_tools {
                let _ = self.economy.transfer_storage_to_storage(
                    &self.registry,
                    unit_id,
                    tid,
                    item,
                    amt,
                );
            }
        } else if let Some(first) = self
            .economy
            .storage
            .get(&tid)
            .and_then(|inv| inv.slots.first().copied())
        {
            let take = first.amount().min(4);
            let _ = self.economy.transfer_storage_to_storage(
                &self.registry,
                tid,
                unit_id,
                first.item(),
                take,
            );
        }
    }

    fn toggle_hitch_cart(
        &mut self,
        unit_id: SimEntityId,
        cart_id: SimEntityId,
    ) {
        let cur_cart = self
            .economy
            .equipment
            .get(&unit_id)
            .and_then(|e| e.hitched_cart);
        if cur_cart == Some(cart_id) {
            if let Some(ueq) = self.economy.equipment.get_mut(&unit_id) {
                ueq.hitched_cart = None;
            }
            if let Some(ceq) = self.economy.equipment.get_mut(&cart_id) {
                ceq.hitch_owner = None;
            }
        } else if cur_cart.is_none()
            && self
                .economy
                .equipment
                .get(&cart_id)
                .and_then(|e| e.hitch_owner)
                .is_none()
        {
            self.economy
                .equipment
                .entry(unit_id)
                .or_default()
                .hitched_cart = Some(cart_id);
            self.economy
                .equipment
                .entry(cart_id)
                .or_default()
                .hitch_owner = Some(unit_id);
        }
    }

    fn deposit_carried_to_construction(
        &mut self,
        unit_id: SimEntityId,
        site_id: SimEntityId,
    ) {
        let mut carriers = vec![unit_id];
        if let Some(cid) = self
            .economy
            .equipment
            .get(&unit_id)
            .and_then(|e| e.hitched_cart)
        {
            carriers.push(cid);
        }
        let needed: Vec<(ItemKind, u32)> = self
            .economy
            .construction_sites
            .get(&site_id)
            .map(|site| {
                site.required
                    .iter()
                    .filter_map(|&(item, req)| {
                        let del: u32 = site
                            .delivered
                            .iter()
                            .filter(|s| s.item() == item)
                            .map(|s| s.amount())
                            .sum();
                        let miss = req.saturating_sub(del);
                        if miss > 0 {
                            Some((item, miss))
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (item, mut miss) in needed {
            for &carrier in &carriers {
                if miss == 0 {
                    break;
                }
                let avail = self
                    .economy
                    .storage
                    .get(&carrier)
                    .map_or(0, |inv| inv.count_of(item));
                let take = avail.min(miss);
                if take > 0
                    && self
                        .economy
                        .deliver_to_construction(carrier, site_id, item, take)
                        .is_ok()
                {
                    miss -= take;
                }
            }
        }
    }

    fn deposit_carried_to_production(
        &mut self,
        unit_id: SimEntityId,
        building_id: SimEntityId,
    ) {
        let needed: Vec<(ItemKind, u32)> = self
            .economy
            .production
            .get(&building_id)
            .and_then(|prod| {
                let rec = self.registry.recipe(prod.active_recipe?)?;
                Some(
                    rec.inputs
                        .iter()
                        .filter_map(|&(item, req)| {
                            let have: u32 = prod
                                .input_buffer
                                .iter()
                                .filter(|s| s.item() == item)
                                .map(|s| s.amount())
                                .sum();
                            let miss = req.saturating_sub(have);
                            if miss > 0 {
                                Some((item, miss))
                            } else {
                                None
                            }
                        })
                        .collect(),
                )
            })
            .unwrap_or_default();
        for (item, miss) in needed {
            let avail = self
                .economy
                .storage
                .get(&unit_id)
                .map_or(0, |inv| inv.count_of(item));
            let take = avail.min(miss);
            if take > 0 {
                let _ = self.economy.deliver_to_production_input(
                    unit_id,
                    building_id,
                    item,
                    take,
                );
            }
        }
    }

    fn handle_possessed_primary(
        &mut self,
        unit_id: SimEntityId,
        pos: WorldPos,
        terrain: &dyn TerrainQuery,
    ) {
        // 1. Prefer nearest ConstructionSite within 2.8m.
        let mut best_site: Option<(u128, SimEntityId)> = None;
        for &site_id in self.economy.construction_sites.keys() {
            if let Some(slot) = self.entities.slot_of(site_id) {
                let d2 = dist_sq_xz(pos, self.entities.positions[slot]);
                if d2 <= INTERACT_RANGE_SQ
                    && best_site
                        .is_none_or(|(bd, bid)| (d2, site_id) < (bd, bid))
                {
                    best_site = Some((d2, site_id));
                }
            }
        }
        if let Some((_, site_id)) = best_site {
            self.deposit_carried_to_construction(unit_id, site_id);
            let all_delivered =
                self.economy.construction_sites.get(&site_id).is_some_and(
                    |site| {
                        site.required.iter().all(|&(item, req)| {
                            let del: u32 = site
                                .delivered
                                .iter()
                                .filter(|s| s.item() == item)
                                .map(|s| s.amount())
                                .sum();
                            del >= req
                        })
                    },
                );
            if all_delivered {
                self.apply_construction_work_tick(site_id, 1, terrain);
            }
            return;
        }

        // 2. Otherwise find nearest harvestable node within 2.8m.
        let mut best_node: Option<(u128, SimEntityId)> = None;
        self.resource_grid.for_each_neighbor_3x3(pos, |slot_u32| {
            let slot = slot_u32 as usize;
            if let Some(nid) = self.entities.id_at(slot) {
                let d2 = dist_sq_xz(pos, self.entities.positions[slot]);
                if d2 <= INTERACT_RANGE_SQ
                    && best_node.is_none_or(|(bd, bid)| (d2, nid) < (bd, bid))
                {
                    best_node = Some((d2, nid));
                }
            }
        });
        if let Some((_, node_id)) = best_node {
            let mut progress =
                match self.worker_jobs.get(&unit_id).map(|j| j.task) {
                    Some(WorkerTask::HarvestingNode {
                        node_id: prev_n,
                        progress_ticks,
                        ..
                    }) if prev_n == node_id => progress_ticks,
                    _ => 0,
                };
            let done = self.advance_harvest_node(
                unit_id,
                node_id,
                &mut progress,
                terrain,
            );
            self.worker_jobs.insert(
                unit_id,
                WorkerJobState {
                    task: if done {
                        WorkerTask::Idle
                    } else {
                        WorkerTask::HarvestingNode {
                            node_id,
                            progress_ticks: progress,
                            auto_haul: false,
                            contract_id: None,
                        }
                    },
                    last_assigned_tick: self.clock.tick,
                },
            );
        }
    }

    fn advance_harvest_node(
        &mut self,
        worker_id: SimEntityId,
        node_id: SimEntityId,
        progress: &mut u32,
        _terrain: &dyn TerrainQuery,
    ) -> bool {
        let Some(nslot) = self.entities.slot_of(node_id) else {
            return true;
        };
        if self.entities.lifecycles[nslot] != EntityLifecycle::Active {
            return true;
        }
        let arch_id = self.entities.archetype_ids[nslot];
        let Some(arch) = self.registry.archetype(arch_id).cloned() else {
            return true;
        };
        let Some(hs) = arch.harvest_spec else {
            return true;
        };
        if self
            .economy
            .deposit_ecology
            .get(&node_id)
            .is_none_or(|d| d.remaining_yields.is_empty())
        {
            return true;
        }

        let mut speed_pm: u32 = hs.bare_hand_speed_permille as u32;
        let mut used_tool = false;
        if let Some(req_tc) = hs.required_tool {
            let tool = self
                .economy
                .equipment
                .get(&worker_id)
                .and_then(|e| e.equipped_tool);
            if let Some(t) = tool {
                if let Some(tdef) = self.registry.item(t.item()) {
                    if tdef.tool_class == Some(req_tc) && !t.is_broken_tool() {
                        speed_pm = tdef
                            .effective_work_speed_permille(t.durability())
                            as u32;
                        used_tool = true;
                    }
                }
            }
            if !used_tool && !hs.allow_bare_hand {
                return true;
            }
        }
        if speed_pm == 0 {
            speed_pm = 1000;
        }

        *progress = progress.saturating_add(speed_pm);
        let threshold = hs.work_ticks.saturating_mul(1000);
        if *progress < threshold {
            return false;
        }

        // Harvest completed! Mint yields into worker storage -> hitched cart -> GroundPile.
        let node_pos = self.entities.positions[nslot];
        let yields: Vec<(ItemKind, u32)> = self
            .economy
            .deposit_ecology
            .get(&node_id)
            .map(|d| {
                if arch_id == ArchetypeId::IRON_OUTCROP
                    || arch_id == ArchetypeId::STONE_OUTCROP
                {
                    // Mine 2 units per swing cycle on finite outcrops until exhausted.
                    d.remaining_yields
                        .iter()
                        .map(|&(k, rem)| (k, rem.min(2)))
                        .collect()
                } else {
                    d.remaining_yields.clone()
                }
            })
            .unwrap_or_default();

        let cart_id = self
            .economy
            .equipment
            .get(&worker_id)
            .and_then(|e| e.hitched_cart);

        for (item, amt) in yields {
            // Try worker storage first, then hitched cart, then a GroundPile at node_pos.
            let target_storage =
                if self.economy.storage.get(&worker_id).is_some_and(|inv| {
                    inv.current_mass(&self.registry) < inv.max_mass
                }) {
                    Some(worker_id)
                } else {
                    cart_id
                };

            let mut fallback_pile = None;
            let res = self.economy.harvest_from_deposit(
                &self.registry,
                node_id,
                item,
                amt,
                target_storage,
                None,
            );
            if res.is_err() {
                // Spawn a GroundPile at node_pos for fallback.
                let sector_id = self
                    .config
                    .topology
                    .sector_id_of(node_pos, self.config.sector_size_fp);
                let pid = self.entities.spawn(EntitySpawnSpec {
                    archetype_id: ArchetypeId::GROUND_PILE,
                    faction: FactionId(0),
                    owner: OwnerId::None,
                    flags: EntityFlags::STATIONARY
                        .union(EntityFlags::GROUND_PILE),
                    pos: node_pos,
                    yaw: Bam16::ZERO,
                    max_speed_units_s: 0,
                    radius_units: (FIXED_SCALE as i32) / 3,
                    sector_id,
                    control_mode: ControlMode::Autonomous,
                    avatar_stance: AvatarStance::HoldAndGuard,
                });
                self.economy.ground_piles.insert(
                    pid,
                    GroundPileState {
                        stacks: Vec::new(),
                        dragged_by: None,
                        decay_ticks_remaining: None,
                    },
                );
                fallback_pile = Some(pid);
                let _ = self.economy.harvest_from_deposit(
                    &self.registry,
                    node_id,
                    item,
                    amt,
                    None,
                    fallback_pile,
                );
            }
            let _ = fallback_pile;
        }

        if used_tool {
            self.economy.apply_tool_wear(worker_id, 1);
        }

        let is_empty = self
            .economy
            .deposit_ecology
            .get(&node_id)
            .is_some_and(|d| d.remaining_yields.is_empty());

        if is_empty {
            if let Some(dep_arch) = hs.depleted_archetype {
                self.entities.archetype_ids[nslot] = dep_arch;
                if dep_arch == ArchetypeId::EXHAUSTED_VEIN {
                    self.entities.lifecycles[nslot] =
                        EntityLifecycle::Exhausted;
                } else if dep_arch == ArchetypeId::TREE_STUMP {
                    if let Some(stump_hs) = self
                        .registry
                        .archetype(ArchetypeId::TREE_STUMP)
                        .and_then(|a| a.harvest_spec.as_ref())
                    {
                        self.economy.deposit_ecology.insert(
                            node_id,
                            DepositEcologyState {
                                remaining_yields: stump_hs.yields.clone(),
                                growth_accum_units: 0,
                                fruit_regrow_ticks: 0,
                            },
                        );
                    }
                }
            } else if arch.ecology_spec.is_some_and(|e| !e.is_finite) {
                if let Some(dep) =
                    self.economy.deposit_ecology.get_mut(&node_id)
                {
                    dep.growth_accum_units = 0;
                }
            } else {
                self.economy.deposit_ecology.remove(&node_id);
                self.entities.despawn(node_id);
            }
            true
        } else {
            *progress = 0;
            // Continue harvesting multi-yield nodes unless worker storage is full.
            self.economy.storage.get(&worker_id).is_some_and(|inv| {
                inv.current_mass(&self.registry) >= inv.max_mass
            })
        }
    }

    fn apply_construction_work_tick(
        &mut self,
        site_id: SimEntityId,
        work_ticks: u32,
        terrain: &dyn TerrainQuery,
    ) {
        let Some(slot) = self.entities.slot_of(site_id) else {
            return;
        };
        let pos = self.entities.positions[slot];
        let yaw = self.entities.yaws[slot];
        let target_arch = self.entities.archetype_ids[slot];

        let (need_flatten, hx, hz) = {
            let Some(site) = self.economy.construction_sites.get(&site_id)
            else {
                return;
            };
            let arch = self.registry.archetype(site.target_archetype);
            let fp = arch
                .map_or([FIXED_SCALE, FIXED_SCALE, FIXED_SCALE], |a| {
                    a.footprint_half_extents_fp
                });
            let flatten = arch
                .and_then(|a| a.build_spec.as_ref())
                .is_some_and(|b| b.flatten_pad);
            (!site.pad_flattened && flatten, fp[0], fp[2])
        };

        if let Some(site) = self.economy.construction_sites.get_mut(&site_id) {
            if !site.pad_flattened {
                site.pad_flattened = true;
                self.entities.lifecycles[slot] =
                    EntityLifecycle::UnderConstruction;
                if need_flatten {
                    self.terrain_edits.push(TerrainEditOp::FlattenPad {
                        center: pos,
                        half_extents_fp: [hx, hz],
                        target_y: pos.y,
                        yaw,
                    });
                    self.surface_wear.set_footprint_wear_min(pos, [hx, hz], 96);

                    // Clear overlapping Scatter / TREE_SAPLING / TREE_STUMP inside footprint.
                    let edge_pos =
                        WorldPos::new(pos.x + hx + FIXED_SCALE, pos.y, pos.z);
                    let mut to_clear = Vec::new();
                    for j in 0..self.entities.capacity_len() {
                        if !self.entities.alive[j] {
                            continue;
                        }
                        let Some(oid) = self.entities.id_at(j) else {
                            continue;
                        };
                        if oid == site_id {
                            continue;
                        }
                        let oarch = self.entities.archetype_ids[j];
                        let is_clearable = oarch == ArchetypeId::LOOSE_STONE
                            || oarch == ArchetypeId::FALLEN_BRANCH
                            || oarch == ArchetypeId::REEDS
                            || oarch == ArchetypeId::TREE_SAPLING
                            || oarch == ArchetypeId::TREE_STUMP;
                        if !is_clearable {
                            continue;
                        }
                        let opos = self.entities.positions[j];
                        if (opos.x - pos.x).abs() <= hx
                            && (opos.z - pos.z).abs() <= hz
                        {
                            to_clear.push(oid);
                        }
                    }
                    for oid in to_clear {
                        if let Some(dep) =
                            self.economy.deposit_ecology.remove(&oid)
                        {
                            for (item, amt) in dep.remaining_yields {
                                if amt > 0 {
                                    self.economy
                                        .ledger
                                        .entry(item)
                                        .or_default()
                                        .harvested_from_world += amt as u64;
                                    let dur = self
                                        .registry
                                        .item(item)
                                        .and_then(|d| d.max_durability);
                                    self.spawn_or_merge_ground_pile(
                                        edge_pos,
                                        ItemStack::new_internal(item, amt, dur),
                                        terrain,
                                    );
                                }
                            }
                        }
                        self.entities.despawn(oid);
                    }
                }
            }
        }

        let completed = if let Some(site) =
            self.economy.construction_sites.get_mut(&site_id)
        {
            site.work_done_ticks =
                site.work_done_ticks.saturating_add(work_ticks);
            let all_delivered = site.required.iter().all(|&(item, req)| {
                let del: u32 = site
                    .delivered
                    .iter()
                    .filter(|s| s.item() == item)
                    .map(|s| s.amount())
                    .sum();
                del >= req
            });
            all_delivered && site.work_done_ticks >= site.work_total_ticks
        } else {
            false
        };

        if completed {
            let _ = self.economy.complete_construction_sink(site_id);
            if let Some(slot) = self.entities.slot_of(site_id) {
                self.entities.lifecycles[slot] = EntityLifecycle::Active;
            }
            self.init_entity_economy_tables(site_id, target_arch);
        }
    }

    fn release_from_direct_squad(
        &mut self,
        uid: SimEntityId,
        slot: usize,
    ) {
        if self.entities.control_modes[slot] == ControlMode::DirectSquad {
            self.entities.control_modes[slot] = ControlMode::Autonomous;
            let faction = self.entities.factions[slot];
            if let Some(fi) = self.economy.faction_influence.get_mut(&faction) {
                fi.direct_squad_members.retain(|&m| m != uid);
            }
        }
    }

    fn handle_contextual_order(
        &mut self,
        unit_ids: &[SimEntityId],
        target_entity: Option<SimEntityId>,
        target_pos: WorldPos,
    ) {
        let tick = self.clock.tick;
        let mut cart_assigned = false;

        for &uid in unit_ids {
            let Some(uslot) = self.entities.slot_of(uid) else {
                continue;
            };
            if self.entities.flags[uslot].is_stationary()
                || self.entities.control_modes[uslot] == ControlMode::Possessed
            {
                continue;
            }
            self.contracts
                .release_claims_for_worker(uid, &mut self.economy);

            let Some(tid) = target_entity else {
                // Terrain move -> promotes up to retinue_cap (5) into DirectSquad.
                if self.entities.control_modes[uslot] == ControlMode::Autonomous
                {
                    let fi = self
                        .economy
                        .faction_influence
                        .entry(self.entities.factions[uslot])
                        .or_default();
                    if fi.direct_squad_members.len() < fi.retinue_cap as usize {
                        self.entities.control_modes[uslot] =
                            ControlMode::DirectSquad;
                        if !fi.direct_squad_members.contains(&uid) {
                            fi.direct_squad_members.push(uid);
                        }
                    }
                }
                self.worker_jobs.insert(
                    uid,
                    WorkerJobState {
                        task: WorkerTask::Idle,
                        last_assigned_tick: tick,
                    },
                );
                self.entities.move_targets[uslot] = Some(target_pos);
                continue;
            };

            let Some(tslot) = self.entities.slot_of(tid) else {
                continue;
            };
            let tpos = self.entities.positions[tslot];
            let tarch = self.entities.archetype_ids[tslot];

            // All entity-targeted economic ContextualOrders consume 0 DirectSquad slots
            // and return DirectSquad workers to ControlMode::Autonomous.
            if tarch == ArchetypeId::HANDCART {
                if !cart_assigned {
                    cart_assigned = true;
                    self.release_from_direct_squad(uid, uslot);
                    self.worker_jobs.insert(
                        uid,
                        WorkerJobState {
                            task: WorkerTask::HitchingCart { cart_id: tid },
                            last_assigned_tick: tick,
                        },
                    );
                    self.entities.move_targets[uslot] = Some(tpos);
                }
            } else if self.economy.deposit_ecology.contains_key(&tid)
                && self.entities.lifecycles[tslot] == EntityLifecycle::Active
            {
                self.release_from_direct_squad(uid, uslot);
                self.worker_jobs.insert(
                    uid,
                    WorkerJobState {
                        task: WorkerTask::HarvestingNode {
                            node_id: tid,
                            progress_ticks: 0,
                            auto_haul: true,
                            contract_id: None,
                        },
                        last_assigned_tick: tick,
                    },
                );
                self.entities.move_targets[uslot] = Some(tpos);
            } else if self.economy.ground_piles.contains_key(&tid) {
                if let Some(first) = self
                    .economy
                    .ground_piles
                    .get(&tid)
                    .and_then(|p| p.stacks.first().copied())
                {
                    self.release_from_direct_squad(uid, uslot);
                    let dest = self
                        .find_needing_destination_for_item(tpos, first.item())
                        .or_else(|| self.find_nearest_stockpile(tpos));
                    self.worker_jobs.insert(
                        uid,
                        WorkerJobState {
                            task: WorkerTask::MovingToPickup {
                                source: tid,
                                item: first.item(),
                                qty: first.amount(),
                                dest,
                                contract_id: None,
                            },
                            last_assigned_tick: tick,
                        },
                    );
                    self.entities.move_targets[uslot] = Some(tpos);
                }
            } else if let Some(site) =
                self.economy.construction_sites.get(&tid).cloned()
            {
                self.release_from_direct_squad(uid, uslot);
                // Check if worker carries any needed item or needs to fetch it.
                let missing: Option<(ItemKind, u32)> =
                    site.required.iter().find_map(|&(k, req)| {
                        let del: u32 = site
                            .delivered
                            .iter()
                            .filter(|s| s.item() == k)
                            .map(|s| s.amount())
                            .sum();
                        if req > del {
                            Some((k, req - del))
                        } else {
                            None
                        }
                    });
                if let Some((item, qty)) = missing {
                    let carried = self
                        .economy
                        .storage
                        .get(&uid)
                        .map_or(0, |inv| inv.count_of(item));
                    if carried > 0 {
                        self.worker_jobs.insert(
                            uid,
                            WorkerJobState {
                                task: WorkerTask::MovingToDeliver {
                                    dest: tid,
                                    item,
                                    qty: carried.min(qty),
                                    contract_id: None,
                                },
                                last_assigned_tick: tick,
                            },
                        );
                        self.entities.move_targets[uslot] = Some(tpos);
                    } else if let Some((src, _)) =
                        self.find_nearest_source_with_item(tpos, item)
                    {
                        let spos = self.entity_position(src).unwrap_or(tpos);
                        self.worker_jobs.insert(
                            uid,
                            WorkerJobState {
                                task: WorkerTask::MovingToPickup {
                                    source: src,
                                    item,
                                    qty,
                                    dest: Some(tid),
                                    contract_id: None,
                                },
                                last_assigned_tick: tick,
                            },
                        );
                        self.entities.move_targets[uslot] = Some(spos);
                    } else {
                        self.worker_jobs.insert(
                            uid,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: tick,
                            },
                        );
                        self.entities.move_targets[uslot] = Some(tpos);
                    }
                } else {
                    self.worker_jobs.insert(
                        uid,
                        WorkerJobState {
                            task: WorkerTask::WorkingSite {
                                site_id: tid,
                                contract_id: None,
                            },
                            last_assigned_tick: tick,
                        },
                    );
                    self.entities.move_targets[uslot] = Some(tpos);
                }
            } else if self.economy.production.contains_key(&tid) {
                self.release_from_direct_squad(uid, uslot);
                let is_idle_workbench = tarch == ArchetypeId::WORKBENCH
                    && self
                        .economy
                        .production
                        .get(&tid)
                        .is_some_and(|p| p.active_recipe.is_none());
                let has_damaged_tool = self
                    .economy
                    .equipment
                    .get(&uid)
                    .and_then(|eq| eq.equipped_tool.as_ref())
                    .is_some_and(|tool| {
                        let max_dur = self
                            .registry
                            .item(tool.item())
                            .and_then(|d| d.max_durability)
                            .unwrap_or(0);
                        tool.durability().is_some_and(|d| d < max_dur)
                    });
                if is_idle_workbench && has_damaged_tool {
                    self.worker_jobs.insert(
                        uid,
                        WorkerJobState {
                            task: WorkerTask::RepairingAtWorkbench {
                                workbench_id: tid,
                            },
                            last_assigned_tick: tick,
                        },
                    );
                } else {
                    self.worker_jobs.insert(
                        uid,
                        WorkerJobState {
                            task: WorkerTask::OperatingBuilding {
                                building_id: tid,
                                contract_id: None,
                            },
                            last_assigned_tick: tick,
                        },
                    );
                }
                self.entities.move_targets[uslot] = Some(tpos);
            } else if self
                .registry
                .archetype(tarch)
                .and_then(|a| a.storage_spec)
                .is_some_and(|s| s.is_public_stockpile)
            {
                self.release_from_direct_squad(uid, uslot);
                if let Some(first) =
                    self.economy.storage.get(&uid).and_then(|inv| {
                        inv.slots.iter().find(|s| !s.item().is_tool()).copied()
                    })
                {
                    self.worker_jobs.insert(
                        uid,
                        WorkerJobState {
                            task: WorkerTask::MovingToDeliver {
                                dest: tid,
                                item: first.item(),
                                qty: first.amount(),
                                contract_id: None,
                            },
                            last_assigned_tick: tick,
                        },
                    );
                } else {
                    self.worker_jobs.insert(
                        uid,
                        WorkerJobState {
                            task: WorkerTask::Idle,
                            last_assigned_tick: tick,
                        },
                    );
                }
                self.entities.move_targets[uslot] = Some(tpos);
            }
        }
    }

    fn find_needing_destination_for_item(
        &self,
        pos: WorldPos,
        item: ItemKind,
    ) -> Option<SimEntityId> {
        let mut best: Option<(u128, SimEntityId)> = None;
        for (&site_id, site) in &self.economy.construction_sites {
            let needs = site.required.iter().any(|&(k, req)| {
                if k != item {
                    return false;
                }
                let del: u32 = site
                    .delivered
                    .iter()
                    .filter(|s| s.item() == k)
                    .map(|s| s.amount())
                    .sum();
                req > del
            });
            if needs {
                if let Some(slot) = self.entities.slot_of(site_id) {
                    let d2 = dist_sq_xz(pos, self.entities.positions[slot]);
                    if best.is_none_or(|(bd, bid)| (d2, site_id) < (bd, bid)) {
                        best = Some((d2, site_id));
                    }
                }
            }
        }
        best.map(|(_, id)| id)
    }

    fn step_worker_jobs(
        &mut self,
        terrain: &dyn TerrainQuery,
        current_tick: u64,
    ) {
        let len = self.entities.capacity_len();
        for i in 0..len {
            if !self.entities.alive[i] || self.entities.flags[i].is_stationary()
            {
                continue;
            }
            if self.entities.control_modes[i] != ControlMode::Autonomous {
                continue;
            }
            let Some(worker_id) = self.entities.id_at(i) else {
                continue;
            };
            let pos = self.entities.positions[i];
            let task = self
                .worker_jobs
                .get(&worker_id)
                .map_or(WorkerTask::Idle, |j| j.task);

            match task {
                WorkerTask::Idle => {
                    if self.entities.avatar_stances[i]
                        != AvatarStance::HoldAndGuard
                        && (current_tick + i as u64) % 8 == 0
                    {
                        self.assign_autonomous_job(
                            worker_id,
                            i,
                            pos,
                            current_tick,
                        );
                    }
                },
                WorkerTask::MovingToPickup {
                    source,
                    item,
                    qty,
                    dest,
                    contract_id,
                } => {
                    let Some(spos) = self.entity_position(source) else {
                        self.contracts.release_claims_for_worker(
                            worker_id,
                            &mut self.economy,
                        );
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                        continue;
                    };
                    if dist_sq_xz(pos, spos) > INTERACT_RANGE_SQ {
                        if self.entities.move_targets[i].is_none() {
                            self.entities.move_targets[i] = Some(spos);
                        }
                        continue;
                    }
                    // Arrived at pickup!
                    let mut picked = 0u32;
                    if self.economy.ground_piles.contains_key(&source) {
                        picked = self.economy.transfer_pile_to_storage(
                            &self.registry,
                            source,
                            worker_id,
                            item,
                            qty,
                        );
                        if picked < qty {
                            if let Some(cid) = self
                                .economy
                                .equipment
                                .get(&worker_id)
                                .and_then(|e| e.hitched_cart)
                            {
                                picked +=
                                    self.economy.transfer_pile_to_storage(
                                        &self.registry,
                                        source,
                                        cid,
                                        item,
                                        qty - picked,
                                    );
                            }
                        }
                        if self
                            .economy
                            .ground_piles
                            .get(&source)
                            .is_some_and(|p| p.stacks.is_empty())
                        {
                            self.economy.ground_piles.remove(&source);
                            self.entities.despawn(source);
                        }
                    } else if self.economy.storage.contains_key(&source) {
                        let avail = self
                            .economy
                            .storage
                            .get(&source)
                            .map_or(0, |inv| inv.count_of(item));
                        let take = avail.min(qty);
                        if take > 0
                            && self
                                .economy
                                .transfer_storage_to_storage(
                                    &self.registry,
                                    source,
                                    worker_id,
                                    item,
                                    take,
                                )
                                .is_ok()
                        {
                            picked = take;
                        }
                    }

                    if picked > 0 {
                        let final_dest =
                            dest.or_else(|| self.find_nearest_stockpile(pos));
                        if let Some(d_id) = final_dest {
                            if let Some(dpos) = self.entity_position(d_id) {
                                self.worker_jobs.insert(
                                    worker_id,
                                    WorkerJobState {
                                        task: WorkerTask::MovingToDeliver {
                                            dest: d_id,
                                            item,
                                            qty: picked,
                                            contract_id,
                                        },
                                        last_assigned_tick: current_tick,
                                    },
                                );
                                self.entities.move_targets[i] = Some(dpos);
                                continue;
                            }
                        }
                    }
                    self.contracts.release_claims_for_worker(
                        worker_id,
                        &mut self.economy,
                    );
                    self.worker_jobs.insert(
                        worker_id,
                        WorkerJobState {
                            task: WorkerTask::Idle,
                            last_assigned_tick: current_tick,
                        },
                    );
                },
                WorkerTask::MovingToDeliver {
                    dest,
                    item,
                    qty,
                    contract_id: _,
                } => {
                    let Some(dpos) = self.entity_position(dest) else {
                        self.contracts.release_claims_for_worker(
                            worker_id,
                            &mut self.economy,
                        );
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                        continue;
                    };
                    if dist_sq_xz(pos, dpos) > INTERACT_RANGE_SQ {
                        if self.entities.move_targets[i].is_none() {
                            self.entities.move_targets[i] = Some(dpos);
                        }
                        continue;
                    }
                    // Arrived at destination!
                    let mut carriers = vec![worker_id];
                    if let Some(cid) = self
                        .economy
                        .equipment
                        .get(&worker_id)
                        .and_then(|e| e.hitched_cart)
                    {
                        carriers.push(cid);
                    }
                    for carrier in carriers {
                        let avail = self
                            .economy
                            .storage
                            .get(&carrier)
                            .map_or(0, |inv| inv.count_of(item));
                        let amt = avail.min(qty);
                        if amt == 0 {
                            continue;
                        }
                        if self.economy.construction_sites.contains_key(&dest) {
                            let _ = self.economy.deliver_to_construction(
                                carrier, dest, item, amt,
                            );
                        } else if self.economy.production.contains_key(&dest) {
                            let _ = self.economy.deliver_to_production_input(
                                carrier, dest, item, amt,
                            );
                        } else if self.economy.storage.contains_key(&dest) {
                            let _ = self.economy.transfer_storage_to_storage(
                                &self.registry,
                                carrier,
                                dest,
                                item,
                                amt,
                            );
                        }
                    }
                    self.contracts.release_claims_for_worker(
                        worker_id,
                        &mut self.economy,
                    );
                    self.worker_jobs.insert(
                        worker_id,
                        WorkerJobState {
                            task: WorkerTask::Idle,
                            last_assigned_tick: current_tick,
                        },
                    );
                },
                WorkerTask::WorkingSite { site_id, .. } => {
                    let Some(spos) = self.entity_position(site_id) else {
                        self.contracts.release_claims_for_worker(
                            worker_id,
                            &mut self.economy,
                        );
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                        continue;
                    };
                    if !self.economy.construction_sites.contains_key(&site_id) {
                        self.contracts.release_claims_for_worker(
                            worker_id,
                            &mut self.economy,
                        );
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                        continue;
                    }
                    if dist_sq_xz(pos, spos) > INTERACT_RANGE_SQ {
                        if self.entities.move_targets[i].is_none() {
                            self.entities.move_targets[i] = Some(spos);
                        }
                        continue;
                    }
                    self.apply_construction_work_tick(site_id, 1, terrain);
                    if !self.economy.construction_sites.contains_key(&site_id) {
                        self.contracts.release_claims_for_worker(
                            worker_id,
                            &mut self.economy,
                        );
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                    }
                },
                WorkerTask::HarvestingNode {
                    node_id,
                    mut progress_ticks,
                    auto_haul,
                    contract_id,
                } => {
                    let Some(npos) = self.entity_position(node_id) else {
                        self.contracts.release_claims_for_worker(
                            worker_id,
                            &mut self.economy,
                        );
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                        continue;
                    };
                    if dist_sq_xz(pos, npos) > INTERACT_RANGE_SQ {
                        if self.entities.move_targets[i].is_none() {
                            self.entities.move_targets[i] = Some(npos);
                        }
                        continue;
                    }
                    let done = self.advance_harvest_node(
                        worker_id,
                        node_id,
                        &mut progress_ticks,
                        terrain,
                    );
                    if done {
                        self.contracts.release_claims_for_worker(
                            worker_id,
                            &mut self.economy,
                        );
                        if auto_haul {
                            if let Some(first) =
                                self.economy.storage.get(&worker_id).and_then(
                                    |inv| {
                                        inv.slots
                                            .iter()
                                            .find(|s| !s.item().is_tool())
                                            .copied()
                                    },
                                )
                            {
                                let dest = self
                                    .find_needing_destination_for_item(
                                        pos,
                                        first.item(),
                                    )
                                    .or_else(|| {
                                        self.find_nearest_stockpile(pos)
                                    });
                                if let Some(d_id) = dest {
                                    if let Some(dpos) =
                                        self.entity_position(d_id)
                                    {
                                        self.worker_jobs.insert(
                                            worker_id,
                                            WorkerJobState {
                                                task: WorkerTask::MovingToDeliver {
                                                    dest: d_id,
                                                    item: first.item(),
                                                    qty: first.amount(),
                                                    contract_id: None,
                                                },
                                                last_assigned_tick: current_tick,
                                            },
                                        );
                                        self.entities.move_targets[i] =
                                            Some(dpos);
                                        continue;
                                    }
                                }
                            }
                        }
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                    } else {
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::HarvestingNode {
                                    node_id,
                                    progress_ticks,
                                    auto_haul,
                                    contract_id,
                                },
                                last_assigned_tick: current_tick,
                            },
                        );
                    }
                },
                WorkerTask::OperatingBuilding { building_id, .. } => {
                    let Some(bpos) = self.entity_position(building_id) else {
                        self.contracts.release_claims_for_worker(
                            worker_id,
                            &mut self.economy,
                        );
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                        continue;
                    };
                    if dist_sq_xz(pos, bpos) > INTERACT_RANGE_SQ {
                        if self.entities.move_targets[i].is_none() {
                            self.entities.move_targets[i] = Some(bpos);
                        }
                        continue;
                    }
                    if let Some(prod) =
                        self.economy.production.get_mut(&building_id)
                    {
                        if !prod.assigned_workers.contains(&worker_id) {
                            prod.assigned_workers.push(worker_id);
                        }
                        // If recipe finished or no active recipe, release worker.
                        if prod.active_recipe.is_none() {
                            prod.assigned_workers.retain(|&w| w != worker_id);
                            self.contracts.release_claims_for_worker(
                                worker_id,
                                &mut self.economy,
                            );
                            self.worker_jobs.insert(
                                worker_id,
                                WorkerJobState {
                                    task: WorkerTask::Idle,
                                    last_assigned_tick: current_tick,
                                },
                            );
                        }
                    }
                },
                WorkerTask::HitchingCart { cart_id } => {
                    let Some(cpos) = self.entity_position(cart_id) else {
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                        continue;
                    };
                    if dist_sq_xz(pos, cpos) > INTERACT_RANGE_SQ {
                        if self.entities.move_targets[i].is_none() {
                            self.entities.move_targets[i] = Some(cpos);
                        }
                        continue;
                    }
                    self.toggle_hitch_cart(worker_id, cart_id);
                    self.worker_jobs.insert(
                        worker_id,
                        WorkerJobState {
                            task: WorkerTask::Idle,
                            last_assigned_tick: current_tick,
                        },
                    );
                },
                WorkerTask::RepairingAtWorkbench { workbench_id } => {
                    let Some(wpos) = self.entity_position(workbench_id) else {
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::Idle,
                                last_assigned_tick: current_tick,
                            },
                        );
                        continue;
                    };
                    if dist_sq_xz(pos, wpos) > INTERACT_RANGE_SQ {
                        if self.entities.move_targets[i].is_none() {
                            self.entities.move_targets[i] = Some(wpos);
                        }
                        continue;
                    }
                    self.try_repair_unit_tool_near_workbench(
                        worker_id,
                        workbench_id,
                    );
                    self.worker_jobs.insert(
                        worker_id,
                        WorkerJobState {
                            task: WorkerTask::Idle,
                            last_assigned_tick: current_tick,
                        },
                    );
                },
            }
        }
    }

    fn assign_autonomous_job(
        &mut self,
        worker_id: SimEntityId,
        worker_slot: usize,
        worker_pos: WorldPos,
        current_tick: u64,
    ) {
        // 1. If worker already carries non-tool resources and there is a needing site/stockpile, deliver!
        if let Some(first) =
            self.economy.storage.get(&worker_id).and_then(|inv| {
                inv.slots.iter().find(|s| !s.item().is_tool()).copied()
            })
        {
            let dest = self
                .find_needing_destination_for_item(worker_pos, first.item())
                .or_else(|| self.find_nearest_stockpile(worker_pos));
            if let Some(d_id) = dest {
                if let Some(dpos) = self.entity_position(d_id) {
                    self.worker_jobs.insert(
                        worker_id,
                        WorkerJobState {
                            task: WorkerTask::MovingToDeliver {
                                dest: d_id,
                                item: first.item(),
                                qty: first.amount(),
                                contract_id: None,
                            },
                            last_assigned_tick: current_tick,
                        },
                    );
                    self.entities.move_targets[worker_slot] = Some(dpos);
                    return;
                }
            }
        }

        // 2. Pick highest-utility unclaimed contract from ContractLedger.
        let mut best_contract: Option<(
            i64,
            usize,
            crate::contracts::ContractId,
            ContractKind,
            WorldPos,
        )> = None;
        for (idx, &(cid, kind, target_pos, prio_score, claimed)) in
            self.unclaimed_contracts.iter().enumerate()
        {
            if claimed {
                continue;
            }
            if let Some((best_score, _, _, _, _)) = best_contract {
                if prio_score < best_score {
                    continue;
                }
            }
            // Check source availability for Haul contracts before claiming.
            let feasible = match kind {
                ContractKind::HaulToConstruction { item, .. }
                | ContractKind::HaulToProduction { item, .. } =>
                    self.available_source_item_counts[item.as_u16() as usize]
                        > 0,
                _ => true,
            };
            if !feasible {
                continue;
            }
            let d2 = dist_sq_xz(worker_pos, target_pos);
            if let Some((best_score, _, _, _, _)) = best_contract {
                let max_dist_m = (prio_score - best_score) as u128;
                let max_d_fp =
                    (max_dist_m + 1).saturating_mul(FIXED_SCALE as u128);
                if d2 > max_d_fp.saturating_mul(max_d_fp) {
                    continue;
                }
            }
            let dist_penalty = (isqrt_u128(d2) / FIXED_SCALE as u64) as i64;
            let score = prio_score - dist_penalty;
            if best_contract.is_none_or(|(bs, _, bcid, _, _)| {
                (score, std::cmp::Reverse(cid)) > (bs, std::cmp::Reverse(bcid))
            }) {
                best_contract = Some((score, idx, cid, kind, target_pos));
            }
        }

        if let Some((_, uc_idx, cid, kind, tpos)) = best_contract {
            match kind {
                ContractKind::HaulToConstruction {
                    site_id,
                    item,
                    qty_needed,
                } => {
                    if let Some((src, is_pile)) =
                        self.find_nearest_source_with_item(worker_pos, item)
                    {
                        self.unclaimed_contracts[uc_idx].4 = true;
                        let rqty = qty_needed.min(4);
                        self.contracts.claim(cid, worker_id, Some(src), rqty);
                        if !is_pile {
                            if let Some(inv) =
                                self.economy.storage.get_mut(&src)
                            {
                                *inv.reserved_out.entry(item).or_default() +=
                                    rqty;
                                let idx = item.as_u16() as usize;
                                self.available_source_item_counts[idx] = self
                                    .available_source_item_counts[idx]
                                    .saturating_sub(rqty);
                            }
                            if let Some(site) = self
                                .economy
                                .construction_sites
                                .get_mut(&site_id)
                            {
                                *site
                                    .reserved_incoming
                                    .entry(item)
                                    .or_default() += rqty;
                            }
                        }
                        let spos = self.entity_position(src).unwrap_or(tpos);
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::MovingToPickup {
                                    source: src,
                                    item,
                                    qty: rqty,
                                    dest: Some(site_id),
                                    contract_id: Some(cid),
                                },
                                last_assigned_tick: current_tick,
                            },
                        );
                        self.entities.move_targets[worker_slot] = Some(spos);
                        return;
                    }
                },
                ContractKind::BuildStructure { site_id } => {
                    self.unclaimed_contracts[uc_idx].4 = true;
                    self.contracts.claim(cid, worker_id, None, 0);
                    self.worker_jobs.insert(
                        worker_id,
                        WorkerJobState {
                            task: WorkerTask::WorkingSite {
                                site_id,
                                contract_id: Some(cid),
                            },
                            last_assigned_tick: current_tick,
                        },
                    );
                    self.entities.move_targets[worker_slot] = Some(tpos);
                    return;
                },
                ContractKind::HaulToProduction {
                    building_id,
                    item,
                    qty_needed,
                } => {
                    if let Some((src, is_pile)) =
                        self.find_nearest_source_with_item(worker_pos, item)
                    {
                        self.unclaimed_contracts[uc_idx].4 = true;
                        let rqty = qty_needed.min(4);
                        self.contracts.claim(cid, worker_id, Some(src), rqty);
                        if !is_pile {
                            if let Some(inv) =
                                self.economy.storage.get_mut(&src)
                            {
                                *inv.reserved_out.entry(item).or_default() +=
                                    rqty;
                                let idx = item.as_u16() as usize;
                                self.available_source_item_counts[idx] = self
                                    .available_source_item_counts[idx]
                                    .saturating_sub(rqty);
                            }
                        }
                        let spos = self.entity_position(src).unwrap_or(tpos);
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::MovingToPickup {
                                    source: src,
                                    item,
                                    qty: rqty,
                                    dest: Some(building_id),
                                    contract_id: Some(cid),
                                },
                                last_assigned_tick: current_tick,
                            },
                        );
                        self.entities.move_targets[worker_slot] = Some(spos);
                        return;
                    }
                },
                ContractKind::OperateProduction { building_id } => {
                    self.unclaimed_contracts[uc_idx].4 = true;
                    self.contracts.claim(cid, worker_id, None, 0);
                    self.worker_jobs.insert(
                        worker_id,
                        WorkerJobState {
                            task: WorkerTask::OperatingBuilding {
                                building_id,
                                contract_id: Some(cid),
                            },
                            last_assigned_tick: current_tick,
                        },
                    );
                    self.entities.move_targets[worker_slot] = Some(tpos);
                    return;
                },
                ContractKind::ClearGroundPile { pile_id, item } => {
                    if let Some(dest) = self.find_nearest_stockpile(tpos) {
                        self.unclaimed_contracts[uc_idx].4 = true;
                        self.contracts.claim(cid, worker_id, Some(pile_id), 0);
                        self.worker_jobs.insert(
                            worker_id,
                            WorkerJobState {
                                task: WorkerTask::MovingToPickup {
                                    source: pile_id,
                                    item,
                                    qty: 10,
                                    dest: Some(dest),
                                    contract_id: Some(cid),
                                },
                                last_assigned_tick: current_tick,
                            },
                        );
                        self.entities.move_targets[worker_slot] = Some(tpos);
                        return;
                    }
                },
                ContractKind::HarvestTarget { node_id } => {
                    self.unclaimed_contracts[uc_idx].4 = true;
                    self.contracts.claim(cid, worker_id, None, 0);
                    self.worker_jobs.insert(
                        worker_id,
                        WorkerJobState {
                            task: WorkerTask::HarvestingNode {
                                node_id,
                                progress_ticks: 0,
                                auto_haul: true,
                                contract_id: Some(cid),
                            },
                            last_assigned_tick: current_tick,
                        },
                    );
                    self.entities.move_targets[worker_slot] = Some(tpos);
                    return;
                },
            }
        }
    }

    fn compute_well_moisture_at(
        &self,
        pos: WorldPos,
    ) -> u8 {
        let mut best = 0u8;
        for &(wpos, radius, floor) in &self.well_emitters {
            let r_sq = (radius as u128) * (radius as u128);
            if dist_sq_xz(pos, wpos) <= r_sq && floor > best {
                best = floor;
            }
        }
        best
    }

    fn compute_u128_growth_q10(
        &self,
        pos: WorldPos,
        terrain: &dyn TerrainQuery,
    ) -> u32 {
        let Some(sample) = terrain.sample_surface(pos) else {
            return 0;
        };
        let well_moisture_q8 = self.compute_well_moisture_at(pos);
        let depth_pm =
            ((sample.soil_depth_q8 as u128 * 1000) / 384).clamp(400, 1200);
        let fert_pm =
            ((sample.soil_fertility_q8 as u128 * 1000) / 200).clamp(200, 1250);
        let eff_moist = sample.moisture_q8.max(well_moisture_q8);
        let moist_pm = ((eff_moist as u128 * 1000) / 180).clamp(300, 1250);
        let season_pm = self.multipliers.seasonal_growth_permille as u128;
        let growth_q10 = (1024u128 * season_pm * depth_pm * fert_pm * moist_pm)
            / 1_000_000_000_000u128;
        growth_q10 as u32
    }

    fn step_production_and_ecology(
        &mut self,
        terrain: &dyn TerrainQuery,
        _current_tick: u64,
    ) {
        // 1. Production buildings & FarmPlots.
        let prod_ids: Vec<SimEntityId> =
            self.economy.production.keys().copied().collect();
        for bid in prod_ids {
            let Some(slot) = self.entities.slot_of(bid) else {
                continue;
            };
            if self.entities.lifecycles[slot] != EntityLifecycle::Active {
                continue;
            }
            let pos = self.entities.positions[slot];
            let arch_id = self.entities.archetype_ids[slot];
            let is_farm = self
                .registry
                .archetype(arch_id)
                .and_then(|a| a.production_spec.as_ref())
                .is_some_and(|p| p.is_farm_crop);

            let Some(rid) = self
                .economy
                .production
                .get(&bid)
                .and_then(|p| p.active_recipe)
            else {
                continue;
            };
            let Some(rec) = self.registry.recipe(rid).cloned() else {
                continue;
            };

            let (has_inputs, has_workers) = {
                let Some(prod) = self.economy.production.get(&bid) else {
                    continue;
                };
                let ok = rec.inputs.iter().all(|&(item, req)| {
                    let have: u32 = prod
                        .input_buffer
                        .iter()
                        .filter(|s| s.item() == item)
                        .map(|s| s.amount())
                        .sum();
                    have >= req
                });
                (ok, !prod.assigned_workers.is_empty())
            };

            if !has_inputs {
                continue;
            }

            if is_farm {
                let g_q10 = self.compute_u128_growth_q10(pos, terrain).max(256);
                let threshold_q10 = rec.work_ticks.saturating_mul(1024);
                let mut completed = false;
                if let Some(prod) = self.economy.production.get_mut(&bid) {
                    prod.progress_ticks =
                        prod.progress_ticks.saturating_add(g_q10);
                    if prod.progress_ticks >= threshold_q10 {
                        prod.progress_ticks = 0;
                        completed = true;
                    }
                }
                if completed {
                    if let Some(mut prod) = self.economy.production.remove(&bid)
                    {
                        let _ = self.economy.execute_recipe(
                            &self.registry,
                            rid,
                            &mut prod.input_buffer,
                            &mut prod.output_buffer,
                        );
                        self.economy.production.insert(bid, prod);
                    }
                }
            } else if has_workers {
                let mut completed = false;
                if let Some(prod) = self.economy.production.get_mut(&bid) {
                    prod.progress_ticks = prod.progress_ticks.saturating_add(1);
                    if prod.progress_ticks >= rec.work_ticks {
                        prod.progress_ticks = 0;
                        completed = true;
                    }
                }
                if completed {
                    let mut spawned_arch = None;
                    if let Some(mut prod) = self.economy.production.remove(&bid)
                    {
                        if self
                            .economy
                            .execute_recipe(
                                &self.registry,
                                rid,
                                &mut prod.input_buffer,
                                &mut prod.output_buffer,
                            )
                            .is_ok()
                        {
                            spawned_arch = rec.spawns_entity;
                            if let Some(q) = prod.craft_quota.as_mut() {
                                *q = q.saturating_sub(1);
                                if *q == 0 {
                                    prod.active_recipe = None;
                                }
                            }
                        }
                        self.economy.production.insert(bid, prod);
                    }
                    if let Some(s_arch) = spawned_arch {
                        let mut spawn_pos = WorldPos::new(
                            pos.x + 2 * FIXED_SCALE,
                            pos.y,
                            pos.z,
                        );
                        if let Some(sample) = terrain.sample_surface(spawn_pos)
                        {
                            spawn_pos.y = sample.ground_y;
                        }
                        let sector_id = self.config.topology.sector_id_of(
                            spawn_pos,
                            self.config.sector_size_fp,
                        );
                        let new_id = self.entities.spawn(EntitySpawnSpec {
                            archetype_id: s_arch,
                            faction: self.entities.factions[slot],
                            owner: OwnerId::Faction(
                                self.entities.factions[slot],
                            ),
                            flags: EntityFlags::MOBILE,
                            pos: spawn_pos,
                            yaw: Bam16::ZERO,
                            max_speed_units_s: 3584,
                            radius_units: 700,
                            sector_id,
                            control_mode: ControlMode::Autonomous,
                            avatar_stance: AvatarStance::HoldAndGuard,
                        });
                        self.init_entity_economy_tables(new_id, s_arch);
                    }
                }
            }
        }

        // 2. Ecological growth & regrowth (TREE_SAPLING, TREE_STUMP, BERRY_BUSH, REEDS).
        let eco_ids: Vec<SimEntityId> =
            self.economy.deposit_ecology.keys().copied().collect();
        for eid in eco_ids {
            let Some(slot) = self.entities.slot_of(eid) else {
                continue;
            };
            if self.entities.lifecycles[slot] != EntityLifecycle::Active {
                continue;
            }
            let arch_id = self.entities.archetype_ids[slot];
            let pos = self.entities.positions[slot];

            if arch_id == ArchetypeId::TREE_STUMP {
                let should_check =
                    self.economy.deposit_ecology.get_mut(&eid).is_some_and(
                        |dep| {
                            dep.growth_accum_units =
                                dep.growth_accum_units.saturating_add(1);
                            dep.growth_accum_units >= 2400
                        },
                    );
                if should_check {
                    let has_parent = self.has_mature_tree_within_12m(pos);
                    let deep_soil = terrain
                        .sample_surface(pos)
                        .is_some_and(|s| s.soil_depth_q8 >= 96);
                    if has_parent && deep_soil {
                        self.entities.archetype_ids[slot] =
                            ArchetypeId::TREE_SAPLING;
                        if let Some(dep) =
                            self.economy.deposit_ecology.get_mut(&eid)
                        {
                            dep.growth_accum_units = 0;
                            dep.remaining_yields.clear();
                        }
                    }
                }
            } else if arch_id == ArchetypeId::TREE_SAPLING {
                let g_q10 = self.compute_u128_growth_q10(pos, terrain);
                if let Some(dep) = self.economy.deposit_ecology.get_mut(&eid) {
                    dep.growth_accum_units =
                        dep.growth_accum_units.saturating_add(g_q10);
                    if dep.growth_accum_units >= 2400 * 1024 {
                        self.entities.archetype_ids[slot] =
                            ArchetypeId::TIMBER_TREE;
                        dep.growth_accum_units = 0;
                        if let Some(hs) = self
                            .registry
                            .archetype(ArchetypeId::TIMBER_TREE)
                            .and_then(|a| a.harvest_spec.as_ref())
                        {
                            dep.remaining_yields = hs.yields.clone();
                        }
                    }
                }
            } else if arch_id == ArchetypeId::BERRY_BUSH
                || arch_id == ArchetypeId::REEDS
            {
                let needs_regrow = self
                    .economy
                    .deposit_ecology
                    .get(&eid)
                    .is_some_and(|d| d.remaining_yields.is_empty());
                if needs_regrow {
                    if let Some(eco) = self
                        .registry
                        .archetype(arch_id)
                        .and_then(|a| a.ecology_spec)
                    {
                        let g_q10 = self.compute_u128_growth_q10(pos, terrain);
                        if let Some(dep) =
                            self.economy.deposit_ecology.get_mut(&eid)
                        {
                            dep.growth_accum_units =
                                dep.growth_accum_units.saturating_add(g_q10);
                            let threshold_q10 =
                                eco.growth_ticks_threshold.saturating_mul(1024);
                            if dep.growth_accum_units >= threshold_q10 {
                                dep.growth_accum_units = 0;
                                if let Some((item, qty)) =
                                    eco.seasonal_fruit_item
                                {
                                    dep.remaining_yields.push((item, qty));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn has_mature_tree_within_12m(
        &self,
        pos: WorldPos,
    ) -> bool {
        let r_sq = (12 * FIXED_SCALE as u128) * (12 * FIXED_SCALE as u128);
        let mut found = false;
        self.resource_grid.for_each_neighbor_3x3(pos, |slot_u32| {
            if found {
                return;
            }
            let slot = slot_u32 as usize;
            if self.entities.archetype_ids[slot] == ArchetypeId::TIMBER_TREE
                && dist_sq_xz(pos, self.entities.positions[slot]) <= r_sq
            {
                found = true;
            }
        });
        found
    }

    /// Deterministically populate an upland river valley around `(0, 0)` with flora,
    /// mineral outcrops, and 0-tech gatherable scatter (`LooseStone`, `FallenBranch`, `Reeds`).
    pub fn populate_valley_ecology(
        &mut self,
        terrain: &dyn TerrainQuery,
        radius_m: i32,
    ) {
        let step_m = 4;
        let mut z_m = -radius_m;
        while z_m <= radius_m {
            let mut x_m = -radius_m;
            while x_m <= radius_m {
                let probe =
                    WorldPos::from_whole_meters(x_m as i64, 0, z_m as i64);
                if let Some(sample) = terrain.sample_surface(probe) {
                    if sample.water_depth() == 0 {
                        let pos =
                            WorldPos::new(probe.x, sample.ground_y, probe.z);
                        let roll = (self.rng.next_u64() % 100) as u32;
                        let arch = if sample.canopy_q8 > 90 && roll < 38 {
                            Some(ArchetypeId::TIMBER_TREE)
                        } else if sample.moisture_q8 > 140 && roll < 30 {
                            Some(if roll % 2 == 0 {
                                ArchetypeId::REEDS
                            } else {
                                ArchetypeId::BERRY_BUSH
                            })
                        } else if (sample.soil_depth_q8 < 96
                            || sample.substrate != SubstrateKind::AlluvialSilt)
                            && roll < 22
                        {
                            Some(if roll < 8 {
                                ArchetypeId::IRON_OUTCROP
                            } else {
                                ArchetypeId::STONE_OUTCROP
                            })
                        } else if roll < 14 {
                            Some(if roll % 2 == 0 {
                                ArchetypeId::LOOSE_STONE
                            } else {
                                ArchetypeId::FALLEN_BRANCH
                            })
                        } else {
                            None
                        };

                        if let Some(arch_id) = arch {
                            let radius_fp = self
                                .registry
                                .archetype(arch_id)
                                .map_or(FIXED_SCALE as i32 / 2, |a| {
                                    a.radius_fp as i32
                                });
                            let sector_id = self
                                .config
                                .topology
                                .sector_id_of(pos, self.config.sector_size_fp);
                            let eid = self.entities.spawn(EntitySpawnSpec {
                                archetype_id: arch_id,
                                faction: FactionId(0),
                                owner: OwnerId::None,
                                flags: EntityFlags::STATIONARY
                                    .union(EntityFlags::FLORA),
                                pos,
                                yaw: Bam16::ZERO,
                                max_speed_units_s: 0,
                                radius_units: radius_fp,
                                sector_id,
                                control_mode: ControlMode::Autonomous,
                                avatar_stance: AvatarStance::HoldAndGuard,
                            });
                            self.init_entity_economy_tables(eid, arch_id);
                        }
                    }
                }
                x_m += step_m;
            }
            z_m += step_m;
        }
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
        GeologyConfig,
        ProceduralGeology,
        TerrainEditOp,
    };

    #[test]
    fn deterministic_lockstep_mixed_command_replay_1000_ticks() {
        let run = || {
            let terrain =
                FlatTerrainQuery::bounded(2 * FIXED_SCALE, 200 * FIXED_SCALE);
            let mut world =
                SimWorld::new(0x1234_5678_ABCD_EF01, SimConfig::default());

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
            .sample_surface(
                WorldPos::from_whole_meters(40, 0, 10),
                &world_a.terrain_edits,
            )
            .unwrap();
        let sample_b = geology
            .sample_surface(
                WorldPos::from_whole_meters(40, 0, 10),
                &world_b.terrain_edits,
            )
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
                let pos = WorldPos::new(
                    gx * (FIXED_SCALE / 2),
                    0,
                    gz * (FIXED_SCALE / 2),
                );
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
        assert_eq!(
            hash_a, hash_b,
            "2,000-unit SpatialHashGrid separation must be bit-identical"
        );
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

    #[test]
    fn p1_state_hash_is_sensitive_to_all_p1_tables_and_surface_wear() {
        use crate::{
            archetype::ItemKind,
            economy::{
                ConstructionSiteState,
                DepositEcologyState,
                EquipmentSlots,
                GroundPileState,
                Inventory,
                ProductionState,
            },
            lockstep::run_p0_lockstep_headless,
        };
        use std::collections::BTreeMap;

        // P0 lockstep hash must remain bit-exact.
        assert_eq!(run_p0_lockstep_headless(), 0x9411_9e1b_a1ce_9a8d);

        let mut world = SimWorld::new(777, SimConfig::default());
        assert!(!world.p0_compat_mode);
        let eid = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction: FactionId(1),
            owner: OwnerId::Faction(FactionId(1)),
            flags: EntityFlags::MOBILE,
            pos: WorldPos::ZERO,
            yaw: Bam16::ZERO,
            max_speed_units_s: 4608,
            radius_units: 460,
            sector_id: world_geo::SectorId::new(0, 0, 0),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });

        let mut hashes = vec![world.state_hash()];

        // 1. EntityLifecycle
        world.entities.lifecycles[0] = EntityLifecycle::UnderConstruction;
        hashes.push(world.state_hash());

        // 2. SurfaceWearMap
        world.surface_wear.add_wear(WorldPos::ZERO, 64);
        hashes.push(world.state_hash());

        // 3. StorageTable
        world.economy.storage.insert(eid, Inventory::new(4, 60));
        hashes.push(world.state_hash());

        // 4. EquipmentTable
        world
            .economy
            .equipment
            .insert(eid, EquipmentSlots::default());
        hashes.push(world.state_hash());

        // 5. ProductionTable
        world
            .economy
            .production
            .insert(eid, ProductionState::default());
        hashes.push(world.state_hash());

        // 6. ConstructionSiteTable
        world.economy.construction_sites.insert(
            eid,
            ConstructionSiteState {
                target_archetype: ArchetypeId::CAMPFIRE,
                required: vec![(ItemKind::RawStone, 4)],
                delivered: Vec::new(),
                reserved_incoming: BTreeMap::new(),
                work_done_ticks: 0,
                work_total_ticks: 50,
                pad_flattened: false,
                prioritized: false,
            },
        );
        hashes.push(world.state_hash());

        // 7. GroundPileTable
        world
            .economy
            .ground_piles
            .insert(eid, GroundPileState::default());
        hashes.push(world.state_hash());

        // 8. DepositEcologyTable
        world
            .economy
            .deposit_ecology
            .insert(eid, DepositEcologyState::default());
        hashes.push(world.state_hash());

        // Every mutation must yield a distinct state_hash().
        for pair in hashes.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
    }

    #[test]
    fn contextual_order_direct_squad_to_autonomous_harvest_and_repair() {
        let terrain = FlatTerrainQuery::default();
        let mut world = SimWorld::new(101, SimConfig::default());
        let faction = FactionId(1);
        let sector_id = world_geo::SectorId::new(0, 0, 0);

        let worker_id = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction,
            owner: OwnerId::Faction(faction),
            flags: EntityFlags::MOBILE,
            pos: WorldPos::ZERO,
            yaw: Bam16::ZERO,
            max_speed_units_s: 4608,
            radius_units: 460,
            sector_id,
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });
        world.init_entity_economy_tables(worker_id, ArchetypeId::PIONEER);

        let tree_pos = WorldPos::from_whole_meters(2, 0, 0);
        let tree_id = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::TIMBER_TREE,
            faction: FactionId(0),
            owner: OwnerId::None,
            flags: EntityFlags::STATIONARY.union(EntityFlags::FLORA),
            pos: tree_pos,
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: 600,
            sector_id,
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        world.init_entity_economy_tables(tree_id, ArchetypeId::TIMBER_TREE);
        assert!(world.is_economic_order_target(tree_id));

        // Bare-terrain move promotes worker to DirectSquad and consumes a retinue slot.
        world.enqueue_command(
            0,
            faction,
            SimCommand::ContextualOrder {
                unit_ids: vec![worker_id],
                target_entity: None,
                target_pos: WorldPos::from_whole_meters(1, 0, 0),
            },
        );
        world.step(&terrain);
        let slot = world.entities.slot_of(worker_id).unwrap();
        assert_eq!(
            world.entities.control_modes[slot],
            ControlMode::DirectSquad
        );
        assert_eq!(
            world.economy.faction_influence[&faction].direct_squad_members,
            vec![worker_id]
        );

        // Entity-targeted harvest returns DirectSquad worker to Autonomous and frees retinue slot.
        world.enqueue_command(
            world.clock.tick,
            faction,
            SimCommand::ContextualOrder {
                unit_ids: vec![worker_id],
                target_entity: Some(tree_id),
                target_pos: tree_pos,
            },
        );
        world.step(&terrain);
        let slot = world.entities.slot_of(worker_id).unwrap();
        assert_eq!(world.entities.control_modes[slot], ControlMode::Autonomous);
        assert!(world.economy.faction_influence[&faction]
            .direct_squad_members
            .is_empty());
        assert!(matches!(
            world.worker_jobs.get(&worker_id).map(|j| j.task),
            Some(WorkerTask::HarvestingNode { node_id, .. }) if node_id == tree_id
        ));

        // Step until harvest completes and worker yields timber.
        for _ in 0..150 {
            world.step(&terrain);
        }
        let harvested: u64 = world
            .economy
            .ledger
            .get(&ItemKind::Timber)
            .map_or(0, |c| c.harvested_from_world);
        assert!(harvested > 0, "Autonomous worker must complete harvest");

        // Idle workbench + damaged tool triggers RepairingAtWorkbench and returns to Autonomous.
        let wb_pos = WorldPos::from_whole_meters(4, 0, 0);
        let wb_id = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::WORKBENCH,
            faction,
            owner: OwnerId::Faction(faction),
            flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
            pos: wb_pos,
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: 1024,
            sector_id,
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        world.init_entity_economy_tables(wb_id, ArchetypeId::WORKBENCH);
        world
            .economy
            .seed_tool_into_equipment(
                &world.registry,
                worker_id,
                ItemKind::StoneAxe,
            )
            .unwrap();
        if let Some(tool) = world
            .economy
            .equipment
            .get_mut(&worker_id)
            .and_then(|e| e.equipped_tool.as_mut())
        {
            tool.set_durability(Some(10));
        }

        world.enqueue_command(
            world.clock.tick,
            faction,
            SimCommand::SetControlMode {
                entity_id: worker_id,
                mode: ControlMode::DirectSquad,
            },
        );
        world.enqueue_command(
            world.clock.tick,
            faction,
            SimCommand::ContextualOrder {
                unit_ids: vec![worker_id],
                target_entity: Some(wb_id),
                target_pos: wb_pos,
            },
        );
        world.step(&terrain);
        let slot = world.entities.slot_of(worker_id).unwrap();
        assert_eq!(world.entities.control_modes[slot], ControlMode::Autonomous);
        assert_eq!(
            world.worker_jobs.get(&worker_id).map(|j| j.task),
            Some(WorkerTask::RepairingAtWorkbench {
                workbench_id: wb_id
            })
        );
    }

    #[test]
    fn contextual_order_direct_squad_to_autonomous_construction_without_materials(
    ) {
        let terrain = FlatTerrainQuery::default();
        let mut world = SimWorld::new(202, SimConfig::default());
        let faction = FactionId(1);
        let sector_id = world_geo::SectorId::new(0, 0, 0);

        let worker_id = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction,
            owner: OwnerId::Faction(faction),
            flags: EntityFlags::MOBILE,
            pos: WorldPos::ZERO,
            yaw: Bam16::ZERO,
            max_speed_units_s: 4608,
            radius_units: 460,
            sector_id,
            control_mode: ControlMode::DirectSquad,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });
        world.init_entity_economy_tables(worker_id, ArchetypeId::PIONEER);
        world
            .economy
            .faction_influence
            .entry(faction)
            .or_default()
            .direct_squad_members
            .push(worker_id);

        let site_pos = WorldPos::from_whole_meters(6, 0, 0);
        world.enqueue_command(
            0,
            faction,
            SimCommand::PlaceBlueprint {
                archetype_id: ArchetypeId::STOCKPILE,
                pos: site_pos,
                yaw: Bam16::ZERO,
                snap_grid_fp: Some(FIXED_SCALE),
            },
        );
        world.step(&terrain);

        let site_id = *world.economy.construction_sites.keys().next().unwrap();
        assert!(world.is_economic_order_target(site_id));

        // Issue ContextualOrder to construction site when no materials are available yet:
        // DirectSquad worker returns to Autonomous Idle and moves toward site_pos.
        world.enqueue_command(
            world.clock.tick,
            faction,
            SimCommand::ContextualOrder {
                unit_ids: vec![worker_id],
                target_entity: Some(site_id),
                target_pos: site_pos,
            },
        );
        world.step(&terrain);

        let slot = world.entities.slot_of(worker_id).unwrap();
        assert_eq!(world.entities.control_modes[slot], ControlMode::Autonomous);
        assert!(world.economy.faction_influence[&faction]
            .direct_squad_members
            .is_empty());
        assert_eq!(
            world.worker_jobs.get(&worker_id).map(|j| j.task),
            Some(WorkerTask::Idle)
        );
        assert_eq!(world.entities.move_targets[slot], Some(site_pos));

        // Now timber becomes available as a GroundPile; within 16 ticks step_worker_jobs assigns haul.
        let pile2_id = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::GROUND_PILE,
            faction: FactionId(0),
            owner: OwnerId::None,
            flags: EntityFlags::STATIONARY.union(EntityFlags::GROUND_PILE),
            pos: WorldPos::from_whole_meters(5, 0, 2),
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: (FIXED_SCALE as i32) / 3,
            sector_id,
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        world.economy.ground_piles.insert(
            pile2_id,
            GroundPileState {
                stacks: vec![ItemStack::new_internal(
                    ItemKind::Timber,
                    4,
                    None,
                )],
                dragged_by: None,
                decay_ticks_remaining: None,
            },
        );

        for _ in 0..8 {
            world.step(&terrain);
        }
        let haul_task = world.worker_jobs.get(&worker_id).map(|j| j.task);
        assert!(
            matches!(haul_task, Some(WorkerTask::MovingToPickup { .. })),
            "worker should autonomously claim haul for missing construction materials, got {haul_task:?}"
        );

        for _ in 0..16 {
            world.step(&terrain);
        }
        let build_task = world.worker_jobs.get(&worker_id).map(|j| j.task);
        assert!(
            matches!(
                build_task,
                Some(WorkerTask::MovingToDeliver { .. } | WorkerTask::WorkingSite { .. })
            ),
            "worker should proceed to deliver/build construction site, got {build_task:?}"
        );
    }

    #[test]
    fn validate_blueprint_placement_parity_and_reasons() {
        let registry = ArchetypeRegistry::default_p1();
        let geology = ProceduralGeology::new(GeologyConfig::default());
        let edits = TerrainEditLog::new();
        let terrain = GeologyTerrainQuery::new(&geology, &edits);

        // Non-buildable archetype
        assert_eq!(
            validate_blueprint_placement(
                &registry,
                &terrain,
                ArchetypeId::PIONEER,
                WorldPos::ZERO,
                None,
                false,
            ),
            Err(PlacementInvalidReason::NotBuildable)
        );
        assert_eq!(
            PlacementInvalidReason::NotBuildable.label(),
            "Blocked: Not Buildable"
        );
        assert_eq!(
            PlacementInvalidReason::OutOfBounds.label(),
            "Blocked: Out of Bounds"
        );
        assert_eq!(
            PlacementInvalidReason::BlockedWater.label(),
            "Blocked: Water"
        );
        assert_eq!(
            PlacementInvalidReason::BlockedSteepSlope.label(),
            "Blocked: Steep Slope"
        );
        assert_eq!(
            PlacementInvalidReason::DryAquifer.label(),
            "Blocked: Dry Aquifer"
        );
        assert_eq!(
            PlacementInvalidReason::BarrenSoil.label(),
            "Blocked: Barren Soil"
        );

        // Out of bounds on bounded flat terrain
        let bounded = FlatTerrainQuery::bounded(0, 10 * FIXED_SCALE);
        assert_eq!(
            validate_blueprint_placement(
                &registry,
                &bounded,
                ArchetypeId::STOCKPILE,
                WorldPos::from_whole_meters(9, 0, 0),
                Some(FIXED_SCALE),
                false,
            ),
            Err(PlacementInvalidReason::OutOfBounds)
        );

        // Water check on ProceduralGeology river center
        let river_x = geology.river_center_x_fp(0);
        assert_eq!(
            validate_blueprint_placement(
                &registry,
                &terrain,
                ArchetypeId::STOCKPILE,
                WorldPos::new(river_x, 0, 0),
                None,
                false,
            ),
            Err(PlacementInvalidReason::BlockedWater)
        );

        // Valid placement parity with SimCommand::PlaceBlueprint
        let mut dry_pos = None;
        for dx in 6..=40 {
            let p = WorldPos::new(river_x + dx * FIXED_SCALE, 0, 0);
            if let Ok(placed) = validate_blueprint_placement(
                &registry,
                &terrain,
                ArchetypeId::STOCKPILE,
                p,
                Some(FIXED_SCALE),
                false,
            ) {
                dry_pos = Some((p, placed));
                break;
            }
        }
        let (probe_pos, expected_placed) =
            dry_pos.expect("expected valid dry bank stockpile site");
        let mut world = SimWorld::new(7, SimConfig::default());
        world.enqueue_command(
            0,
            FactionId(1),
            SimCommand::PlaceBlueprint {
                archetype_id: ArchetypeId::STOCKPILE,
                pos: probe_pos,
                yaw: Bam16::ZERO,
                snap_grid_fp: Some(FIXED_SCALE),
            },
        );
        assert_eq!(world.pending_commands().len(), 1);
        world.step(&terrain);
        assert_eq!(world.pending_commands().len(), 0);
        assert_eq!(world.economy.construction_sites.len(), 1);
        let site_id = *world.economy.construction_sites.keys().next().unwrap();
        assert_eq!(world.entity_position(site_id), Some(expected_placed));
    }
}
