//! Deduplicated procedural voxel silhouettes for `sim-core` archetypes and
//! lifecycle/fill stages (`P1.3`).
//!
//! Every [`VoxelVolumeAsset`] is built **once** at startup with tight local
//! bounds (`max_depth <= 4`) and `origin_anchor` at ground-center
//! `[dim_x * 0.5, 0.0, dim_z * 0.5]`, then shared across all instances via
//! `Handle<VoxelVolumeAsset>`.

use std::collections::HashMap;

use bevy::prelude::*;
use voxel_svo::{
    VoxelMaterial,
    VoxelVolumeAsset,
    VoxelWorld,
};

use crate::command::ArchetypeId;

/// Helper to finalize a `VoxelWorld` into a tightly-bounded [`VoxelVolumeAsset`]
/// with `origin_anchor` at ground-center `[dim_x * 0.5, 0.0, dim_z * 0.5]`.
fn finalize_volume(svo: &VoxelWorld, max_coord: IVec3) -> Option<VoxelVolumeAsset> {
    let mut vol = VoxelVolumeAsset::from_world_region(svo, IVec3::ZERO, max_coord)?;
    vol.origin_anchor = Vec3::new(
        vol.dimensions.x as f32 * 0.5,
        0.0,
        vol.dimensions.z as f32 * 0.5,
    );
    vol.recompute_local_aabb();
    Some(vol)
}

