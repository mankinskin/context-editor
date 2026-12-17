//! `world-geo` — Zero-Bevy deterministic leaf crate for planetary coordinates,
//! fixed-point math, surface topology, procedural geology, and terrain edits.
//!
//! # Crate DAG Invariant (Option A2)
//! Both `crates/voxel-svo` and `crates/sim-core` depend directly on `world-geo`
//! (and `sim-core` re-exports these primitives). Keeping `world-geo` free of Bevy,
//! GPU, UI, and `sim-core` dependencies preserves strict Cargo DAG acyclicity
//! from `P0` through `P6` (`BrickPool` / `TerrainEditOp` BVH).
//!
//! # Determinism Invariant
//! All authoritative coordinate, topology, geology, and terrain-edit calculations
//! use integer / fixed-point math only (zero host `f32`/`f64` transcendentals).
//! Floating-point conversion helpers (`from_meters`, `to_meters_f64`,
//! `relative_to_f32`) are strictly for read-only presentation/GPU transforms.

pub mod coords;
pub mod fixed_math;
pub mod geology;
pub mod topology;
pub mod wear;

/// Default surface voxel size in meters for `apps/econ-rts` (`P0` locked contract).
pub const DEFAULT_SURFACE_VOXEL_SCALE_M: f32 = 0.5;

/// Default sector edge length in meters (`64 m × 64 m`).
pub const DEFAULT_SECTOR_SIZE_M: i64 = 64;

