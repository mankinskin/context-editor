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