#[inline]
fn fill_box(svo: &mut VoxelWorld, min: IVec3, max: IVec3, mat: VoxelMaterial) {
    for z in min.z..=max.z {
        for y in min.y..=max.y {
            for x in min.x..=max.x {
                svo.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }
}

/// Real-world voxel size in meters (`0.15m–0.25m`) for each `(ArchetypeId, stage)`
/// so `VoxelVolumeInstance.voxel_scale = archetype_voxel_size_m(...) / world_cfg.voxel_scale`.
#[inline]
pub fn archetype_voxel_size_m(archetype: ArchetypeId, stage: u8) -> f32 {
    if stage >= 200 {
        return 0.25;
    }
    match archetype {
        ArchetypeId::PIONEER | ArchetypeId::PROTAGONIST => 0.15,
        ArchetypeId::TIMBER_TREE => 0.25,
        ArchetypeId::TREE_SAPLING
        | ArchetypeId::TREE_STUMP
        | ArchetypeId::BERRY_BUSH
        | ArchetypeId::REEDS
        | ArchetypeId::LOOSE_STONE
        | ArchetypeId::FALLEN_BRANCH
        | ArchetypeId::EXHAUSTED_VEIN => 0.15,
        ArchetypeId::STONE_OUTCROP
        | ArchetypeId::IRON_OUTCROP
        | ArchetypeId::GROUND_PILE
        | ArchetypeId::CAMPFIRE => 0.20,
        ArchetypeId::HANDCART => 0.18,
        ArchetypeId::STOCKPILE
        | ArchetypeId::FARM_PLOT
        | ArchetypeId::SHELTER
        | ArchetypeId::WELL
        | ArchetypeId::WORKBENCH => 0.25,
        _ => 0.25,
    }
}

/// Build all deduplicated `(ArchetypeId, stage)` procedural [`VoxelVolumeAsset`]s
/// and register them in `assets`.
pub fn build_all_stage_volumes(
    assets: &mut Assets<VoxelVolumeAsset>,
) -> HashMap<(ArchetypeId, u8), Handle<VoxelVolumeAsset>> {
    let mut map = HashMap::new();
    let mut insert = |arch: ArchetypeId, stage: u8, vol: Option<VoxelVolumeAsset>| {
        if let Some(v) = vol {
            map.insert((arch, stage), assets.add(v));
        }
    };

    // Units: PIONEER & PROTAGONIST (stages 0: idle, 1: carrying bundle, 2: holding tool)
    for stage in 0..=2u8 {
        insert(ArchetypeId::PIONEER, stage, build_unit(false, stage));
        insert(ArchetypeId::PROTAGONIST, stage, build_unit(true, stage));
    }

    // Flora & Geological Nodes
    insert(ArchetypeId::TIMBER_TREE, 0, build_timber_tree());
    insert(ArchetypeId::TREE_SAPLING, 0, build_tree_sapling());
    insert(ArchetypeId::TREE_STUMP, 0, build_tree_stump());
    insert(ArchetypeId::BERRY_BUSH, 0, build_berry_bush(false));
    insert(ArchetypeId::BERRY_BUSH, 1, build_berry_bush(true));
    insert(ArchetypeId::REEDS, 0, build_reeds());
    insert(ArchetypeId::LOOSE_STONE, 0, build_loose_stone());
    insert(ArchetypeId::FALLEN_BRANCH, 0, build_fallen_branch());
    insert(ArchetypeId::STONE_OUTCROP, 0, build_stone_outcrop());
    insert(ArchetypeId::IRON_OUTCROP, 0, build_iron_outcrop());
    insert(ArchetypeId::EXHAUSTED_VEIN, 0, build_exhausted_vein());

    // Ground Piles (stages 0: small, 1: medium, 2: full pallet)
    for stage in 0..=2u8 {
        insert(ArchetypeId::GROUND_PILE, stage, build_ground_pile(stage));
    }

    // Handcart (0: empty, 1: loaded)
    insert(ArchetypeId::HANDCART, 0, build_handcart(false));
    insert(ArchetypeId::HANDCART, 1, build_handcart(true));

    // Structures
    insert(ArchetypeId::WELL, 0, build_well());
    insert(ArchetypeId::CAMPFIRE, 0, build_campfire(false));
    insert(ArchetypeId::CAMPFIRE, 1, build_campfire(true));
    for stage in 0..=4u8 {
        insert(ArchetypeId::STOCKPILE, stage, build_stockpile(stage));
    }
    for stage in 0..=3u8 {
        insert(ArchetypeId::FARM_PLOT, stage, build_farm_plot(stage));
    }
    insert(ArchetypeId::SHELTER, 0, build_shelter());
    insert(ArchetypeId::WORKBENCH, 0, build_workbench());

    // Construction & Blueprint stages (shared across structures via STOCKPILE fallback)
    insert(ArchetypeId::STOCKPILE, 200, build_construction_stage(200));
    insert(ArchetypeId::STOCKPILE, 201, build_construction_stage(201));
    insert(ArchetypeId::STOCKPILE, 202, build_construction_stage(202));

    map
}

// ---------------------------------------------------------------------------
// Unit Builders (8×12×8, max_depth = 4, 0.15m/voxel)
// ---------------------------------------------------------------------------

fn build_unit(is_protagonist: bool, stage: u8) -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(4);
    let boots = VoxelMaterial::new(56, 48, 42, 22);
    let tunic = if is_protagonist {
        VoxelMaterial::new(36, 98, 214, 14) // Royal blue
    } else {
        VoxelMaterial::new(78, 148, 198, 16) // Pioneer slate-blue
    };
    let accent = if is_protagonist {
        VoxelMaterial::new(236, 178, 46, 10) // Amber cloak/belt
    } else {
        VoxelMaterial::new(146, 104, 64, 20) // Leather belt
    };
    let skin = VoxelMaterial::new(238, 204, 168, 14);
    let hair_or_crest = if is_protagonist {
        VoxelMaterial::new(236, 178, 46, 10)
    } else {
        VoxelMaterial::new(92, 62, 42, 22)
    };

    // Boots/legs (y = 0..=2)
    fill_box(&mut svo, IVec3::new(2, 0, 2), IVec3::new(3, 2, 4), boots);
    fill_box(&mut svo, IVec3::new(4, 0, 2), IVec3::new(5, 2, 4), boots);

    // Torso/tunic (y = 3..=7)
    fill_box(&mut svo, IVec3::new(2, 3, 2), IVec3::new(5, 7, 4), tunic);
    fill_box(&mut svo, IVec3::new(2, 3, 2), IVec3::new(5, 3, 4), accent);
    if is_protagonist {
        // Cloak back
        fill_box(&mut svo, IVec3::new(2, 2, 1), IVec3::new(5, 7, 1), accent);
    }

    // Arms
    fill_box(&mut svo, IVec3::new(1, 4, 2), IVec3::new(1, 7, 3), tunic);
    fill_box(&mut svo, IVec3::new(6, 4, 2), IVec3::new(6, 7, 3), tunic);

    // Head + hair/crest (y = 8..=11)
    fill_box(&mut svo, IVec3::new(2, 8, 2), IVec3::new(5, 10, 4), skin);
    fill_box(&mut svo, IVec3::new(2, 11, 2), IVec3::new(5, 11, 4), hair_or_crest);
    if is_protagonist {
        svo.set_voxel(IVec3::new(3, 11, 5), accent);
        svo.set_voxel(IVec3::new(4, 11, 5), accent);
    }

    match stage {
        1 => {
            // Carrying resource bundle on chest/front
            let crate_wood = VoxelMaterial::new(168, 122, 68, 22);
            let strap = VoxelMaterial::new(112, 78, 44, 24);
            fill_box(&mut svo, IVec3::new(2, 4, 5), IVec3::new(5, 6, 7), crate_wood);
            fill_box(&mut svo, IVec3::new(3, 5, 5), IVec3::new(4, 5, 7), strap);
        }
        2 => {
            // Holding tool in right hand
            let handle = VoxelMaterial::new(132, 92, 52, 24);
            let head_stone = VoxelMaterial::new_metallic(158, 164, 174, 14, true);
            fill_box(&mut svo, IVec3::new(6, 4, 4), IVec3::new(6, 8, 4), handle);
            fill_box(&mut svo, IVec3::new(5, 8, 4), IVec3::new(7, 9, 5), head_stone);
        }
        _ => {}
    }

    finalize_volume(&svo, IVec3::new(7, 11, 7))
}

// ---------------------------------------------------------------------------
// Flora & Geological Node Builders
// ---------------------------------------------------------------------------

fn build_timber_tree() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(4);
    let bark = VoxelMaterial::new(98, 66, 42, 26);
    let bark_dark = VoxelMaterial::new(76, 50, 32, 28);
    let leaf_base = VoxelMaterial::new(52, 134, 46, 20);
    let leaf_bright = VoxelMaterial::new(76, 164, 56, 18);
    let leaf_olive = VoxelMaterial::new(44, 108, 40, 22);

    // Tapered root flare + trunk (y = 0..=8)
    fill_box(&mut svo, IVec3::new(2, 0, 3), IVec3::new(5, 0, 4), bark_dark);
    fill_box(&mut svo, IVec3::new(3, 0, 2), IVec3::new(4, 0, 5), bark_dark);
    fill_box(&mut svo, IVec3::new(3, 1, 3), IVec3::new(4, 8, 4), bark);

    // Multi-lobe canopy (y = 7..=15)
    fill_box(&mut svo, IVec3::new(1, 7, 1), IVec3::new(6, 10, 6), leaf_olive);
    fill_box(&mut svo, IVec3::new(0, 8, 2), IVec3::new(7, 11, 5), leaf_base);
    fill_box(&mut svo, IVec3::new(2, 8, 0), IVec3::new(5, 11, 7), leaf_base);
    fill_box(&mut svo, IVec3::new(1, 11, 1), IVec3::new(6, 13, 6), leaf_bright);
    fill_box(&mut svo, IVec3::new(2, 14, 2), IVec3::new(5, 15, 5), leaf_bright);

    finalize_volume(&svo, IVec3::new(7, 15, 7))
}

