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
