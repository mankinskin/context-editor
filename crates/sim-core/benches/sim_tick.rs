//! Criterion benchmarks for deterministic `sim-core` CPU hot paths.

use criterion::{
    black_box,
    criterion_group,
    criterion_main,
    BatchSize,
    Criterion,
    Throughput,
};
use sim_core::{
    build_p0_lockstep_world,
    ArchetypeId,
    AvatarStance,
    Bam16,
    ConstructionSiteState,
    ControlMode,
    EntityFlags,
    EntityLifecycle,
    EntitySpawnSpec,
    FactionId,
    GeologyConfig,
    GeologyTerrainQuery,
    ItemKind,
    OwnerId,
    ProceduralGeology,
    RecipeId,
    SectorId,
    SimConfig,
    SimWorld,
    TerrainEditLog,
    TerrainQuery,
    WorldPos,
};
use world_geo::fixed_math::FIXED_SCALE;

const CROWDED_UNITS: usize = 2_000;

fn bench_geology_surface_throughput(c: &mut Criterion) {
    let geology = ProceduralGeology::default();
    let edits = TerrainEditLog::new();
    let points: Vec<_> = (0..1_024i64)
        .map(|i| WorldPos::from_whole_meters(i - 512, 0, (i * 37).rem_euclid(1_024) - 512))
        .collect();
    let mut group = c.benchmark_group("procedural_geology");
    group.throughput(Throughput::Elements(points.len() as u64));
    group.bench_function("sample_surface_1024", |b| {
        b.iter(|| {
            for point in &points {
                black_box(geology.sample_surface(black_box(*point), &edits));
            }
        });
    });
    group.finish();
}

fn bench_p0_canonical_tick(c: &mut Criterion) {
    let geology_cfg;
    let mut world;
    {
        let (initial, cfg) = build_p0_lockstep_world();
        geology_cfg = cfg;
        world = initial;
    }

    let geology = ProceduralGeology::new(geology_cfg);
    let edits = TerrainEditLog::new();
    let terrain = GeologyTerrainQuery::new(&geology, &edits);

    // Benchmark a representative active-command tick (the canonical trace's
    // multi-unit movement phase), while excluding fixture construction.
    for _ in 0..10 {
        world.step(&terrain);
    }
    let mut group = c.benchmark_group("sim_tick");
    group.throughput(Throughput::Elements(1));
    group.bench_function("p0_canonical_lockstep_one_tick", |b| {
        b.iter_batched(
            || world.clone(),
            |mut tick_world| {
                tick_world.step(&terrain);
                black_box(tick_world.state_hash());
            },
            BatchSize::SmallInput,
        );
    });
    group.finish();
}

fn crowded_world() -> SimWorld {
    let mut world = SimWorld::new(0x5030_5141_5F32_4B, SimConfig::default());
    let side = 50i64;
    for index in 0..CROWDED_UNITS {
        let x = (index as i64 % side) - side / 2;
        let z = (index as i64 / side) - side / 2;
        // A 0.4 m grid packs 2,000 mobiles into a 20 m × 16 m crowded area.
        let pos = WorldPos::from_whole_meters(x, 0, z);
        world.entities.spawn(EntitySpawnSpec {
            archetype_id: sim_core::ArchetypeId::WORKER_UNIT,
            faction: FactionId(1),
            owner: OwnerId::Faction(FactionId(1)),
            flags: EntityFlags::MOBILE,
            pos: WorldPos::new(pos.x * 2 / 5, 0, pos.z * 2 / 5),
            yaw: Bam16::ZERO,
            max_speed_units_s: (FIXED_SCALE as i32) / 2,
            radius_units: (FIXED_SCALE as i32) / 2,
            sector_id: SectorId::default(),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });
    }
    world
}

fn bench_crowded_spatial_hash_tick(c: &mut Criterion) {
    let world = crowded_world();
    let terrain = sim_core::FlatTerrainQuery::default();
    let mut group = c.benchmark_group("sim_tick");
    group.throughput(Throughput::Elements(CROWDED_UNITS as u64));
    group.bench_function("spatial_hash_crowded_2000_units_one_tick", |b| {
        b.iter_batched(
            || world.clone(),
            |mut tick_world| {
                tick_world.step(black_box(&terrain as &dyn TerrainQuery));
                black_box(tick_world.state_hash());
            },
            BatchSize::SmallInput,
        );
    });
    group.finish();
}