fn build_tree_sapling() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let stem = VoxelMaterial::new(108, 78, 48, 24);
    let shoot = VoxelMaterial::new(74, 168, 58, 18);
    fill_box(&mut svo, IVec3::new(3, 0, 3), IVec3::new(4, 2, 4), stem);
    fill_box(&mut svo, IVec3::new(2, 3, 2), IVec3::new(5, 5, 5), shoot);
    fill_box(&mut svo, IVec3::new(3, 6, 3), IVec3::new(4, 7, 4), shoot);
    finalize_volume(&svo, IVec3::new(7, 7, 7))
}

fn build_tree_stump() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let bark = VoxelMaterial::new(92, 62, 38, 26);
    let heartwood = VoxelMaterial::new(196, 162, 114, 20);
    fill_box(&mut svo, IVec3::new(1, 0, 2), IVec3::new(6, 0, 5), bark);
    fill_box(&mut svo, IVec3::new(2, 0, 1), IVec3::new(5, 0, 6), bark);
    fill_box(&mut svo, IVec3::new(2, 1, 2), IVec3::new(5, 2, 5), bark);
    fill_box(&mut svo, IVec3::new(3, 2, 3), IVec3::new(4, 2, 4), heartwood);
    finalize_volume(&svo, IVec3::new(7, 3, 7))
}

