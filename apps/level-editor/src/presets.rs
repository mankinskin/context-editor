//! World preset functions for `apps/level-editor`.
//!
//! Each function has the signature `fn(&mut bevy::prelude::World)` and is
//! registered via [`editor_tools::register_world_presets`] before calling
//! [`ui_shell::launch_app`].
//!
//! Preset 0 — "Default Scene" is the rich bootstrap scene defined in
//! [`super::bootstrap::paint_default_scene`].
//!
//! Presets 1–4 are pure terrain variants that centre on the same scene
//! coordinates so the player spawns in a sensible location.

use bevy::prelude::*;
use voxel_svo::svo::{
    VoxelMaterial,
    VoxelWorld,
};

use crate::bootstrap::{
    SCENE_X,
    SCENE_Z,
    SVO_GROUND_Y,
};

// ---------------------------------------------------------------------------
// Preset 1 — Terrain
// ---------------------------------------------------------------------------

/// Rolling noise hills — grass, dirt, stone, sand biomes.
pub fn paint_terrain(world: &mut World) {
    let mut vw = world.resource_mut::<VoxelWorld>();
    let cx = SCENE_X as i32;
    let cz = SCENE_Z as i32;
    let fy = SVO_GROUND_Y as i32;

    let half = 120_i32;
    let grass = VoxelMaterial::new(60, 140, 40, 18);
    let dirt = VoxelMaterial::new(100, 70, 40, 22);
    let stone = VoxelMaterial::new(128, 128, 130, 28);
    let sand = VoxelMaterial::new(210, 190, 140, 24);

    for x in (cx - half)..(cx + half) {
        for z in (cz - half)..(cz + half) {
            let dx = (x - cx) as f32;
            let dz = (z - cz) as f32;
            let h = ((dx * 0.04).sin() * 3.0
                + (dz * 0.05).cos() * 3.0
                + ((dx * 0.015 + dz * 0.02).sin() * 5.0))
                as i32;
            let surface_y = fy + h;
            let top_mat = if h >= 4 {
                stone
            } else if h <= -2 {
                sand
            } else {
                grass
            };
            vw.set_voxel(IVec3::new(x, surface_y, z), top_mat);
            for dy in 1..4_i32 {
                vw.set_voxel(IVec3::new(x, surface_y - dy, z), dirt);
            }
            for dy in 4..12_i32 {
                vw.set_voxel(IVec3::new(x, surface_y - dy, z), stone);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Preset 2 — Flat
// ---------------------------------------------------------------------------

/// Uniform grass/dirt slab — good for building and testing.
pub fn paint_flat(world: &mut World) {
    let mut vw = world.resource_mut::<VoxelWorld>();
    let cx = SCENE_X as i32;
    let cz = SCENE_Z as i32;
    let fy = SVO_GROUND_Y as i32;

    let half = 120_i32;
    let grass = VoxelMaterial::new(60, 140, 40, 18);
    let dirt = VoxelMaterial::new(100, 70, 40, 22);

    for x in (cx - half)..(cx + half) {
        for z in (cz - half)..(cz + half) {
            for dy in 0..2_i32 {
                vw.set_voxel(IVec3::new(x, fy - dy, z), grass);
            }
            for dy in 2..6_i32 {
                vw.set_voxel(IVec3::new(x, fy - dy, z), dirt);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Preset 3 — Caves
// ---------------------------------------------------------------------------

/// Sine-wave surface with carved cave tunnels.
pub fn paint_caves(world: &mut World) {
    let mut vw = world.resource_mut::<VoxelWorld>();
    let cx = SCENE_X as i32;
    let cz = SCENE_Z as i32;
    let fy = SVO_GROUND_Y as i32;

    let half = 96_i32;
    let stone = VoxelMaterial::new(128, 128, 130, 28);
    let grass = VoxelMaterial::new(60, 140, 40, 18);

    for x in (cx - half)..(cx + half) {
        for z in (cz - half)..(cz + half) {
            let h_offset = ((x as f32 * 0.08).sin()
                * (z as f32 * 0.06).cos()
                * 4.0) as i32;
            let surface_y = fy + h_offset;
            vw.set_voxel(IVec3::new(x, surface_y, z), grass);
            for dy in 1..14_i32 {
                let y = surface_y - dy;
                let is_cave = ((x as f32 * 0.15).sin().abs()
                    + (z as f32 * 0.12).cos().abs())
                    > 1.6
                    && dy >= 4
                    && dy <= 9;
                if !is_cave {
                    vw.set_voxel(IVec3::new(x, y, z), stone);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Preset 4 — Empty
// ---------------------------------------------------------------------------

/// Cleared world — VoxelWorld is already reset by the kernel before this runs.
pub fn paint_empty(_world: &mut World) {}

// ---------------------------------------------------------------------------
// Preset 5 — Dynamic Physics Drop
// ---------------------------------------------------------------------------

/// Marker component for dynamic physics test bodies rendered via
/// `DiagramDrawBuffer` so their motion against mutable SVO chunk colliders is
/// immediately visible in the viewport.
#[derive(Component, Clone, Copy, Debug)]
pub struct PhysicsDropBody {
    pub half_extents: Vec3,
    pub color: LinearRgba,
}

/// Elevated destructible voxel bridge/platform over a lower catch basin, with
/// 3 dynamic Rapier rigid bodies dropped onto the platform. Carving voxels
/// under a body causes it to fall into the catch basin.
pub fn paint_physics_drop(world: &mut World) {
    use bevy_rapier3d::prelude::*;
    use editor_tools::{
        PickBounds,
        PresetTransient,
    };

    let cx = SCENE_X as i32;
    let cz = SCENE_Z as i32;
    let fy = SVO_GROUND_Y as i32;

    let platform_mat = VoxelMaterial::new(190, 150, 95, 18);
    let pillar_mat = VoxelMaterial::new(110, 115, 125, 24);
    let basin_mat = VoxelMaterial::new(55, 115, 65, 22);

    {
        let mut vw = world.resource_mut::<VoxelWorld>();

        // Lower catch basin 14 voxels below the upper platform.
        for x in (cx - 24)..=(cx + 24) {
            for z in (cz - 24)..=(cz + 24) {
                for dy in 0..3 {
                    vw.set_voxel(IVec3::new(x, fy - 14 - dy, z), basin_mat);
                }
            }
        }

        // Upper destructible platform (2 voxels thick, top surface = fy + 1 = FLOOR_Y).
        for x in (cx - 12)..=(cx + 12) {
            for z in (cz - 8)..=(cz + 8) {
                vw.set_voxel(IVec3::new(x, fy, z), platform_mat);
                vw.set_voxel(IVec3::new(x, fy - 1, z), platform_mat);
            }
        }

        // Four corner support pillars connecting platform to basin.
        for &(px, pz) in &[
            (cx - 11, cz - 7),
            (cx + 11, cz - 7),
            (cx - 11, cz + 7),
            (cx + 11, cz + 7),
        ] {
            for y in (fy - 13)..(fy - 1) {
                vw.set_voxel(IVec3::new(px, y, pz), pillar_mat);
                vw.set_voxel(IVec3::new(px + 1, y, pz), pillar_mat);
            }
        }
    }

    let drop_y = (fy as f32) + 8.0;
    world.spawn((
        Name::new("Drop Crate A"),
        PresetTransient,
        PhysicsDropBody {
            half_extents: Vec3::splat(1.2),
            color: LinearRgba::new(1.0, 0.45, 0.15, 1.0),
        },
        PickBounds::new(Vec3::splat(1.4)),
        Transform::from_xyz(SCENE_X - 5.0, drop_y, SCENE_Z),
        RigidBody::Dynamic,
        Collider::cuboid(1.2, 1.2, 1.2),
    ));
    world.spawn((
        Name::new("Drop Crate B"),
        PresetTransient,
        PhysicsDropBody {
            half_extents: Vec3::new(1.5, 1.0, 1.5),
            color: LinearRgba::new(0.25, 0.85, 1.0, 1.0),
        },
        PickBounds::new(Vec3::new(1.6, 1.2, 1.6)),
        Transform::from_xyz(SCENE_X, drop_y + 3.0, SCENE_Z),
        RigidBody::Dynamic,
        Collider::cuboid(1.5, 1.0, 1.5),
    ));
    world.spawn((
        Name::new("Drop Crate C"),
        PresetTransient,
        PhysicsDropBody {
            half_extents: Vec3::splat(1.0),
            color: LinearRgba::new(0.95, 0.85, 0.2, 1.0),
        },
        PickBounds::new(Vec3::splat(1.2)),
        Transform::from_xyz(SCENE_X + 5.0, drop_y + 6.0, SCENE_Z),
        RigidBody::Dynamic,
        Collider::cuboid(1.0, 1.0, 1.0),
    ));
}

// ---------------------------------------------------------------------------
// Preset 6 — Calibration Grid (SVO ↔ Diagram Alignment & Depth-Bridge Debug)
// ---------------------------------------------------------------------------

/// Transient alignment marker rendered via `DiagramDrawBuffer` to verify exact
/// sub-pixel lockstep between SVO ray-marching, depth bridge, and 3D lines.
#[derive(Component, Clone, Copy, Debug)]
pub struct CalibrationMarker {
    pub min: Vec3,
    pub max: Vec3,
    pub color: LinearRgba,
    pub show_axes: bool,
}

/// High-contrast checkerboard floor with stepped integer-corner voxel pillars
/// at near/mid/far distances and matching `DiagramDrawBuffer` corner AABBs,
/// crosshairs, and RGB origin axes.
pub fn paint_calibration_grid(world: &mut World) {
    use editor_tools::PresetTransient;

    let cx = SCENE_X as i32;
    let cz = SCENE_Z as i32;
    let fy = SVO_GROUND_Y as i32;

    let tile_a = VoxelMaterial::new(210, 214, 220, 26);
    let tile_b = VoxelMaterial::new(62, 68, 78, 26);
    let accent = VoxelMaterial::new(235, 175, 45, 20);
    let pillar_a = VoxelMaterial::new(90, 175, 225, 20);
    let pillar_b = VoxelMaterial::new(215, 105, 85, 20);
    let red_mat = VoxelMaterial::new(225, 55, 55, 18);
    let green_mat = VoxelMaterial::new(60, 205, 85, 18);
    let blue_mat = VoxelMaterial::new(65, 130, 235, 18);

    // Pillar definitions: (min_x, min_z, width_x, height_y, depth_z, material, marker_color).
    let pillars: [(i32, i32, i32, i32, i32, VoxelMaterial, LinearRgba); 6] = [
        (
            cx - 10,
            cz + 6,
            2,
            4,
            2,
            pillar_a,
            LinearRgba::new(0.2, 0.95, 1.0, 0.95),
        ),
        (
            cx + 8,
            cz + 6,
            2,
            6,
            2,
            pillar_b,
            LinearRgba::new(1.0, 0.45, 0.25, 0.95),
        ),
        (
            cx - 14,
            cz - 8,
            3,
            8,
            3,
            pillar_b,
            LinearRgba::new(1.0, 0.85, 0.2, 0.95),
        ),
        (
            cx + 11,
            cz - 8,
            3,
            10,
            3,
            pillar_a,
            LinearRgba::new(0.35, 1.0, 0.55, 0.95),
        ),
        (
            cx - 18,
            cz - 26,
            4,
            12,
            4,
            pillar_a,
            LinearRgba::new(0.85, 0.45, 1.0, 0.95),
        ),
        (
            cx + 14,
            cz - 26,
            4,
            14,
            4,
            pillar_b,
            LinearRgba::new(0.2, 0.95, 1.0, 0.95),
        ),
    ];

    {
        let mut vw = world.resource_mut::<VoxelWorld>();

        // 2×2 checkerboard floor with 8-voxel major grid lines.
        for x in (cx - 32)..=(cx + 32) {
            for z in (cz - 40)..=(cz + 24) {
                let is_major = (x - cx).rem_euclid(8) == 0
                    || (z - cz).rem_euclid(8) == 0;
                let checker =
                    ((x - cx).div_euclid(2) + (z - cz).div_euclid(2)) & 1 == 0;
                let mat = if is_major {
                    accent
                } else if checker {
                    tile_a
                } else {
                    tile_b
                };
                vw.set_voxel(IVec3::new(x, fy, z), mat);
                vw.set_voxel(IVec3::new(x, fy - 1, z), tile_b);
            }
        }

        // RGB voxel axis bars at origin (cx, fy + 1, cz) of length 6 voxels.
        for d in 0..6 {
            vw.set_voxel(IVec3::new(cx + d, fy + 1, cz), red_mat);
            vw.set_voxel(IVec3::new(cx, fy + 1 + d, cz), green_mat);
            vw.set_voxel(IVec3::new(cx, fy + 1, cz + d), blue_mat);
        }

        // Stepped calibration pillars at exact integer coordinates.
        for &(px, pz, wx, hy, dz, mat, _) in &pillars {
            for dx in 0..wx {
                for dy in 0..hy {
                    for dz_i in 0..dz {
                        let cell_mat = if dy == hy - 1 { accent } else { mat };
                        vw.set_voxel(
                            IVec3::new(px + dx, fy + 1 + dy, pz + dz_i),
                            cell_mat,
                        );
                    }
                }
            }
        }
    }

    // Spawn matching PresetTransient diagram markers hugging exact integer corners.
    world.spawn((
        PresetTransient,
        CalibrationMarker {
            min: Vec3::new(cx as f32, (fy + 1) as f32, cz as f32),
            max: Vec3::new((cx + 6) as f32, (fy + 7) as f32, (cz + 6) as f32),
            color: LinearRgba::new(1.0, 1.0, 1.0, 0.75),
            show_axes: true,
        },
    ));
    for &(px, pz, wx, hy, dz, _, color) in &pillars {
        world.spawn((
            PresetTransient,
            CalibrationMarker {
                min: Vec3::new(px as f32, (fy + 1) as f32, pz as f32),
                max: Vec3::new(
                    (px + wx) as f32,
                    (fy + 1 + hy) as f32,
                    (pz + dz) as f32,
                ),
                color,
                show_axes: false,
            },
        ));
    }
}

// ---------------------------------------------------------------------------
// Preset 7 — Dynamic Voxel Entities Showcase (Task 2.7b.4)
// ---------------------------------------------------------------------------

/// Static SVO floor with a metallic reflective strip + shared-asset
/// [`VoxelVolumeInstance`] crates at varied rotations/scales + a 2-part
/// `BlueprintSocket`-attached turret rig.
pub fn paint_dynamic_entities(world: &mut World) {
    use editor_tools::PresetTransient;
    use voxel_svo::{
        AssetBlueprint,
        BlueprintSocket,
        VoxelVolumeAsset,
        VoxelVolumeInstance,
    };

    let cx = SCENE_X as i32;
    let cz = SCENE_Z as i32;
    let fy = SVO_GROUND_Y as i32;

    let tile_a = VoxelMaterial::new(92, 98, 108, 22);
    let tile_b = VoxelMaterial::new(112, 118, 128, 22);
    let mirror = VoxelMaterial::new_metallic(215, 225, 238, 2, true);
    let border = VoxelMaterial::new(190, 145, 60, 14);

    {
        let mut vw = world.resource_mut::<VoxelWorld>();
        for x in (cx - 28)..=(cx + 28) {
            for z in (cz - 28)..=(cz + 28) {
                let is_mirror = (z - (cz - 6)).abs() <= 4 && (x - cx).abs() <= 16;
                let mat = if (x - cx).abs() == 28 || (z - cz).abs() == 28 {
                    border
                } else if is_mirror {
                    mirror
                } else if ((x + z) & 2) == 0 {
                    tile_a
                } else {
                    tile_b
                };
                vw.set_voxel(IVec3::new(x, fy, z), mat);
                vw.set_voxel(IVec3::new(x, fy - 1, z), tile_a);
            }
        }
    }

    // Build shared 4×4×4 crate VoxelVolumeAsset (reused by 3 instances -> 1 GPU slab).
    let crate_asset = {
        let mut w = VoxelWorld::new(3);
        let wood = VoxelMaterial::new(178, 122, 68, 20);
        let band = VoxelMaterial::new_metallic(90, 96, 106, 8, true);
        for x in 0..4 {
            for y in 0..4 {
                for z in 0..4 {
                    let edge = x == 0 || x == 3 || y == 0 || y == 3 || z == 0 || z == 3;
                    let corner = (x == 0 || x == 3) && (z == 0 || z == 3);
                    if edge {
                        w.set_voxel(
                            IVec3::new(x, y, z),
                            if corner { band } else { wood },
                        );
                    }
                }
            }
        }
        let bp = AssetBlueprint::from_world_region(
            &w,
            IVec3::ZERO,
            IVec3::splat(3),
            "showcase_crate",
            "Showcase Crate",
            vec!["prop".into()],
            vec![BlueprintSocket {
                name: "top_mount".into(),
                kind: "mount".into(),
                local_pos: [2.0, 4.0, 2.0],
                local_forward: [0.0, 0.0, 1.0],
            }],
        )
        .expect("crate blueprint");
        VoxelVolumeAsset::from_blueprint(&bp)
    };

    // Build 2-part turret rig (base with top socket + barrel child).
    let turret_base_asset = {
        let mut w = VoxelWorld::new(3);
        let hull = VoxelMaterial::new(72, 118, 152, 14);
        let trim = VoxelMaterial::new_metallic(205, 170, 75, 6, true);
        for x in 0..5 {
            for y in 0..3 {
                for z in 0..5 {
                    let mat = if y == 2 { trim } else { hull };
                    w.set_voxel(IVec3::new(x, y, z), mat);
                }
            }
        }
        let bp = AssetBlueprint::from_world_region(
            &w,
            IVec3::ZERO,
            IVec3::new(4, 2, 4),
            "turret_base",
            "Turret Base",
            vec!["rig".into()],
            vec![BlueprintSocket {
                name: "barrel_joint".into(),
                kind: "joint".into(),
                local_pos: [2.5, 3.0, 2.5],
                local_forward: [0.0, 0.0, -1.0],
            }],
        )
        .expect("turret base");
        VoxelVolumeAsset::from_blueprint(&bp)
    };

    let turret_barrel_asset = {
        let mut w = VoxelWorld::new(3);
        let gun = VoxelMaterial::new_metallic(190, 72, 58, 6, true);
        for z in 0..5 {
            for x in 0..2 {
                for y in 0..2 {
                    w.set_voxel(IVec3::new(x, y, z), gun);
                }
            }
        }
        let bp = AssetBlueprint::from_world_region(
            &w,
            IVec3::ZERO,
            IVec3::new(1, 1, 4),
            "turret_barrel",
            "Turret Barrel",
            vec!["rig".into()],
            Vec::new(),
        )
        .expect("turret barrel");
        VoxelVolumeAsset::from_blueprint(&bp)
    };

    let (crate_handle, base_handle, barrel_handle) = {
        let mut assets = world.resource_mut::<Assets<VoxelVolumeAsset>>();
        (
            assets.add(crate_asset),
            assets.add(turret_base_asset),
            assets.add(turret_barrel_asset),
        )
    };

    let floor_top = (fy + 1) as f32;
    // 1. Standard 1.0x crate rotated 25 deg on reflective strip.
    world.spawn((
        PresetTransient,
        Name::new("Shared Crate A (1.0x)"),
        Transform::from_xyz(cx as f32 - 8.0, floor_top, cz as f32 - 6.0)
            .with_rotation(Quat::from_rotation_y(0.44)),
        VoxelVolumeInstance::new(crate_handle.clone()),
    ));
    // 2. Second shared crate rotated -35 deg with warm tint.
    let mut crate_b = VoxelVolumeInstance::new(crate_handle.clone());
    crate_b.tint = [1.0, 0.85, 0.72, 1.0];
    world.spawn((
        PresetTransient,
        Name::new("Shared Crate B (1.0x)"),
        Transform::from_xyz(cx as f32 - 1.0, floor_top, cz as f32 - 5.0)
            .with_rotation(Quat::from_rotation_y(-0.61)),
        crate_b,
    ));
    // 3. Sub-meter 0.35x tabletop crate sharing the same GPU slab!
    let mut mini_crate = VoxelVolumeInstance::new(crate_handle);
    mini_crate.voxel_scale = 0.35;
    mini_crate.tint = [0.75, 0.95, 1.0, 1.0];
    world.spawn((
        PresetTransient,
        Name::new("Mini Tabletop Crate (0.35x)"),
        Transform::from_xyz(cx as f32 + 4.5, floor_top, cz as f32 - 4.0)
            .with_rotation(Quat::from_rotation_y(0.78)),
        mini_crate,
    ));

    // 4. 2-part socket-attached turret rig (parent base + child barrel).
    let base_entity = world
        .spawn((
            PresetTransient,
            Name::new("Turret Base (Rig Root)"),
            Transform::from_xyz(cx as f32 + 10.0, floor_top, cz as f32 - 6.0)
                .with_rotation(Quat::from_rotation_y(0.35)),
            VoxelVolumeInstance::new(base_handle),
        ))
        .id();
    world.spawn((
        PresetTransient,
        Name::new("Turret Barrel (Socket Child)"),
        Transform::from_xyz(0.0, 3.0, 0.0),
        VoxelVolumeInstance::new(barrel_handle),
        ChildOf(base_entity),
    ));
}

// ---------------------------------------------------------------------------
// Preset 8 — LOD Showcase (High-Detail Multi-Level Assets & Distance Corridor)
// ---------------------------------------------------------------------------

/// Build a high-detail 24×48×24 (`max_depth = 6`) Gothic Watchtower blueprint
/// with stepped plinth, recessed arched windows, trim bands, crenellations,
/// and a metallic spire + golden lantern.
fn build_lod_watchtower_asset() -> voxel_svo::VoxelVolumeAsset {
    use voxel_svo::{
        AssetBlueprint,
        VoxelVolumeAsset,
    };

    let mut w = VoxelWorld::new(6);
    let stone_dark = VoxelMaterial::new(82, 86, 94, 26);
    let stone_mid = VoxelMaterial::new(124, 128, 136, 24);
    let stone_trim = VoxelMaterial::new(178, 172, 158, 20);
    let interior = VoxelMaterial::new(34, 36, 44, 28);
    let metal = VoxelMaterial::new_metallic(175, 190, 210, 6, true);
    let gold = VoxelMaterial::new_metallic(235, 190, 72, 5, true);

    // 1. Stepped plinth (y = 0..6)
    for y in 0..6 {
        let inset = y / 2;
        for x in inset..(24 - inset) {
            for z in inset..(24 - inset) {
                let shell = x == inset
                    || x == 23 - inset
                    || z == inset
                    || z == 23 - inset
                    || y == 0
                    || y == 5;
                if shell {
                    let mat = if y == 5 { stone_trim } else { stone_dark };
                    w.set_voxel(IVec3::new(x, y, z), mat);
                }
            }
        }
    }

    // 2. Main shaft (y = 6..32) with corner buttresses, trim bands & arched windows
    for y in 6..32 {
        let is_band = y == 6 || y == 15 || y == 24 || y == 31;
        for x in 4..20 {
            for z in 4..20 {
                let on_x = x == 4 || x == 19;
                let on_z = z == 4 || z == 19;
                if !on_x && !on_z {
                    // Inner dark core behind windows for high-contrast silhouette
                    if (x == 6 || x == 17 || z == 6 || z == 17) && y % 2 == 0 {
                        w.set_voxel(IVec3::new(x, y, z), interior);
                    }
                    continue;
                }
                let is_corner = (x <= 6 || x >= 17) && (z <= 6 || z >= 17);
                // Recessed arched windows on all 4 faces at two stories
                let local_h = (y - 8).rem_euclid(9);
                let u = if on_x { z } else { x };
                let in_window = y >= 8
                    && y <= 29
                    && local_h < 5
                    && ((u >= 9 && u <= 14)
                        && (local_h < 3 || (u >= 10 && u <= 13)));
                if in_window && !is_corner {
                    continue;
                }
                let mat = if is_band {
                    stone_trim
                } else if is_corner {
                    stone_dark
                } else if (x + y + z) % 3 == 0 {
                    stone_dark
                } else {
                    stone_mid
                };
                w.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }

    // 3. Overhanging battlement & crenellations (y = 32..37)
    for y in 32..37 {
        for x in 2..22 {
            for z in 2..22 {
                let rim = x <= 3 || x >= 20 || z <= 3 || z >= 20;
                if y == 32 {
                    w.set_voxel(IVec3::new(x, y, z), stone_trim);
                } else if rim {
                    let merlon = y < 35 || ((x + z) / 2) % 2 == 0;
                    if merlon {
                        let mat = if y == 36 { stone_trim } else { stone_mid };
                        w.set_voxel(IVec3::new(x, y, z), mat);
                    }
                }
            }
        }
    }

    // 4. Metallic spire + golden beacon lantern (y = 33..48)
    for y in 33..48 {
        let half = ((48 - y) / 3).max(0);
        for x in (11 - half)..=(12 + half) {
            for z in (11 - half)..=(12 + half) {
                let mat = if y >= 43 { gold } else { metal };
                w.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }

    let bp = AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(23, 47, 23),
        "lod_watchtower",
        "Gothic Watchtower",
        vec!["architecture".into(), "lod".into()],
        Vec::new(),
    )
    .expect("lod watchtower blueprint");
    VoxelVolumeAsset::from_blueprint(&bp)
}

/// Build a high-detail 24×24×24 (`max_depth = 5`) Heavy Mech Turret with
/// armor seams, radiator vent slats, glowing cyan sensor core, and dual ribbed barrels.
fn build_lod_mech_turret_asset() -> voxel_svo::VoxelVolumeAsset {
    use voxel_svo::{
        AssetBlueprint,
        VoxelVolumeAsset,
    };

    let mut w = VoxelWorld::new(5);
    let armor_blue = VoxelMaterial::new(58, 98, 138, 14);
    let armor_dark = VoxelMaterial::new(42, 48, 58, 18);
    let steel = VoxelMaterial::new_metallic(182, 192, 206, 6, true);
    let hazard = VoxelMaterial::new(228, 165, 38, 14);
    let core_cyan = VoxelMaterial::new(65, 225, 245, 6);

    // Base chassis (y = 0..6) with tread notches
    for y in 0..6 {
        for x in 2..22 {
            for z in 2..22 {
                let notch = y < 3 && (x < 5 || x > 18) && (z % 3 == 0);
                if notch {
                    continue;
                }
                let mat = if y == 5 && (x == 2 || x == 21 || z == 2 || z == 21) {
                    hazard
                } else if y < 3 && (x < 5 || x > 18) {
                    armor_dark
                } else {
                    armor_blue
                };
                w.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }

    // Turret torso (y = 6..18) with radiator vents on sides and sensor core in front
    for y in 6..18 {
        let inset = if y >= 15 { 5 } else { 4 };
        for x in inset..(24 - inset) {
            for z in inset..(24 - inset) {
                let on_side = x == inset || x == 23 - inset;
                let on_front = z == 23 - inset;
                // Side vent slats
                if on_side && y >= 8 && y <= 13 && y % 2 == 0 && z >= 8 && z <= 15 {
                    continue;
                }
                let mat = if on_front && y >= 10 && y <= 13 && x >= 10 && x <= 13 {
                    core_cyan
                } else if (x + y) % 5 == 0 {
                    steel
                } else if on_side && y >= 8 && y <= 13 {
                    armor_dark
                } else {
                    armor_blue
                };
                w.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }

    // Dual ribbed cannons extending along +Z (facing camera)
    for &bx in &[7_i32, 15_i32] {
        for z in 14..24 {
            let rib = z % 2 == 0;
            for dx in 0..2 {
                for dy in 0..2 {
                    let mat = if z == 23 {
                        hazard
                    } else if rib {
                        steel
                    } else {
                        armor_dark
                    };
                    w.set_voxel(IVec3::new(bx + dx, 11 + dy, z), mat);
                }
            }
        }
    }

    // Radar antenna mast on top (y = 18..24)
    for y in 18..24 {
        w.set_voxel(IVec3::new(11, y, 10), steel);
        if y == 22 || y == 23 {
            for x in 9..14 {
                w.set_voxel(IVec3::new(x, y, 10), hazard);
            }
        }
    }

    let bp = AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(23, 23, 23),
        "lod_mech_turret",
        "Heavy Mech Turret",
        vec!["mech".into(), "lod".into()],
        Vec::new(),
    )
    .expect("lod mech turret blueprint");
    VoxelVolumeAsset::from_blueprint(&bp)
}

/// Build a high-detail 24×36×24 (`max_depth = 6`) Layered Pine Tree with root
/// flare, gnarled trunk, and 5 tiered conical foliage whorls with fine needle gaps.
fn build_lod_pine_tree_asset() -> voxel_svo::VoxelVolumeAsset {
    use voxel_svo::{
        AssetBlueprint,
        VoxelVolumeAsset,
    };

    let mut w = VoxelWorld::new(6);
    let bark_dark = VoxelMaterial::new(78, 52, 34, 28);
    let bark_mid = VoxelMaterial::new(104, 72, 46, 26);
    let leaf_deep = VoxelMaterial::new(34, 96, 44, 24);
    let leaf_mid = VoxelMaterial::new(52, 128, 56, 22);
    let leaf_tip = VoxelMaterial::new(84, 158, 72, 20);

    // Trunk & root flare (y = 0..16)
    for y in 0..16_i32 {
        let r: i32 = if y < 3 { 3 - y } else { 1 };
        for x in (11 - r)..=(12 + r) {
            for z in (11 - r)..=(12 + r) {
                let d2 = (x - 11).pow(2) + (z - 11).pow(2);
                if d2 <= r * r + 1 {
                    let mat = if (x + y + z) % 2 == 0 {
                        bark_dark
                    } else {
                        bark_mid
                    };
                    w.set_voxel(IVec3::new(x, y, z), mat);
                }
            }
        }
    }

    // 5 tiered foliage whorls (y = 10..36) with fine needle gaps
    let tiers: [(i32, i32, i32); 5] = [
        (10, 17, 11),
        (15, 22, 9),
        (20, 27, 7),
        (25, 32, 5),
        (30, 36, 3),
    ];
    for &(y0, y1, max_r) in &tiers {
        let span = (y1 - y0).max(1);
        for y in y0..y1 {
            let frac = (y - y0) as f32 / span as f32;
            let radius = ((max_r as f32) * (1.0 - frac * 0.72)).max(1.0);
            let ri = radius.ceil() as i32;
            for x in (12 - ri)..=(12 + ri) {
                for z in (12 - ri)..=(12 + ri) {
                    if x < 0 || x >= 24 || z < 0 || z >= 24 {
                        continue;
                    }
                    let dx = (x - 12) as f32;
                    let dz = (z - 12) as f32;
                    let dist = (dx * dx + dz * dz).sqrt();
                    if dist > radius {
                        continue;
                    }
                    // Create 1-voxel needle gaps near outer fringe for high-frequency detail
                    let hash = ((x * 73 + y * 31 + z * 19) & 7) as i32;
                    if dist > radius - 1.5 && hash < 2 {
                        continue;
                    }
                    let mat = if dist > radius - 1.2 {
                        leaf_tip
                    } else if hash % 2 == 0 {
                        leaf_deep
                    } else {
                        leaf_mid
                    };
                    w.set_voxel(IVec3::new(x, y, z), mat);
                }
            }
        }
    }

    let bp = AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(23, 35, 23),
        "lod_pine_tree",
        "Layered Pine Tree",
        vec!["foliage".into(), "lod".into()],
        Vec::new(),
    )
    .expect("lod pine tree blueprint");
    VoxelVolumeAsset::from_blueprint(&bp)
}

/// Long 300-voxel depth corridor with a central metallic mirror lane and rows
/// of high-detail multi-level `VoxelVolumeInstance` assets (`max_depth = 5..6`)
/// at near, mid, and far distances to inspect primary LOD and secondary
/// reflection/shadow LOD bias in real time.
pub fn paint_lod_showcase(world: &mut World) {
    use editor_tools::PresetTransient;
    use voxel_svo::{
        VoxelVolumeAsset,
        VoxelVolumeInstance,
    };

    let cx = SCENE_X as i32;
    let cz = SCENE_Z as i32;
    let fy = SVO_GROUND_Y as i32;

    let tile_a = VoxelMaterial::new(88, 94, 104, 24);
    let tile_b = VoxelMaterial::new(118, 124, 134, 24);
    let marker = VoxelMaterial::new(225, 170, 52, 16);
    let mirror = VoxelMaterial::new_metallic(215, 226, 240, 2, true);

    {
        let mut vw = world.resource_mut::<VoxelWorld>();
        // 48-wide × 320-deep avenue extending along -Z with distance markers every 32 voxels
        for z in (cz - 308)..=(cz + 12) {
            let dist = cz - z;
            let is_dist_line = dist >= 0 && dist % 32 == 0;
            for x in (cx - 24)..=(cx + 24) {
                let dx = (x - cx).abs();
                let mat = if dx == 24 {
                    marker
                } else if dx <= 4 && dist >= 4 {
                    mirror
                } else if is_dist_line {
                    marker
                } else if (((x - cx).div_euclid(2) + (z - cz).div_euclid(2)) & 1) == 0 {
                    tile_a
                } else {
                    tile_b
                };
                vw.set_voxel(IVec3::new(x, fy, z), mat);
                vw.set_voxel(IVec3::new(x, fy - 1, z), tile_a);
            }
        }
    }

    let (tower_h, mech_h, tree_h) = {
        let tower = build_lod_watchtower_asset();
        let mech = build_lod_mech_turret_asset();
        let tree = build_lod_pine_tree_asset();
        let mut assets = world.resource_mut::<Assets<VoxelVolumeAsset>>();
        (assets.add(tower), assets.add(mech), assets.add(tree))
    };

    let floor_top = (fy + 1) as f32;

    // Close-range 0.25x sub-meter tabletop miniatures for near-field LOD inspection
    let mut mini_tower = VoxelVolumeInstance::new(tower_h.clone());
    mini_tower.voxel_scale = 0.25;
    world.spawn((
        PresetTransient,
        Name::new("Mini Watchtower (0.25x)"),
        Transform::from_xyz(cx as f32 - 7.5, floor_top, cz as f32 - 8.0)
            .with_rotation(Quat::from_rotation_y(0.35)),
        mini_tower,
    ));
    let mut mini_mech = VoxelVolumeInstance::new(mech_h.clone());
    mini_mech.voxel_scale = 0.25;
    world.spawn((
        PresetTransient,
        Name::new("Mini Mech Turret (0.25x)"),
        Transform::from_xyz(cx as f32 + 5.5, floor_top, cz as f32 - 8.0)
            .with_rotation(Quat::from_rotation_y(-0.30)),
        mini_mech,
    ));

    // Logarithmically spaced distance bands along -Z (all sharing just 3 GPU slabs)
    let bands: [f32; 7] = [20.0, 44.0, 76.0, 118.0, 168.0, 226.0, 286.0];
    for (idx, &dz) in bands.iter().enumerate() {
        let z = cz as f32 - dz;

        // Left lane: Gothic Watchtower (0.5x -> 12×24×12m high-detail stone tower)
        let mut tower_inst = VoxelVolumeInstance::new(tower_h.clone());
        tower_inst.voxel_scale = 0.5;
        world.spawn((
            PresetTransient,
            Name::new(format!("Watchtower @{dz:.0}m")),
            Transform::from_xyz(cx as f32 - 19.0, floor_top, z)
                .with_rotation(Quat::from_rotation_y((idx as f32) * 0.25)),
            tower_inst,
        ));

        // Right lane: alternating Heavy Mech Turret & Layered Pine Tree
        if idx % 2 == 0 {
            let mut mech_inst = VoxelVolumeInstance::new(mech_h.clone());
            mech_inst.voxel_scale = 0.5;
            world.spawn((
                PresetTransient,
                Name::new(format!("Mech Turret @{dz:.0}m")),
                Transform::from_xyz(cx as f32 + 8.0, floor_top, z)
                    .with_rotation(Quat::from_rotation_y(-0.22)),
                mech_inst,
            ));
        } else {
            let mut tree_inst = VoxelVolumeInstance::new(tree_h.clone());
            tree_inst.voxel_scale = 0.55;
            world.spawn((
                PresetTransient,
                Name::new(format!("Pine Tree @{dz:.0}m")),
                Transform::from_xyz(cx as f32 + 7.5, floor_top, z)
                    .with_rotation(Quat::from_rotation_y((idx as f32) * 0.7)),
                tree_inst,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_svo::{
        VoxelVolumeAsset,
        VoxelVolumeInstance,
    };

    #[test]
    fn socket_child_inherits_parent_world_transform() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::transform::TransformPlugin));
        app.init_resource::<Assets<VoxelVolumeAsset>>();

        let mut vw = VoxelWorld::new(3);
        vw.set_voxel(IVec3::ZERO, VoxelMaterial::new(200, 80, 80, 16));
        let asset =
            VoxelVolumeAsset::from_world_region(&vw, IVec3::ZERO, IVec3::ZERO)
                .unwrap();
        let handle = app
            .world_mut()
            .resource_mut::<Assets<VoxelVolumeAsset>>()
            .add(asset);

        let parent = app
            .world_mut()
            .spawn((
                Transform::from_xyz(10.0, 0.0, 0.0)
                    .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
                VoxelVolumeInstance::new(handle.clone()),
            ))
            .id();
        let child = app
            .world_mut()
            .spawn((
                Transform::from_xyz(0.0, 2.0, 4.0),
                VoxelVolumeInstance::new(handle.clone()),
                ChildOf(parent),
            ))
            .id();

        app.update();

        let child_gtf = *app.world().get::<GlobalTransform>(child).unwrap();
        // Rotating (0, 2, 4) by +90 deg around Y maps +Z -> +X => (14, 2, 0).
        let pos = child_gtf.translation();
        assert!((pos - Vec3::new(14.0, 2.0, 0.0)).length() < 1e-3, "got {pos:?}");

        let assets = app.world().resource::<Assets<VoxelVolumeAsset>>();
        let (wmin, wmax) = assets.get(&handle).unwrap().world_aabb(&child_gtf, 1.0);
        assert!(wmin.x > 13.0 && wmax.x < 15.0);
    }

    #[test]
    fn lod_showcase_preset_spawns_high_detail_shared_assets_with_lod_colors() {
        let mut world = World::new();
        world.insert_resource(VoxelWorld::new(12));
        world.init_resource::<Assets<VoxelVolumeAsset>>();

        paint_lod_showcase(&mut world);

        let assets = world.resource::<Assets<VoxelVolumeAsset>>();
        assert_eq!(assets.len(), 3, "expected 3 shared high-detail assets");
        for (_, asset) in assets.iter() {
            assert!(
                asset.svo.max_depth >= 5,
                "expected high-detail max_depth >= 5, got {}",
                asset.svo.max_depth
            );
            assert_ne!(
                asset.svo.nodes[0].child_mask(),
                0,
                "asset root must not be a leaf"
            );
            assert_ne!(
                asset.svo.nodes[0].color_data, 0,
                "asset root must have propagated LOD color"
            );
        }

        let mut q = world.query::<&VoxelVolumeInstance>();
        let instance_count = q.iter(&world).count();
        assert_eq!(instance_count, 16, "expected 2 miniatures + 14 corridor instances");
    }
}
