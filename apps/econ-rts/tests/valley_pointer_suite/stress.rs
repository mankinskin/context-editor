use super::*;

fn add_target(
    fx: &mut ValleySuiteFixture,
    archetype_id: ArchetypeId,
    x: i64,
    z: i64,
) -> SimEntityId {
    let world = fx.harness.app.world_mut();
    let geology = world.resource::<WorldGenConfig>().geology();
    let mut res = world.resource_mut::<SimWorldRes>();
    let sim = &mut res.0;
    let base = sim.entity_position(fx.aliases.worker_0).unwrap();
    let mut pos =
        WorldPos::new(base.x + x * FIXED_SCALE, 0, base.z + z * FIXED_SCALE);
    pos.y = GeologyTerrainQuery::new(&geology, &sim.terrain_edits)
        .sample_surface(pos)
        .unwrap()
        .ground_y;
    let id = sim.entities.spawn(EntitySpawnSpec {
        archetype_id,
        faction: FactionId(0),
        owner: OwnerId::None,
        flags: EntityFlags::STATIONARY,
        pos,
        yaw: Bam16::ZERO,
        max_speed_units_s: 0,
        radius_units: FIXED_SCALE as i32,
        sector_id: sim
            .config
            .topology
            .sector_id_of(pos, sim.config.sector_size_fp),
        control_mode: ControlMode::Autonomous,
        avatar_stance: AvatarStance::HoldAndGuard,
    });
    sim.init_entity_economy_tables(id, archetype_id);
    id
}

fn expected(
    fx: &ValleySuiteFixture,
    px: Vec2,
) -> Option<GenerationSafeId> {
    let (vp, proj, cam) = live_camera_params(fx);
    let world = fx.harness.app.world();
    cpu_oracle::pick_at_px(
        px,
        vp,
        &proj,
        &cam,
        world.resource::<WorldGenConfig>(),
        world.resource::<FloatingOrigin>().world_origin,
        &world.resource::<SimWorldRes>().0,
        512.,
    )
    .entity_id()
}

fn check_click(
    fx: &mut ValleySuiteFixture,
    px: Vec2,
    case: usize,
) {
    let want = expected(fx, px);
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    fx.harness
        .click_viewport(px, MouseButtonKind::Left, tick)
        .unwrap();
    let sel = fx.harness.app.world().resource::<RtsSelectionState>();
    assert_eq!(
        sel.selected_units
            .iter()
            .copied()
            .map(to_gen_id)
            .collect::<Vec<_>>(),
        want.into_iter().collect::<Vec<_>>(),
        "case {case} at {px:?}"
    );
}

#[test]
fn seeded_valley_picking() {
    let _guard = lock_global_state();
    for dpr in [1., 2.] {
        let mut fx = build_valley_pointer_suite("econ_rts/seeded_picking", dpr);
        step1_ready_barrier(&fx);
        fx.harness
            .app
            .world_mut()
            .resource_mut::<SimControl>()
            .paused = true;
        let targets = [
            (fx.aliases.worker_front, 1.50),
            (fx.aliases.tree_near, 2.0),
            (add_target(&mut fx, ArchetypeId::STONE_OUTCROP, 6, -3), 0.7),
            (add_target(&mut fx, ArchetypeId::IRON_OUTCROP, 6, 2), 0.7),
            (add_target(&mut fx, ArchetypeId::STOCKPILE, 1, 6), 0.62),
            (add_target(&mut fx, ArchetypeId::LOOSE_STONE, 3, 2), 0.15),
        ];
        let mut seed = 0x17c0ffeeu32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16777216. - 0.5
        };
        let mut overlaps = 0;
        let mut hits = [0; 6];
        for i in 0..100 {
            if i % 5 == 0 {
                let tick = fx.probe.sim_tick(fx.harness.app.world());
                let delta = if i % 10 == 0 { 0.1 } else { -0.1 };
                fx.harness
                    .wheel(Some(Vec2::new(480., 320.)), delta, tick)
                    .unwrap();
            }
            let class = i % targets.len();
            let (id, height) = targets[class];
            let (vp, proj, cam) = live_camera_params(&fx);
            let center = cpu_oracle::project_render_point(
                live_entity_aim_render(&fx, id, height),
                vp,
                &proj,
                &cam,
            )
            .unwrap();
            let px = (0..100)
                .map(|_| center + Vec2::new(next(), next()) * 12.)
                .find(|&p| expected(&fx, p) == Some(to_gen_id(id)))
                .unwrap_or_else(|| {
                    panic!("class {class} invisible at {center:?}")
                });
            assert_in_viewport(px, vp, "stress");
            if class == 0 {
                let world = fx.harness.app.world();
                let sim = &world.resource::<SimWorldRes>().0;
                let (front, back) = cpu_oracle::intersect_pair_cylinders_at_px(
                    px,
                    vp,
                    &proj,
                    &cam,
                    world.resource::<WorldGenConfig>(),
                    world.resource::<FloatingOrigin>().world_origin,
                    sim.entity_position(id).unwrap(),
                    sim.entity_position(fx.aliases.worker_back).unwrap(),
                );
                if let Some(t) = back {
                    assert!(front.unwrap() < t);
                    overlaps += 1;
                }
            }
            check_click(&mut fx, px, i);
            if class == 5 && hits[class] == 0 {
                // Step one logical pixel at a time until the independent ray leaves the scatter object.
                let outside = (1..64)
                    .map(|dx| px + Vec2::X * dx as f32)
                    .find(|&p| expected(&fx, p) != Some(to_gen_id(id)))
                    .expect("scatter edge");
                check_click(&mut fx, outside - Vec2::X, 100);
                check_click(&mut fx, outside, 101);
            }
            hits[class] += 1;
        }
        assert!(overlaps > 0);
        assert_eq!(hits, [17, 17, 17, 17, 16, 16]);
    }
}