fn build_berry_bush(has_berries: bool) -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let shrub_dark = VoxelMaterial::new(42, 108, 44, 22);
    let shrub_light = VoxelMaterial::new(64, 142, 54, 18);
    let berry = VoxelMaterial::new(218, 38, 52, 10);

    fill_box(&mut svo, IVec3::new(1, 0, 1), IVec3::new(6, 3, 6), shrub_dark);
    fill_box(&mut svo, IVec3::new(2, 2, 2), IVec3::new(5, 5, 5), shrub_light);
    if has_berries {
        for p in [
            IVec3::new(1, 2, 2),
            IVec3::new(6, 3, 4),
            IVec3::new(2, 4, 5),
            IVec3::new(5, 4, 2),
            IVec3::new(3, 5, 3),
            IVec3::new(4, 2, 6),
        ] {
            svo.set_voxel(p, berry);
        }
    }
    finalize_volume(&svo, IVec3::new(7, 5, 7))
}

fn build_reeds() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let stalk = VoxelMaterial::new(98, 146, 58, 18);
    let tip = VoxelMaterial::new(146, 104, 56, 22);
    for (x, z, h) in [(1, 2, 6), (3, 1, 7), (4, 4, 6), (6, 2, 5), (2, 5, 7)] {
        fill_box(&mut svo, IVec3::new(x, 0, z), IVec3::new(x, h - 1, z), stalk);
        svo.set_voxel(IVec3::new(x, h, z), tip);
    }
    finalize_volume(&svo, IVec3::new(7, 7, 7))
}

fn build_loose_stone() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let stone_a = VoxelMaterial::new(142, 144, 148, 26);
    let stone_b = VoxelMaterial::new(118, 120, 126, 28);
    fill_box(&mut svo, IVec3::new(1, 0, 2), IVec3::new(3, 1, 4), stone_a);
    fill_box(&mut svo, IVec3::new(4, 0, 1), IVec3::new(6, 1, 3), stone_b);
    fill_box(&mut svo, IVec3::new(3, 0, 5), IVec3::new(5, 1, 6), stone_a);
    finalize_volume(&svo, IVec3::new(7, 2, 7))
}

fn build_fallen_branch() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let wood = VoxelMaterial::new(118, 84, 52, 24);
    let twig = VoxelMaterial::new(96, 68, 42, 26);
    for i in 0..6 {
        svo.set_voxel(IVec3::new(1 + i, 0, 2 + (i / 2)), wood);
        if i < 4 {
            svo.set_voxel(IVec3::new(1 + i, 1, 2 + (i / 2)), twig);
        }
    }
    svo.set_voxel(IVec3::new(4, 1, 5), twig);
    svo.set_voxel(IVec3::new(5, 1, 6), twig);
    finalize_volume(&svo, IVec3::new(7, 2, 7))
}

