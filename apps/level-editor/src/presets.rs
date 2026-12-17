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

    // Load persistent .svob assets from AssetStore (reused across instances -> 1 GPU slab each).
    let (crate_asset, turret_base_asset, turret_barrel_asset) = {
        let store = world.resource::<ui_shell::AssetStore>();
        (
            crate::world::scene_io::load_volume_asset_from_store(
                store,
                "blueprints/showcase_crate.svob",
            )
            .expect("load blueprints/showcase_crate.svob"),
            crate::world::scene_io::load_volume_asset_from_store(
                store,
                "blueprints/turret_base.svob",
            )
            .expect("load blueprints/turret_base.svob"),
            crate::world::scene_io::load_volume_asset_from_store(
                store,
                "blueprints/turret_barrel.svob",
            )
            .expect("load blueprints/turret_barrel.svob"),
        )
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
        let (tower, mech, tree) = {
            let store = world.resource::<ui_shell::AssetStore>();
            (
                crate::world::scene_io::load_volume_asset_from_store(
                    store,
                    "blueprints/gothic_watchtower.svob",
                )
                .expect("load blueprints/gothic_watchtower.svob"),
                crate::world::scene_io::load_volume_asset_from_store(
                    store,
                    "blueprints/heavy_mech_turret.svob",
                )
                .expect("load blueprints/heavy_mech_turret.svob"),
                crate::world::scene_io::load_volume_asset_from_store(
                    store,
                    "blueprints/layered_pine_tree.svob",
                )
                .expect("load blueprints/layered_pine_tree.svob"),
            )
        };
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

// ---------------------------------------------------------------------------
// Preset 9 — P0 Upland River Valley Sandbox
// ---------------------------------------------------------------------------

fn find_walkable_spawn(
    terrain: &dyn sim_core::TerrainQuery,
    start_x_m: i64,
    start_z_m: i64,
) -> sim_core::WorldPos {
    let radius = (sim_core::fixed_math::FIXED_SCALE as i32) / 2;
    for ring in 0..=24i64 {
        for dz in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dz.abs() != ring {
                    continue;
                }
                let candidate = sim_core::WorldPos::from_whole_meters(
                    start_x_m + dx * 2,
                    0,
                    start_z_m + dz * 2,
                );
                if let Some(sample) = terrain.sample_surface(candidate) {
                    if sample.water_depth() == 0
                        && terrain.is_walkable(candidate, radius)
                    {
                        return sim_core::WorldPos::new(
                            candidate.x,
                            sample.ground_y,
                            candidate.z,
                        );
                    }
                }
            }
        }
    }
    sim_core::WorldPos::from_whole_meters(start_x_m, 0, start_z_m)
}

fn find_placeable_footprint(
    terrain: &dyn sim_core::TerrainQuery,
    start_x_m: i64,
    start_z_m: i64,
    half_extents: sim_core::WorldPos,
) -> sim_core::WorldPos {
    for ring in 0..=24i64 {
        for dz in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dz.abs() != ring {
                    continue;
                }
                let candidate = sim_core::WorldPos::from_whole_meters(
                    start_x_m + dx * 2,
                    0,
                    start_z_m + dz * 2,
                );
                if let Some(sample) = terrain.sample_surface(candidate) {
                    let grounded = sim_core::WorldPos::new(
                        candidate.x,
                        sample.ground_y,
                        candidate.z,
                    );
                    if sample.water_depth() == 0
                        && terrain.can_place_footprint(grounded, half_extents)
                    {
                        return grounded;
                    }
                }
            }
        }
    }
    find_walkable_spawn(terrain, start_x_m, start_z_m)
}