pub use coords::{Bam16, WorldPos, WorldVel};
pub use geology::{
    GeologyConfig, ProceduralGeology, SubstrateKind, SurfaceSample, TerrainEditLog, TerrainEditOp,
};
pub use topology::{
    compute_sector_weather, cube_face_uv_to_dir, world_pos_to_cube_face_uv, SectorId,
    SectorWeather, SurfaceFrame, SurfaceTopology,
};
pub use wear::{wear_tier, SurfaceWearMap, WEAR_CELL_SIZE_M};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixed_math::{
        atan2_bam16, dot3_q15, isqrt_u128, sin_cos_q15, FIXED_SCALE, Q15_ONE,
    };

    #[test]
    fn isqrt_u128_edge_cases_and_earth_scale() {
        assert_eq!(isqrt_u128(0), 0);
        assert_eq!(isqrt_u128(1), 1);
        assert_eq!(isqrt_u128(2), 1);
        assert_eq!(isqrt_u128(3), 1);
        assert_eq!(isqrt_u128(4), 2);
        assert_eq!(isqrt_u128(u128::MAX), u64::MAX);

        let max_sq = (u64::MAX as u128) * (u64::MAX as u128);
        assert_eq!(isqrt_u128(max_sq), u64::MAX);
        assert_eq!(isqrt_u128(max_sq - 1), u64::MAX - 1);

        // Earth radius in fixed-point units: 6_371_000 * 1024
        let r_fp = 6_371_000u128 * (FIXED_SCALE as u128);
        assert_eq!(isqrt_u128(r_fp * r_fp), r_fp as u64);
        assert_eq!(isqrt_u128(3 * r_fp * r_fp), ((r_fp as f64) * 3.0_f64.sqrt()).floor() as u64);
    }

    #[test]
    fn sin_cos_q15_cardinals_and_pythagorean_accuracy() {
        assert_eq!(sin_cos_q15(Bam16(0)), (0, Q15_ONE as i16));
        assert_eq!(sin_cos_q15(Bam16::QUARTER_TURN), (Q15_ONE as i16, 0));
        assert_eq!(sin_cos_q15(Bam16::HALF_TURN), (0, -(Q15_ONE as i16)));
        assert_eq!(
            sin_cos_q15(Bam16::THREE_QUARTER_TURN),
            (-(Q15_ONE as i16), 0)
        );

        let q15_sq = (Q15_ONE as i64) * (Q15_ONE as i64);
        let mut max_sin_err = 0i32;
        let mut max_cos_err = 0i32;
        for step in (0..65_536u32).step_by(17) {
            let b = Bam16(step as u16);
            let (s, c) = sin_cos_q15(b);
            let rad = (step as f64) * core::f64::consts::TAU / 65_536.0;
            let ref_s = (rad.sin() * (Q15_ONE as f64)).round() as i32;
            let ref_c = (rad.cos() * (Q15_ONE as f64)).round() as i32;
            max_sin_err = max_sin_err.max((s as i32 - ref_s).abs());
            max_cos_err = max_cos_err.max((c as i32 - ref_c).abs());

            let mag_sq = (s as i64) * (s as i64) + (c as i64) * (c as i64);
            assert!(
                (mag_sq - q15_sq).abs() <= 4 * (Q15_ONE as i64),
                "sin^2+cos^2 drifted at angle {step}: {mag_sq} vs {q15_sq}"
            );
        }
        assert!(max_sin_err <= 2, "max sin error {max_sin_err} > 2 LSB");
        assert!(max_cos_err <= 2, "max cos error {max_cos_err} > 2 LSB");
    }

    #[test]
    fn atan2_bam16_cardinals_and_round_trip() {
        assert_eq!(atan2_bam16(0, 0), Bam16(0));
        assert_eq!(atan2_bam16(0, 100), Bam16(0));
        assert_eq!(atan2_bam16(100, 0), Bam16::QUARTER_TURN);
        assert_eq!(atan2_bam16(0, -100), Bam16::HALF_TURN);
        assert_eq!(atan2_bam16(-100, 0), Bam16::THREE_QUARTER_TURN);
        assert_eq!(atan2_bam16(i64::MIN, i64::MIN).0, 40_960);

        for step in (0..65_536u32).step_by(61) {
            let angle = Bam16(step as u16);
            let (s, c) = sin_cos_q15(angle);
            let recovered = atan2_bam16(s as i64, c as i64);
            let err = angle.signed_delta(recovered).abs();
            assert!(
                err <= 16,
                "atan2(sin, cos) round-trip error {err} > 16 BAM16 at {step} (got {})",
                recovered.0
            );
        }
    }

    #[test]
    fn earth_radius_cube_sphere_projection_seams_and_antipodes() {
        let topo = SurfaceTopology::CubeSpherePlanet {
            radius_mm: SurfaceTopology::EARTH_RADIUS_MM,
        };
        let r_fp = topo.radius_fp();
        assert_eq!(r_fp, 6_371_000 * FIXED_SCALE);

        // Test all 6 face centers, cube-face seams/corners, poles, and antipodal pairs.
        let samples = [
            WorldPos::new(r_fp, 0, 0),
            WorldPos::new(-r_fp, 0, 0),
            WorldPos::new(0, r_fp, 0),
            WorldPos::new(0, -r_fp, 0),
            WorldPos::new(0, 0, r_fp),
            WorldPos::new(0, 0, -r_fp),
            WorldPos::new(r_fp, r_fp, 0),          // 2-face seam
            WorldPos::new(r_fp, r_fp, r_fp),       // 3-face corner
            WorldPos::new(-r_fp / 2, r_fp, -r_fp), // arbitrary off-surface point
        ];

        for p in samples {
            let proj = topo.project_to_surface(p);
            let dist = WorldPos::ZERO.distance_fp(proj) as i64;
            assert!(
                (dist - r_fp).abs() <= 1,
                "radial projection error > 1 fp unit (< 1 mm): dist={dist}, r_fp={r_fp}, p={p:?}"
            );

            let frame = topo.surface_frame(p);
            let north = frame.tangent_north_q15();
            // Unit norm check in Q15 (within small integer rounding)
            let n_dot = dot3_q15(frame.normal_up_q15, frame.normal_up_q15);
            let e_dot = dot3_q15(frame.tangent_east_q15, frame.tangent_east_q15);
            let no_dot = dot3_q15(north, north);
            assert!((n_dot - Q15_ONE).abs() <= 4, "normal norm_q15: {n_dot}");
            assert!((e_dot - Q15_ONE).abs() <= 4, "east norm_q15: {e_dot}");
            assert!((no_dot - Q15_ONE).abs() <= 4, "north norm_q15: {no_dot}");

            // Orthogonality check
            assert!(dot3_q15(frame.normal_up_q15, frame.tangent_east_q15).abs() <= 4);
            assert!(dot3_q15(frame.normal_up_q15, north).abs() <= 4);
            assert!(dot3_q15(frame.tangent_east_q15, north).abs() <= 4);

            // Antipodal negation check
            let anti_frame = topo.surface_frame(-p);
            assert_eq!(
                anti_frame.normal_up_q15,
                [
                    -frame.normal_up_q15[0],
                    -frame.normal_up_q15[1],
                    -frame.normal_up_q15[2]
                ]
            );
        }
    }

    #[test]
    fn cube_sphere_sector_mapping_covers_all_six_faces() {
        let topo = SurfaceTopology::CubeSpherePlanet {
            radius_mm: SurfaceTopology::EARTH_RADIUS_MM,
        };
        let sector_size = DEFAULT_SECTOR_SIZE_M * FIXED_SCALE;
        let r = topo.radius_fp();
        let face_dirs = [
            WorldPos::new(r, 12_000, -8_000),
            WorldPos::new(-r, 12_000, 8_000),
            WorldPos::new(8_000, r, -12_000),
            WorldPos::new(8_000, -r, 12_000),
            WorldPos::new(8_000, 12_000, r),
            WorldPos::new(-8_000, 12_000, -r),
        ];
        for (expected_face, pos) in face_dirs.into_iter().enumerate() {
            let sid = topo.sector_id_of(pos, sector_size);
            assert_eq!(sid.face as usize, expected_face);
            let center = topo.sector_center(sid, sector_size);
            let round_trip = topo.sector_id_of(center, sector_size);
            assert_eq!(round_trip, sid);
        }
    }

    #[test]
    fn sector_weather_is_deterministic_and_sensitive_to_inputs() {
        let s0 = SectorId::new(0, 12, -5);
        let s1 = SectorId::new(0, 13, -5);
        let w_a = compute_sector_weather(0xDEAD_BEEF, 400, s0, 20_000, 15 * 256);
        let w_b = compute_sector_weather(0xDEAD_BEEF, 400, s0, 20_000, 15 * 256);
        let w_other_sector = compute_sector_weather(0xDEAD_BEEF, 400, s1, 20_000, 15 * 256);
        let w_other_seed = compute_sector_weather(0xCAFE_BABE, 400, s0, 20_000, 15 * 256);
        assert_eq!(w_a, w_b);
        assert_ne!(w_a, w_other_sector);
        assert_ne!(w_a, w_other_seed);
    }

    #[test]
    fn upland_river_continuity_aquifer_and_strata() {
        let geo = ProceduralGeology::default();
        let edits = TerrainEditLog::new();

        let mut prev_water_y = i64::MAX;
        for z_m in (-180..=220).step_by(8) {
            let z_fp = z_m * FIXED_SCALE;
            let cx = geo.river_center_x_fp(z_fp);
            let s = geo
                .sample_surface(WorldPos::new(cx, 0, z_fp), &edits)
                .expect("river sample");
            assert!(
                s.water_surface_y > s.ground_y,
                "river at z={z_m}m must have open water: water_y={} <= ground_y={}",
                s.water_surface_y,
                s.ground_y
            );
            assert!(
                s.water_surface_y <= prev_water_y,
                "river water_surface_y must be monotonically non-increasing downstream: z={z_m}m {} > {}",
                s.water_surface_y,
                prev_water_y
            );
            assert_eq!(s.water_table_depth_q8, 0);
            assert_eq!(s.substrate, SubstrateKind::AlluvialSilt);
            prev_water_y = s.water_surface_y;
        }

        // Compare shallow water table near bank vs deeper water table on upland ridge.
        let z_fp = 0;
        let cx = geo.river_center_x_fp(z_fp);
        let bank = geo
            .sample_surface(WorldPos::new(cx + 8 * FIXED_SCALE, 0, z_fp), &edits)
            .unwrap();
        let ridge = geo
            .sample_surface(WorldPos::new(cx + 120 * FIXED_SCALE, 0, z_fp), &edits)
            .unwrap();
        assert!(
            bank.water_table_depth_q8 < ridge.water_table_depth_q8,
            "water table should be shallower near bank ({}) than on ridge ({})",
            bank.water_table_depth_q8,
            ridge.water_table_depth_q8
        );
    }

    #[test]
    fn terrain_edits_modify_surface_and_hash_deterministically() {
        let geo = ProceduralGeology::default();
        let mut edits_a = TerrainEditLog::new();
        let mut edits_b = TerrainEditLog::new();

        let target = WorldPos::from_whole_meters(48, 0, 12);
        let base = geo.sample_surface(target, &edits_a).unwrap();

        let crater = TerrainEditOp::CraterImpact {
            center: target,
            radius_fp: 12 * FIXED_SCALE,
            depth_fp: 6 * FIXED_SCALE,
            rim_height_fp: 2 * FIXED_SCALE,
        };
        let pad = TerrainEditOp::FlattenPad {
            center: WorldPos::from_whole_meters(-40, 0, 20),
            half_extents_fp: [4 * FIXED_SCALE, 4 * FIXED_SCALE],
            target_y: 12 * FIXED_SCALE,
            yaw: Bam16(Bam16::QUARTER_TURN.0 / 2),
        };
        edits_a.push(crater);
        edits_a.push(pad);
        edits_b.push(crater);
        edits_b.push(pad);

        let after_crater = geo.sample_surface(target, &edits_a).unwrap();
        assert!(after_crater.ground_y < base.ground_y);
        assert_eq!(after_crater.substrate, SubstrateKind::IronVein);

        let after_pad = geo
            .sample_surface(WorldPos::from_whole_meters(-40, 0, 20), &edits_a)
            .unwrap();
        assert_eq!(after_pad.ground_y, 12 * FIXED_SCALE);

        let mut ha = 0xCBF2_9CE4_8422_2325u64;
        let mut hb = 0xCBF2_9CE4_8422_2325u64;
        edits_a.hash_into(&mut ha);
        edits_b.hash_into(&mut hb);
        assert_eq!(ha, hb);
        assert_ne!(ha, 0xCBF2_9CE4_8422_2325u64);
    }
}