fn build_stone_outcrop() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let grey = VoxelMaterial::new(136, 138, 142, 26);
    let dark = VoxelMaterial::new(104, 106, 112, 28);
    let light = VoxelMaterial::new(164, 166, 170, 24);
    fill_box(&mut svo, IVec3::new(0, 0, 1), IVec3::new(7, 2, 6), dark);
    fill_box(&mut svo, IVec3::new(1, 2, 1), IVec3::new(6, 4, 5), grey);
    fill_box(&mut svo, IVec3::new(2, 5, 2), IVec3::new(5, 6, 4), light);
    finalize_volume(&svo, IVec3::new(7, 6, 7))
}

fn build_iron_outcrop() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let rock = VoxelMaterial::new(74, 72, 78, 28);
    let ore = VoxelMaterial::new_metallic(178, 92, 48, 14, true);
    fill_box(&mut svo, IVec3::new(0, 0, 1), IVec3::new(7, 3, 6), rock);
    fill_box(&mut svo, IVec3::new(1, 3, 2), IVec3::new(6, 5, 5), rock);
    fill_box(&mut svo, IVec3::new(2, 5, 2), IVec3::new(4, 6, 4), rock);
    // Rust-orange ore streaks
    fill_box(&mut svo, IVec3::new(1, 2, 5), IVec3::new(3, 3, 6), ore);
    fill_box(&mut svo, IVec3::new(4, 3, 1), IVec3::new(6, 4, 2), ore);
    fill_box(&mut svo, IVec3::new(2, 5, 3), IVec3::new(3, 6, 4), ore);
    finalize_volume(&svo, IVec3::new(7, 6, 7))
}

fn build_exhausted_vein() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let rubble = VoxelMaterial::new(98, 96, 94, 28);
    for x in 1..=6 {
        svo.set_voxel(IVec3::new(x, 0, 1), rubble);
        svo.set_voxel(IVec3::new(x, 0, 6), rubble);
    }
    for z in 2..=5 {
        svo.set_voxel(IVec3::new(1, 0, z), rubble);
        svo.set_voxel(IVec3::new(6, 0, z), rubble);
    }
    svo.set_voxel(IVec3::new(2, 1, 1), rubble);
    svo.set_voxel(IVec3::new(5, 1, 6), rubble);
    finalize_volume(&svo, IVec3::new(7, 2, 7))
}

// ---------------------------------------------------------------------------
// Ground Piles & Handcart
// ---------------------------------------------------------------------------

fn build_ground_pile(stage: u8) -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let log_bark = VoxelMaterial::new(124, 86, 52, 24);
    let crate_wood = VoxelMaterial::new(178, 138, 86, 20);
    let stone = VoxelMaterial::new(138, 140, 146, 26);

    match stage {
        0 => {
            // Small bundle
            fill_box(&mut svo, IVec3::new(2, 0, 2), IVec3::new(5, 1, 4), log_bark);
        }
        1 => {
            // Medium stack
            fill_box(&mut svo, IVec3::new(1, 0, 1), IVec3::new(6, 1, 5), log_bark);
            fill_box(&mut svo, IVec3::new(2, 2, 2), IVec3::new(5, 3, 4), crate_wood);
        }
        _ => {
            // Full stacked pallet
            fill_box(&mut svo, IVec3::new(1, 0, 1), IVec3::new(6, 1, 6), log_bark);
            fill_box(&mut svo, IVec3::new(1, 2, 1), IVec3::new(3, 4, 5), crate_wood);
            fill_box(&mut svo, IVec3::new(4, 2, 2), IVec3::new(6, 3, 5), stone);
        }
    }
    finalize_volume(&svo, IVec3::new(7, 5, 7))
}