/// Procedural upland-to-valley river watershed driven by `ProceduralGeology`,
/// `RegionPager::stream_around_focus_with_edits`, and `sim-core` deterministic
/// riverbank units, sample structures, and Day/Night + Year clock.
pub fn paint_r0_rts_sandbox(world: &mut World) {
    let cfg = voxel_svo::WorldGenConfig {
        seed: voxel_svo::world_gen::DEFAULT_SEED,
        mode: voxel_svo::WorldMapMode::OpenWorld {
            region_size: 32,
            active_radius_regions: 3,
        },
        voxel_scale: sim_core::DEFAULT_SURFACE_VOXEL_SCALE_M,
        svo_origin: IVec3::new(SCENE_X as i32, SVO_GROUND_Y as i32, SCENE_Z as i32),
        world_origin: sim_core::WorldPos::ZERO,
        ..Default::default()
    };

    world.insert_resource(cfg);
    world.insert_resource(sim_core::FloatingOrigin {
        world_origin: cfg.world_origin,
    });

    let mut sim =
        sim_core::SimWorld::new(cfg.seed, sim_core::SimConfig::default());
    let scale = sim_core::fixed_math::FIXED_SCALE;
    let geology = cfg.geology();
    let river_x_m = geology.river_center_x_fp(0) / scale;
    let edits_snapshot = sim.terrain_edits.clone();
    let terrain = sim_core::GeologyTerrainQuery::new(&geology, &edits_snapshot);

    // Populate valley with P1 flora, mineral outcrops, and scatter nodes.
    sim.populate_valley_ecology(&terrain, 40);

    let prot_pos = find_walkable_spawn(&terrain, river_x_m - 8, 0);
    let w1_pos = find_walkable_spawn(&terrain, river_x_m + 8, 2);
    let w2_pos = find_walkable_spawn(&terrain, river_x_m + 6, -2);
    let w3_pos = find_walkable_spawn(&terrain, river_x_m - 6, 4);
    let stockpile_pos = find_placeable_footprint(
        &terrain,
        river_x_m - 10,
        -6,
        sim_core::WorldPos::from_whole_meters(2, 2, 2),
    );
    let workbench_pos = find_placeable_footprint(
        &terrain,
        river_x_m + 10,
        -6,
        sim_core::WorldPos::from_whole_meters(2, 2, 2),
    );

    // 1 Protagonist + 3 Pioneers
    sim.enqueue_command(
        0,
        sim_core::FactionId(1),
        sim_core::SimCommand::SpawnEntity {
            archetype_id: sim_core::ArchetypeId::PROTAGONIST,
            pos: prot_pos,
            yaw: sim_core::Bam16::ZERO,
            flags: sim_core::EntityFlags::MOBILE,
            max_speed_units_s: 6 * scale as i32,
            radius_units: scale as i32 / 2,
        },
    );
    for wpos in [w1_pos, w2_pos, w3_pos] {
        sim.enqueue_command(
            0,
            sim_core::FactionId(1),
            sim_core::SimCommand::SpawnEntity {
                archetype_id: sim_core::ArchetypeId::PIONEER,
                pos: wpos,
                yaw: sim_core::Bam16::ZERO,
                flags: sim_core::EntityFlags::MOBILE,
                max_speed_units_s: (9 * scale as i32) / 2,
                radius_units: (45 * scale as i32) / 100,
            },
        );
    }

    // Stockpile & Workbench blueprints/sites so autonomous pioneers immediately
    // harvest valley ecology and haul materials.
    sim.enqueue_command(
        0,
        sim_core::FactionId(1),
        sim_core::SimCommand::PlaceBlueprint {
            archetype_id: sim_core::ArchetypeId::STOCKPILE,
            pos: stockpile_pos,
            yaw: sim_core::Bam16::ZERO,
            snap_grid_fp: Some(scale),
        },
    );
    sim.enqueue_command(
        0,
        sim_core::FactionId(1),
        sim_core::SimCommand::PlaceBlueprint {
            archetype_id: sim_core::ArchetypeId::WORKBENCH,
            pos: workbench_pos,
            yaw: sim_core::Bam16::from_radians_f32(0.4),
            snap_grid_fp: Some(scale),
        },
    );

    // Step 1 initial tick so entities, ecology, and blueprints are present immediately.
    sim.step(&terrain);

    {
        let mut pager = world
            .remove_resource::<voxel_svo::RegionPager>()
            .unwrap_or_default();
        let mut vw = world.resource_mut::<VoxelWorld>();
        pager.reset(&mut vw);
        pager.stream_around_focus_with_edits(
            &mut vw,
            &cfg,
            Vec2::new(river_x_m as f32, 0.0),
            64,
            &sim.terrain_edits,
        );
        pager.sync_terrain_edits(&mut vw, &cfg, &sim.terrain_edits);
        world.insert_resource(pager);
    }

    // Position the editor CameraRigSettings + CameraPose above the river bend
    // overlooking the blue water channel, starter units, structures, and crater.
    let origin = sim_core::FloatingOrigin {
        world_origin: cfg.world_origin,
    };
    let river_sample = sim_core::TerrainQuery::sample_surface(
        &terrain,
        sim_core::WorldPos::from_whole_meters(river_x_m, 0, 0),
    )
    .unwrap_or_default();
    let focus_world = sim_core::WorldPos::new(
        river_x_m * scale,
        river_sample.water_surface_y.max(river_sample.ground_y),
        0,
    );
    let focus_render = sim_core::world_pos_to_render_vec3(focus_world, &origin, &cfg);
    let yaw = 0.55_f32;
    let pitch = -0.68_f32;
    let orbit_distance = 56.0_f32;
    let max_orbit_distance = if let Some(mut rig) =
        world.get_resource_mut::<editor_tools::camera_rig::CameraRigSettings>()
    {
        rig.mode = editor_tools::camera_rig::CameraModeKind::OrbitFocus;
        rig.orbit_target = focus_render;
        rig.orbit_distance = orbit_distance;
        rig.max_orbit_distance
    } else {
        512.0
    };
    let (cam_pos, cam_rot) = editor_tools::camera_rig::orbit_pose_clamped(
        focus_render,
        orbit_distance,
        max_orbit_distance,
        yaw,
        pitch,
    );
    let mut cam_q = world.query_filtered::<(
        &mut Transform,
        Option<&mut editor_tools::CameraPose>,
    ), With<Camera3d>>();
    for (mut tf, pose) in cam_q.iter_mut(world) {
        *tf = Transform::from_translation(cam_pos).with_rotation(cam_rot);
        if let Some(mut p) = pose {
            p.yaw = yaw;
            p.pitch = pitch;
        }
    }

    let telemetry = sim_core::SimTelemetry {
        tick: sim.clock.tick,
        time_of_day: sim.clock.time_of_day(),
        day_of_year: sim.clock.day_of_year(),
        year: sim.clock.year(),
        season: Some(sim.clock.season()),
        multipliers: sim.multipliers,
        entity_count: sim.entities.active_count(),
        state_hash: sim.state_hash(),
    };
    world.insert_resource(sim_core::SimWorldRes(sim));
    world.insert_resource(telemetry);
    world.insert_resource(sim_core::SimControl {
        active: true,
        paused: true,
        speed_multiplier: 1.0,
        step_once_requested: false,
        pause_at_tick: None,
        accumulator_secs: 0.0,
    });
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
        world.insert_resource(
            crate::world::scene_io::build_level_editor_asset_store(),
        );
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

    #[test]
    fn preset_9_upland_river_valley_configures_geology_and_sim_world() {
        let mut world = World::new();
        world.insert_resource(VoxelWorld::new(12));
        world.insert_resource(voxel_svo::RegionPager::default());

        paint_r0_rts_sandbox(&mut world);

        let cfg = world.resource::<voxel_svo::WorldGenConfig>();
        assert_eq!(cfg.voxel_scale, sim_core::DEFAULT_SURFACE_VOXEL_SCALE_M);
        assert_eq!(cfg.world_origin, sim_core::WorldPos::ZERO);

        let origin = world.resource::<sim_core::FloatingOrigin>();
        assert_eq!(origin.world_origin, cfg.world_origin);

        let sim = world.resource::<sim_core::SimWorldRes>();
        assert_eq!(sim.0.clock.tick, 1);
        assert!(sim.0.entities.active_count() >= 100);

        let geology = cfg.geology();
        for pos in &sim.0.entities.positions {
            let sample = geology.sample_surface(*pos, &sim.0.terrain_edits);
            assert!(sample.is_some(), "entity pos {pos:?} must sample surface");
            assert_eq!(
                sample.unwrap().water_depth(),
                0,
                "starter unit/structure at {pos:?} should spawn on dry riverbank"
            );
        }

        let telemetry = world.resource::<sim_core::SimTelemetry>();
        assert_eq!(telemetry.tick, 1);
        assert_eq!(telemetry.entity_count, sim.0.entities.active_count());
        assert_ne!(telemetry.state_hash, 0);

        let vw = world.resource::<VoxelWorld>();
        assert!(vw.nodes.len() > 1, "RegionPager should populate SVO nodes");
    }
}
