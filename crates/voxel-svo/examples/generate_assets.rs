//! Deterministic generator for all shipped workspace `.svob` asset blueprints
//! in `<workspace>/assets/blueprints/*.svob` (Task 1B.8d).
//!
//! Run from the repository root:
//! ```bash
//! cargo run -p voxel-svo --example generate_assets
//! ```

use std::{
    fs,
    path::PathBuf,
};

use bevy::math::IVec3;
use voxel_svo::{
    AssetBlueprint,
    BlueprintSocket,
    VoxelMaterial,
    VoxelWorld,
};

fn write_svob(out_dir: &PathBuf, filename: &str, bp: &AssetBlueprint) {
    let bytes = bp.to_bytes();
    let path = out_dir.join(filename);
    fs::write(&path, &bytes).expect("write .svob");
    println!(
        "  wrote {} ({:.1} KB, {} DAG nodes, max_depth={})",
        path.display(),
        bytes.len() as f32 / 1024.0,
        bp.svo.nodes.len(),
        bp.svo.max_depth
    );
}

fn build_stone_pillar() -> AssetBlueprint {
    let mut w = VoxelWorld::new(4);
    let stone = VoxelMaterial::new(135, 138, 145, 24);
    let trim = VoxelMaterial::new(175, 165, 140, 20);
    for x in 0..3 {
        for z in 0..3 {
            w.set_voxel(IVec3::new(x, 0, z), trim);
            w.set_voxel(IVec3::new(x, 5, z), trim);
        }
    }
    for y in 1..5 {
        w.set_voxel(IVec3::new(1, y, 1), stone);
        w.set_voxel(IVec3::new(0, y, 1), stone);
        w.set_voxel(IVec3::new(2, y, 1), stone);
        w.set_voxel(IVec3::new(1, y, 0), stone);
        w.set_voxel(IVec3::new(1, y, 2), stone);
    }
    AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(2, 5, 2),
        "starter-stone-pillar",
        "Stone Pillar",
        vec!["structure".into(), "starter".into()],
        vec![BlueprintSocket {
            name: "top_mount".into(),
            kind: "turret".into(),
            local_pos: [1.5, 6.0, 1.5],
            local_forward: [0.0, 0.0, -1.0],
        }],
    )
    .expect("stone pillar")
}