fn build_handcart(loaded: bool) -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(4);
    let wood = VoxelMaterial::new(136, 94, 54, 24);
    let wheel = VoxelMaterial::new(82, 56, 34, 26);
    let iron = VoxelMaterial::new_metallic(96, 100, 108, 16, true);

    // 2 wheels
    fill_box(&mut svo, IVec3::new(0, 0, 3), IVec3::new(0, 2, 5), wheel);
    fill_box(&mut svo, IVec3::new(7, 0, 3), IVec3::new(7, 2, 5), wheel);
    svo.set_voxel(IVec3::new(0, 1, 4), iron);
    svo.set_voxel(IVec3::new(7, 1, 4), iron);

    // Bed + side rails
    fill_box(&mut svo, IVec3::new(1, 1, 2), IVec3::new(6, 1, 6), wood);
    fill_box(&mut svo, IVec3::new(1, 2, 2), IVec3::new(1, 3, 6), wood);
    fill_box(&mut svo, IVec3::new(6, 2, 2), IVec3::new(6, 3, 6), wood);
    fill_box(&mut svo, IVec3::new(2, 2, 2), IVec3::new(5, 3, 2), wood);

    // Pull shafts extending forward (+z)
    fill_box(&mut svo, IVec3::new(2, 1, 7), IVec3::new(2, 1, 9), wood);
    fill_box(&mut svo, IVec3::new(5, 1, 7), IVec3::new(5, 1, 9), wood);

    if loaded {
        let cargo = VoxelMaterial::new(186, 146, 88, 20);
        fill_box(&mut svo, IVec3::new(2, 2, 3), IVec3::new(5, 4, 5), cargo);
    }

    finalize_volume(&svo, IVec3::new(7, 5, 9))
}

// ---------------------------------------------------------------------------
// Structures (12×10×12 or 16×10×16, max_depth = 4, 0.25m/voxel)
// ---------------------------------------------------------------------------

fn build_well() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(4);
    let stone = VoxelMaterial::new(146, 148, 152, 26);
    let wood = VoxelMaterial::new(112, 76, 44, 24);
    let roof = VoxelMaterial::new(168, 76, 52, 20);
    let water = VoxelMaterial::new(38, 138, 224, 4);

    // Stone curb (12x12 footprint)
    for z in 2..=9 {
        for x in 2..=9 {
            let border = x == 2 || x == 9 || z == 2 || z == 9;
            if border {
                fill_box(&mut svo, IVec3::new(x, 0, z), IVec3::new(x, 2, z), stone);
            } else {
                svo.set_voxel(IVec3::new(x, 1, z), water);
            }
        }
    }
    // Timber posts + crossbar + small roof
    fill_box(&mut svo, IVec3::new(2, 3, 5), IVec3::new(2, 7, 6), wood);
    fill_box(&mut svo, IVec3::new(9, 3, 5), IVec3::new(9, 7, 6), wood);
    fill_box(&mut svo, IVec3::new(2, 6, 5), IVec3::new(9, 6, 6), wood);
    fill_box(&mut svo, IVec3::new(1, 8, 4), IVec3::new(10, 8, 7), roof);
    fill_box(&mut svo, IVec3::new(2, 9, 5), IVec3::new(9, 9, 6), roof);

    finalize_volume(&svo, IVec3::new(11, 9, 11))
}

fn build_campfire(lit: bool) -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(3);
    let stone = VoxelMaterial::new(126, 128, 132, 26);
    let wood = VoxelMaterial::new(96, 64, 38, 24);
    for (x, z) in [
        (2, 1),
        (5, 1),
        (1, 2),
        (6, 2),
        (1, 5),
        (6, 5),
        (2, 6),
        (5, 6),
    ] {
        svo.set_voxel(IVec3::new(x, 0, z), stone);
    }
    fill_box(&mut svo, IVec3::new(2, 0, 3), IVec3::new(5, 0, 4), wood);
    fill_box(&mut svo, IVec3::new(3, 0, 2), IVec3::new(4, 0, 5), wood);

    if lit {
        let ember = VoxelMaterial::new(242, 114, 32, 4);
        let flame = VoxelMaterial::new(252, 204, 58, 2);
        fill_box(&mut svo, IVec3::new(3, 1, 3), IVec3::new(4, 2, 4), ember);
        fill_box(&mut svo, IVec3::new(3, 3, 3), IVec3::new(4, 4, 4), flame);
    }

    finalize_volume(&svo, IVec3::new(7, 5, 7))
}