fn p1_mixed_economy_world() -> (SimWorld, GeologyConfig) {
    let geology_cfg = GeologyConfig::default();
    let geology = ProceduralGeology::new(geology_cfg);
    let edits = TerrainEditLog::new();
    let terrain = GeologyTerrainQuery::new(&geology, &edits);

    let mut world = SimWorld::new(0x5031_4D49_5845_44, SimConfig::default());
    let faction = FactionId(1);
    let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;

    let sample_ground_pos = |dx_m: i64, dz_m: i64| -> WorldPos {
        let mut x_m = river_x_m + dx_m;
        // Keep spawns out of the river channel so workers walk on dry ground.
        if (dx_m).abs() < 8 {
            x_m = if dx_m >= 0 { river_x_m + 10 } else { river_x_m - 10 };
        }
        let probe = WorldPos::from_whole_meters(x_m, 0, dz_m);
        let y = terrain
            .sample_surface(probe)
            .map_or(0, |s| s.ground_y.max(s.water_surface_y));
        WorldPos::new(probe.x, y, probe.z)
    };

    // 250 harvestable flora/mineral nodes spread across valley sectors.
    let harvest_arches = [
        ArchetypeId::TIMBER_TREE,
        ArchetypeId::BERRY_BUSH,
        ArchetypeId::STONE_OUTCROP,
        ArchetypeId::IRON_OUTCROP,
    ];
    for i in 0..250usize {
        let col = (i % 25) as i64 - 12;
        let row = (i / 25) as i64 - 5;
        let pos = sample_ground_pos(col * 12 + 4, row * 28 + 4);
        let arch = harvest_arches[i % harvest_arches.len()];
        let sector_id = world
            .config
            .topology
            .sector_id_of(pos, world.config.sector_size_fp);
        let id = world.entities.spawn(EntitySpawnSpec {
            archetype_id: arch,
            faction: FactionId(0),
            owner: OwnerId::None,
            flags: EntityFlags::STATIONARY,
            pos,
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: (FIXED_SCALE as i32) / 2,
            sector_id,
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        world.init_entity_economy_tables(id, arch);
    }

    // 250 economic targets: 50 STOCKPILEs, 50 CONSTRUCTION_SITEs, 50 WORKBENCHes, 50 GROUND_PILEs, 50 HANDCARTs.
    for i in 0..250usize {
        let col = (i % 25) as i64 - 12;
        let row = (i / 25) as i64 - 5;
        let pos = sample_ground_pos(col * 12 - 4, row * 28 - 4);
        let sector_id = world
            .config
            .topology
            .sector_id_of(pos, world.config.sector_size_fp);
        match i % 5 {
            0 => {
                // STOCKPILE seeded with Timber, RawStone, Berries.
                let id = world.entities.spawn(EntitySpawnSpec {
                    archetype_id: ArchetypeId::STOCKPILE,
                    faction,
                    owner: OwnerId::Faction(faction),
                    flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
                    pos,
                    yaw: Bam16::ZERO,
                    max_speed_units_s: 0,
                    radius_units: FIXED_SCALE as i32,
                    sector_id,
                    control_mode: ControlMode::Autonomous,
                    avatar_stance: AvatarStance::HoldAndGuard,
                });
                world.init_entity_economy_tables(id, ArchetypeId::STOCKPILE);
                let _ = world.economy.seed_item_into_storage(
                    &world.registry,
                    id,
                    ItemKind::Timber,
                    8,
                );
                let _ = world.economy.seed_item_into_storage(
                    &world.registry,
                    id,
                    ItemKind::RawStone,
                    8,
                );
                let _ = world.economy.seed_item_into_storage(
                    &world.registry,
                    id,
                    ItemKind::Berries,
                    6,
                );
            }
            1 => {
                // CONSTRUCTION_SITE (SHELTER blueprint needing Timber/RawStone + work).
                let id = world.entities.spawn(EntitySpawnSpec {
                    archetype_id: ArchetypeId::SHELTER,
                    faction,
                    owner: OwnerId::Faction(faction),
                    flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
                    pos,
                    yaw: Bam16::ZERO,
                    max_speed_units_s: 0,
                    radius_units: FIXED_SCALE as i32,
                    sector_id,
                    control_mode: ControlMode::Autonomous,
                    avatar_stance: AvatarStance::HoldAndGuard,
                });
                if let Some(slot) = world.entities.slot_of(id) {
                    world.entities.lifecycles[slot] = EntityLifecycle::Blueprint;
                }
                let spec = world
                    .registry
                    .archetype(ArchetypeId::SHELTER)
                    .and_then(|a| a.build_spec.as_ref());
                let (required, work_total_ticks) = spec.map_or_else(
                    || (vec![(ItemKind::Timber, 4)], 100),
                    |s| (s.costs.clone(), s.work_ticks),
                );
                world.economy.construction_sites.insert(
                    id,
                    ConstructionSiteState {
                        target_archetype: ArchetypeId::SHELTER,
                        required,
                        delivered: Vec::new(),
                        reserved_incoming: Default::default(),
                        work_done_ticks: 0,
                        work_total_ticks,
                        pad_flattened: false,
                        prioritized: false,
                    },
                );
            }
            2 => {
                // WORKBENCH with an active recipe.
                let id = world.entities.spawn(EntitySpawnSpec {
                    archetype_id: ArchetypeId::WORKBENCH,
                    faction,
                    owner: OwnerId::Faction(faction),
                    flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
                    pos,
                    yaw: Bam16::ZERO,
                    max_speed_units_s: 0,
                    radius_units: FIXED_SCALE as i32,
                    sector_id,
                    control_mode: ControlMode::Autonomous,
                    avatar_stance: AvatarStance::HoldAndGuard,
                });
                world.init_entity_economy_tables(id, ArchetypeId::WORKBENCH);
                if let Some(prod) = world.economy.production.get_mut(&id) {
                    prod.active_recipe = Some(RecipeId::CRAFT_STONE_AXE);
                }
            }
            3 => {
                // GROUND_PILE seeded with Timber and RawStone.
                let id = world.entities.spawn(EntitySpawnSpec {
                    archetype_id: ArchetypeId::GROUND_PILE,
                    faction,
                    owner: OwnerId::Faction(faction),
                    flags: EntityFlags::STATIONARY.union(EntityFlags::GROUND_PILE),
                    pos,
                    yaw: Bam16::ZERO,
                    max_speed_units_s: 0,
                    radius_units: (FIXED_SCALE as i32) / 2,
                    sector_id,
                    control_mode: ControlMode::Autonomous,
                    avatar_stance: AvatarStance::HoldAndGuard,
                });
                world.init_entity_economy_tables(id, ArchetypeId::GROUND_PILE);
                let _ = world.economy.seed_item_into_storage(
                    &world.registry,
                    id,
                    ItemKind::Timber,
                    4,
                );
                let _ = world.economy.seed_item_into_storage(
                    &world.registry,
                    id,
                    ItemKind::RawStone,
                    4,
                );
            }
            _ => {
                // HANDCART.
                let id = world.entities.spawn(EntitySpawnSpec {
                    archetype_id: ArchetypeId::HANDCART,
                    faction,
                    owner: OwnerId::Faction(faction),
                    flags: EntityFlags::MOBILE,
                    pos,
                    yaw: Bam16::ZERO,
                    max_speed_units_s: 3 * FIXED_SCALE as i32,
                    radius_units: (FIXED_SCALE as i32) / 2,
                    sector_id,
                    control_mode: ControlMode::Autonomous,
                    avatar_stance: AvatarStance::HoldAndGuard,
                });
                world.init_entity_economy_tables(id, ArchetypeId::HANDCART);
            }
        }
    }

    // 2,000 active PIONEER workers spread across valley sectors.
    for i in 0..2_000usize {
        let col = (i % 50) as i64 - 25;
        let row = (i / 50) as i64 - 20;
        let pos = sample_ground_pos(col * 6, row * 7);
        let sector_id = world
            .config
            .topology
            .sector_id_of(pos, world.config.sector_size_fp);
        let id = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction,
            owner: OwnerId::Faction(faction),
            flags: EntityFlags::MOBILE,
            pos,
            yaw: Bam16::ZERO,
            max_speed_units_s: 4608,
            radius_units: 460,
            sector_id,
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });
        world.init_entity_economy_tables(id, ArchetypeId::PIONEER);
    }

    // Warm up 20 ticks so contracts, reservations, hauling, gathering, building,
    // ecology growth, and SurfaceWearMap updates are actively firing.
    for _ in 0..20 {
        world.step(&terrain);
    }
    (world, geology_cfg)
}

fn bench_p1_mixed_economy_tick(c: &mut Criterion) {
    let (world, geology_cfg) = p1_mixed_economy_world();
    let geology = ProceduralGeology::new(geology_cfg);
    let edits = TerrainEditLog::new();
    let terrain = GeologyTerrainQuery::new(&geology, &edits);

    let mut group = c.benchmark_group("sim_tick");
    group.throughput(Throughput::Elements(1));
    group.bench_function("p1_mixed_economy_2000_workers_500_nodes", |b| {
        b.iter_batched(
            || world.clone(),
            |mut tick_world| {
                tick_world.step(black_box(&terrain as &dyn TerrainQuery));
                black_box(tick_world.clock.tick);
            },
            BatchSize::SmallInput,
        );
    });
    group.bench_function("p1_mixed_economy_2500_entities_state_hash", |b| {
        b.iter(|| {
            black_box(world.state_hash());
        });
    });
    group.finish();
}

criterion_group!(
    benches,
    bench_geology_surface_throughput,
    bench_p0_canonical_tick,
    bench_crowded_spatial_hash_tick,
    bench_p1_mixed_economy_tick
);
criterion_main!(benches);
