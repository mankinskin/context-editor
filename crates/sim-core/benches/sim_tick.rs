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
    AvatarStance,
    Bam16,
    ControlMode,
    EntityFlags,
    EntitySpawnSpec,
    FactionId,
    GeologyTerrainQuery,
    OwnerId,
    ProceduralGeology,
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

criterion_group!(
    benches,
    bench_geology_surface_throughput,
    bench_p0_canonical_tick,
    bench_crowded_spatial_hash_tick
);
criterion_main!(benches);