fn build_stockpile(stage: u8) -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(4);
    let stake = VoxelMaterial::new(136, 94, 54, 24);
    let pad = VoxelMaterial::new(164, 146, 114, 26);
    let timber = VoxelMaterial::new(152, 108, 62, 22);
    let stone = VoxelMaterial::new(142, 144, 150, 26);
    let crate_m = VoxelMaterial::new(186, 148, 86, 20);

    // 16×16 (4×4m) flat pad + 4 corner stakes
    fill_box(&mut svo, IVec3::new(0, 0, 0), IVec3::new(15, 0, 15), pad);
    for (x, z) in [(0, 0), (15, 0), (0, 15), (15, 15)] {
        fill_box(&mut svo, IVec3::new(x, 1, z), IVec3::new(x, 3, z), stake);
    }

    if stage >= 1 {
        fill_box(&mut svo, IVec3::new(2, 1, 2), IVec3::new(6, 3, 6), timber);
    }
    if stage >= 2 {
        fill_box(&mut svo, IVec3::new(9, 1, 2), IVec3::new(13, 3, 6), stone);
    }
    if stage >= 3 {
        fill_box(&mut svo, IVec3::new(2, 1, 9), IVec3::new(6, 4, 13), crate_m);
    }
    if stage >= 4 {
        fill_box(&mut svo, IVec3::new(9, 1, 9), IVec3::new(13, 5, 13), timber);
        fill_box(&mut svo, IVec3::new(3, 4, 3), IVec3::new(5, 5, 5), crate_m);
    }

    finalize_volume(&svo, IVec3::new(15, 6, 15))
}

fn build_farm_plot(stage: u8) -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(4);
    let soil = VoxelMaterial::new(92, 66, 44, 26);
    let furrow = VoxelMaterial::new(72, 50, 34, 28);

    // Furrowed 16×16 soil bed
    for z in 0..16 {
        let mat = if z % 3 == 0 { furrow } else { soil };
        for x in 0..16 {
            svo.set_voxel(IVec3::new(x, 0, z), mat);
        }
    }

    match stage {
        1 => {
            let sprout = VoxelMaterial::new(86, 178, 62, 18);
            for z in (1..15).step_by(3) {
                for x in (1..15).step_by(2) {
                    svo.set_voxel(IVec3::new(x, 1, z), sprout);
                }
            }
        }
        2 => {
            let stalk = VoxelMaterial::new(64, 152, 52, 18);
            for z in (1..15).step_by(3) {
                for x in 1..15 {
                    fill_box(&mut svo, IVec3::new(x, 1, z), IVec3::new(x, 2, z), stalk);
                }
            }
        }
        3 => {
            let stalk = VoxelMaterial::new(168, 156, 58, 20);
            let grain = VoxelMaterial::new(228, 188, 56, 14);
            for z in (1..15).step_by(3) {
                for x in 1..15 {
                    fill_box(&mut svo, IVec3::new(x, 1, z), IVec3::new(x, 3, z), stalk);
                    svo.set_voxel(IVec3::new(x, 4, z), grain);
                }
            }
        }
        _ => {}
    }

    finalize_volume(&svo, IVec3::new(15, 5, 15))
}