fn build_wood_crate() -> AssetBlueprint {
    let mut w = VoxelWorld::new(3);
    let wood = VoxelMaterial::new(170, 125, 75, 20);
    let iron = VoxelMaterial::new_metallic(95, 100, 110, 10, true);
    for x in 0..3 {
        for y in 0..3 {
            for z in 0..3 {
                let edges = (x == 0 || x == 2) as u8
                    + (y == 0 || y == 2) as u8
                    + (z == 0 || z == 2) as u8;
                let mat = if edges >= 2 { iron } else { wood };
                w.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }
    AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(2, 2, 2),
        "starter-wood-crate",
        "Wood Crate",
        vec!["prop".into(), "starter".into()],
        Vec::new(),
    )
    .expect("wood crate")
}

fn build_showcase_crate() -> AssetBlueprint {
    let mut w = VoxelWorld::new(3);
    let wood = VoxelMaterial::new(178, 122, 68, 20);
    let band = VoxelMaterial::new_metallic(90, 96, 106, 8, true);
    for x in 0..4 {
        for y in 0..4 {
            for z in 0..4 {
                let edge =
                    x == 0 || x == 3 || y == 0 || y == 3 || z == 0 || z == 3;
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
    AssetBlueprint::from_world_region(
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
    .expect("showcase crate")
}

fn build_turret_base() -> AssetBlueprint {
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
    AssetBlueprint::from_world_region(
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
    .expect("turret base")
}

fn build_turret_barrel() -> AssetBlueprint {
    let mut w = VoxelWorld::new(3);
    let gun = VoxelMaterial::new_metallic(190, 72, 58, 6, true);
    for z in 0..5 {
        for x in 0..2 {
            for y in 0..2 {
                w.set_voxel(IVec3::new(x, y, z), gun);
            }
        }
    }
    AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(1, 1, 4),
        "turret_barrel",
        "Turret Barrel",
        vec!["rig".into()],
        Vec::new(),
    )
    .expect("turret barrel")
}

fn build_gothic_watchtower() -> AssetBlueprint {
    let mut w = VoxelWorld::new(6);
    let stone_dark = VoxelMaterial::new(82, 86, 94, 26);
    let stone_mid = VoxelMaterial::new(124, 128, 136, 24);
    let stone_trim = VoxelMaterial::new(178, 172, 158, 20);
    let interior = VoxelMaterial::new(34, 36, 44, 28);
    let metal = VoxelMaterial::new_metallic(175, 190, 210, 6, true);
    let gold = VoxelMaterial::new_metallic(235, 190, 72, 5, true);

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

    for y in 6..32 {
        let is_band = y == 6 || y == 15 || y == 24 || y == 31;
        for x in 4..20 {
            for z in 4..20 {
                let on_x = x == 4 || x == 19;
                let on_z = z == 4 || z == 19;
                if !on_x && !on_z {
                    if (x == 6 || x == 17 || z == 6 || z == 17) && y % 2 == 0 {
                        w.set_voxel(IVec3::new(x, y, z), interior);
                    }
                    continue;
                }
                let is_corner = (x <= 6 || x >= 17) && (z <= 6 || z >= 17);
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
                } else if is_corner || (x + y + z) % 3 == 0 {
                    stone_dark
                } else {
                    stone_mid
                };
                w.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }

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

    for y in 33..48 {
        let half = ((48 - y) / 3).max(0);
        for x in (11 - half)..=(12 + half) {
            for z in (11 - half)..=(12 + half) {
                let mat = if y >= 43 { gold } else { metal };
                w.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }

    AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(23, 47, 23),
        "lod_watchtower",
        "Gothic Watchtower",
        vec!["architecture".into(), "lod".into()],
        Vec::new(),
    )
    .expect("gothic watchtower")
}

fn build_heavy_mech_turret() -> AssetBlueprint {
    let mut w = VoxelWorld::new(5);
    let armor_blue = VoxelMaterial::new(58, 98, 138, 14);
    let armor_dark = VoxelMaterial::new(42, 48, 58, 18);
    let steel = VoxelMaterial::new_metallic(182, 192, 206, 6, true);
    let hazard = VoxelMaterial::new(228, 165, 38, 14);
    let core_cyan = VoxelMaterial::new(65, 225, 245, 6);

    for y in 0..6 {
        for x in 2..22 {
            for z in 2..22 {
                let notch = y < 3 && (x < 5 || x > 18) && (z % 3 == 0);
                if notch {
                    continue;
                }
                let mat = if y == 5
                    && (x == 2 || x == 21 || z == 2 || z == 21)
                {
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

    for y in 6..18 {
        let inset = if y >= 15 { 5 } else { 4 };
        for x in inset..(24 - inset) {
            for z in inset..(24 - inset) {
                let on_side = x == inset || x == 23 - inset;
                let on_front = z == 23 - inset;
                if on_side
                    && y >= 8
                    && y <= 13
                    && y % 2 == 0
                    && z >= 8
                    && z <= 15
                {
                    continue;
                }
                let mat = if on_front
                    && y >= 10
                    && y <= 13
                    && x >= 10
                    && x <= 13
                {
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

    for y in 18..24 {
        w.set_voxel(IVec3::new(11, y, 10), steel);
        if y == 22 || y == 23 {
            for x in 9..14 {
                w.set_voxel(IVec3::new(x, y, 10), hazard);
            }
        }
    }

    AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(23, 23, 23),
        "lod_mech_turret",
        "Heavy Mech Turret",
        vec!["mech".into(), "lod".into()],
        Vec::new(),
    )
    .expect("heavy mech turret")
}

fn build_layered_pine_tree() -> AssetBlueprint {
    let mut w = VoxelWorld::new(6);
    let bark_dark = VoxelMaterial::new(78, 52, 34, 28);
    let bark_mid = VoxelMaterial::new(104, 72, 46, 26);
    let leaf_deep = VoxelMaterial::new(34, 96, 44, 24);
    let leaf_mid = VoxelMaterial::new(52, 128, 56, 22);
    let leaf_tip = VoxelMaterial::new(84, 158, 72, 20);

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

    AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(23, 35, 23),
        "lod_pine_tree",
        "Layered Pine Tree",
        vec!["foliage".into(), "lod".into()],
        Vec::new(),
    )
    .expect("layered pine tree")
}

fn build_rpg_unit(
    id: &str,
    name: &str,
    body: VoxelMaterial,
    accent: VoxelMaterial,
    head: VoxelMaterial,
    weapon: VoxelMaterial,
) -> AssetBlueprint {
    let mut w = VoxelWorld::new(3);
    for y in 0..2 {
        w.set_voxel(IVec3::new(1, y, 1), accent);
        w.set_voxel(IVec3::new(2, y, 2), accent);
    }
    for x in 1..3 {
        for y in 2..4 {
            for z in 1..3 {
                w.set_voxel(IVec3::new(x, y, z), body);
            }
        }
    }
    w.set_voxel(IVec3::new(0, 3, 1), accent);
    w.set_voxel(IVec3::new(3, 3, 1), weapon);
    w.set_voxel(IVec3::new(3, 4, 1), weapon);
    w.set_voxel(IVec3::new(3, 5, 1), weapon);
    for x in 1..3 {
        for z in 1..3 {
            w.set_voxel(IVec3::new(x, 4, z), head);
        }
    }
    w.set_voxel(IVec3::new(1, 5, 1), accent);
    w.set_voxel(IVec3::new(2, 5, 2), accent);

    let mut bp = AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::new(3, 5, 3),
        id,
        name,
        vec!["unit".into(), "strategy-rpg".into()],
        Vec::new(),
    )
    .expect("rpg unit");
    bp.origin_anchor = [2.0, 0.0, 2.0];
    bp
}

fn build_rpg_cover_crate() -> AssetBlueprint {
    let mut w = VoxelWorld::new(3);
    let wood = VoxelMaterial::new(166, 118, 68, 22);
    let iron = VoxelMaterial::new_metallic(94, 100, 110, 8, true);
    for x in 0..4 {
        for y in 0..4 {
            for z in 0..4 {
                let corner = (x == 0 || x == 3) && (z == 0 || z == 3);
                w.set_voxel(
                    IVec3::new(x, y, z),
                    if corner { iron } else { wood },
                );
            }
        }
    }
    let mut bp = AssetBlueprint::from_world_region(
        &w,
        IVec3::ZERO,
        IVec3::splat(3),
        "rpg_cover_crate",
        "Tactical Cover Crate",
        vec!["prop".into(), "strategy-rpg".into()],
        Vec::new(),
    )
    .expect("rpg cover crate");
    bp.origin_anchor = [2.0, 0.0, 2.0];
    bp
}

fn main() {
    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/blueprints");
    fs::create_dir_all(&out_dir).expect("create assets/blueprints");
    println!("Generating workspace .svob assets into {}:", out_dir.display());

    write_svob(&out_dir, "stone_pillar.svob", &build_stone_pillar());
    write_svob(&out_dir, "wood_crate.svob", &build_wood_crate());
    write_svob(&out_dir, "showcase_crate.svob", &build_showcase_crate());
    write_svob(&out_dir, "turret_base.svob", &build_turret_base());
    write_svob(&out_dir, "turret_barrel.svob", &build_turret_barrel());
    write_svob(
        &out_dir,
        "gothic_watchtower.svob",
        &build_gothic_watchtower(),
    );
    write_svob(
        &out_dir,
        "heavy_mech_turret.svob",
        &build_heavy_mech_turret(),
    );
    write_svob(
        &out_dir,
        "layered_pine_tree.svob",
        &build_layered_pine_tree(),
    );
    write_svob(
        &out_dir,
        "rpg_player_knight.svob",
        &build_rpg_unit(
            "rpg_player_knight",
            "Player Knight",
            VoxelMaterial::new(56, 132, 224, 12),
            VoxelMaterial::new_metallic(196, 206, 220, 6, true),
            VoxelMaterial::new(235, 198, 168, 20),
            VoxelMaterial::new_metallic(220, 226, 236, 4, true),
        ),
    );
    write_svob(
        &out_dir,
        "rpg_player_ranger.svob",
        &build_rpg_unit(
            "rpg_player_ranger",
            "Player Ranger",
            VoxelMaterial::new(52, 168, 118, 18),
            VoxelMaterial::new(138, 96, 54, 22),
            VoxelMaterial::new(230, 192, 158, 20),
            VoxelMaterial::new(162, 114, 62, 18),
        ),
    );
    write_svob(
        &out_dir,
        "rpg_enemy_brute.svob",
        &build_rpg_unit(
            "rpg_enemy_brute",
            "Enemy Brute",
            VoxelMaterial::new(204, 66, 58, 16),
            VoxelMaterial::new_metallic(96, 86, 84, 8, true),
            VoxelMaterial::new(148, 178, 92, 22),
            VoxelMaterial::new_metallic(164, 158, 152, 6, true),
        ),
    );
    write_svob(
        &out_dir,
        "rpg_enemy_shaman.svob",
        &build_rpg_unit(
            "rpg_enemy_shaman",
            "Enemy Shaman",
            VoxelMaterial::new(142, 72, 196, 18),
            VoxelMaterial::new_metallic(218, 172, 68, 6, true),
            VoxelMaterial::new(152, 182, 98, 22),
            VoxelMaterial::new_metallic(235, 112, 48, 4, true),
        ),
    );
    write_svob(&out_dir, "rpg_cover_crate.svob", &build_rpg_cover_crate());
}