fn build_shelter() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(4);
    let foundation = VoxelMaterial::new(136, 138, 142, 26);
    let timber = VoxelMaterial::new(108, 74, 44, 24);
    let wall = VoxelMaterial::new(196, 168, 122, 22);
    let thatch = VoxelMaterial::new(188, 154, 78, 20);

    // 12×12 footprint
    fill_box(&mut svo, IVec3::new(0, 0, 0), IVec3::new(11, 0, 11), foundation);
    for y in 1..=5 {
        for z in 1..=10 {
            for x in 1..=10 {
                let is_wall = x == 1 || x == 10 || z == 1 || z == 10;
                // Doorway on +z face
                let is_door = z == 10 && (5..=6).contains(&x) && y <= 3;
                if is_wall && !is_door {
                    let is_corner = (x == 1 || x == 10) && (z == 1 || z == 10);
                    let mat = if is_corner { timber } else { wall };
                    svo.set_voxel(IVec3::new(x, y, z), mat);
                }
            }
        }
    }
    // Pitched thatch roof
    for step in 0..4 {
        let y = 6 + step;
        fill_box(
            &mut svo,
            IVec3::new(step, y, 0),
            IVec3::new(11 - step, y, 11),
            thatch,
        );
    }

    finalize_volume(&svo, IVec3::new(11, 9, 11))
}

fn build_workbench() -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(4);
    let timber = VoxelMaterial::new(132, 92, 54, 24);
    let bench_top = VoxelMaterial::new(178, 136, 86, 20);
    let anvil = VoxelMaterial::new_metallic(86, 90, 98, 14, true);

    // Table legs & top
    for (x, z) in [(1, 2), (10, 2), (1, 7), (10, 7)] {
        fill_box(&mut svo, IVec3::new(x, 0, z), IVec3::new(x, 2, z), timber);
    }
    fill_box(&mut svo, IVec3::new(1, 3, 2), IVec3::new(10, 3, 7), bench_top);

    // Stone/iron anvil on right end
    fill_box(&mut svo, IVec3::new(8, 4, 3), IVec3::new(10, 5, 6), anvil);
    // Sawbench rack on left
    fill_box(&mut svo, IVec3::new(2, 4, 4), IVec3::new(4, 5, 5), timber);

    finalize_volume(&svo, IVec3::new(11, 6, 9))
}

fn build_construction_stage(stage: u8) -> Option<VoxelVolumeAsset> {
    let mut svo = VoxelWorld::new(4);
    let stake = VoxelMaterial::new(168, 128, 68, 22);
    let foundation = VoxelMaterial::new(132, 134, 138, 26);
    let scaffold = VoxelMaterial::new(146, 108, 62, 24);
    let wall = VoxelMaterial::new(192, 164, 120, 22);

    match stage {
        200 => {
            // Blueprint: 4 corner stakes
            for (x, z) in [(0, 0), (15, 0), (0, 15), (15, 15)] {
                fill_box(&mut svo, IVec3::new(x, 0, z), IVec3::new(x, 3, z), stake);
            }
        }
        201 => {
            // < 50% construction: foundation + corner scaffold poles
            fill_box(&mut svo, IVec3::new(1, 0, 1), IVec3::new(14, 0, 14), foundation);
            for (x, z) in [(0, 0), (15, 0), (0, 15), (15, 15)] {
                fill_box(&mut svo, IVec3::new(x, 0, z), IVec3::new(x, 5, z), scaffold);
            }
        }
        _ => {
            // >= 50% construction: foundation + half-height walls + scaffold
            fill_box(&mut svo, IVec3::new(1, 0, 1), IVec3::new(14, 0, 14), foundation);
            for y in 1..=3 {
                for x in 2..=13 {
                    svo.set_voxel(IVec3::new(x, y, 2), wall);
                    svo.set_voxel(IVec3::new(x, y, 13), wall);
                }
                for z in 2..=13 {
                    svo.set_voxel(IVec3::new(2, y, z), wall);
                    svo.set_voxel(IVec3::new(13, y, z), wall);
                }
            }
            for (x, z) in [(0, 0), (15, 0), (0, 15), (15, 15)] {
                fill_box(&mut svo, IVec3::new(x, 0, z), IVec3::new(x, 6, z), scaffold);
            }
        }
    }

    finalize_volume(&svo, IVec3::new(15, 7, 15))
}
