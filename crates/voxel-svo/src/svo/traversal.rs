use super::*;

impl VoxelWorld {
    /// World-space position of the SVO root's min corner.
    pub fn origin(&self) -> Vec3 {
        Vec3::ZERO
    }

    /// Total side length of the SVO root cube in world units (`2^max_depth`).
    pub fn world_size(&self) -> f32 {
        (1u32 << self.max_depth) as f32
    }

    /// Compute world-space positions for every node, returned as `[x, y, z, half_extent]`.
    pub fn compute_node_positions(&self) -> Vec<[f32; 4]> {
        let world_size = (1u32 << self.max_depth) as f32;
        let mut positions = vec![[0.0f32; 4]; self.nodes.len()];
        self.fill_positions(
            self.root_index as usize,
            0.0,
            0.0,
            0.0,
            world_size,
            &mut positions,
        );
        positions
    }

    fn fill_positions(
        &self,
        idx: usize,
        ox: f32,
        oy: f32,
        oz: f32,
        size: f32,
        out: &mut Vec<[f32; 4]>,
    ) {
        let half = size * 0.5;
        out[idx] = [ox + half, oy + half, oz + half, half];

        let node = &self.nodes[idx];
        let mask = node.child_mask();
        if mask == 0 {
            return;
        }
        let first_child = node.first_child_index();
        let child_size = half;
        for slot in 0..8usize {
            if mask & (1 << slot) == 0 {
                continue;
            }
            let cx = if slot & 1 != 0 { ox + half } else { ox };
            let cy = if slot & 2 != 0 { oy + half } else { oy };
            let cz = if slot & 4 != 0 { oz + half } else { oz };
            self.fill_positions(
                first_child + slot,
                cx,
                cy,
                cz,
                child_size,
                out,
            );
        }
    }

    /// Traverse to the leaf node at the given position, returning its index.
    pub fn descend_to(
        &self,
        pos: IVec3,
    ) -> Option<usize> {
        if pos.x < 0 || pos.y < 0 || pos.z < 0 {
            return None;
        }
        let mut idx = self.root_index as usize;
        let mut size = 1u32 << self.max_depth;
        let (mut ox, mut oy, mut oz) = (0u32, 0u32, 0u32);

        for _ in 0..self.max_depth {
            let node = &self.nodes[idx];
            if node.is_leaf() {
                return Some(idx);
            }
            size >>= 1;
            let cx = (pos.x as u32).wrapping_sub(ox) >= size;
            let cy = (pos.y as u32).wrapping_sub(oy) >= size;
            let cz = (pos.z as u32).wrapping_sub(oz) >= size;
            if cx {
                ox += size;
            }
            if cy {
                oy += size;
            }
            if cz {
                oz += size;
            }
            let child_bit = child_index(cx, cy, cz);
            if node.child_mask() & (1 << child_bit) == 0 {
                return None;
            }
            idx = node.first_child_index() + child_bit;
        }
        Some(idx)
    }

    /// CPU-side ray-octree intersection.
    pub fn raycast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_dist: f32,
    ) -> Option<(Vec3, Vec3)> {
        let dir = direction.normalize();
        let step = 0.5f32;
        let mut t = 0.0f32;
        while t < max_dist {
            let p = origin + dir * t;
            let cell = p.floor().as_ivec3();
            if self
                .descend_to(cell)
                .map(|idx| self.nodes[idx].color_data != 0)
                .unwrap_or(false)
            {
                let eps = 0.5;
                let normal = Vec3::new(
                    self.density(cell + IVec3::X)
                        - self.density(cell - IVec3::X),
                    self.density(cell + IVec3::Y)
                        - self.density(cell - IVec3::Y),
                    self.density(cell + IVec3::Z)
                        - self.density(cell - IVec3::Z),
                ) * eps;
                let normal = if normal.length_squared() > 0.0 {
                    -normal.normalize()
                } else {
                    Vec3::Y
                };
                return Some((p, normal));
            }
            t += step;
        }
        None
    }
}

/// Result of an exact parametric 3D octree DDA raycast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DdaHit {
    /// Index of the hit leaf node in [`VoxelWorld::nodes`].
    pub node_idx: usize,
    /// World-space ray parameter `t` at the leaf entry face.
    pub t_enter: f32,
    /// World-space ray parameter `t` at the leaf exit face.
    pub t_exit: f32,
    /// World-space integer voxel coordinate of the hit leaf.
    pub cell: IVec3,
    /// Outward face normal of the entered voxel face.
    pub normal: Vec3,
}

#[derive(Clone, Copy)]
struct DdaFrame {
    node_idx: usize,
    aabb_min: Vec3,
    aabb_size: f32,
    t0: Vec3,
    t1: Vec3,
    next_oct: u32,
}

/// Mirror negative ray axes around `0.5` in `[0, 1]³` so the ray direction is
/// strictly positive along all three axes.
#[inline]
fn dda_setup_mirrored(
    ro_svo: Vec3,
    rd_svo: Vec3,
) -> (u32, Vec3, Vec3) {
    let mut mirror_mask = 0u32;
    let mut ro_m = ro_svo;
    let mut rd_m = rd_svo;
    if rd_m.x < 0.0 {
        mirror_mask |= 1;
        ro_m.x = 1.0 - ro_m.x;
        rd_m.x = -rd_m.x;
    }
    if rd_m.y < 0.0 {
        mirror_mask |= 2;
        ro_m.y = 1.0 - ro_m.y;
        rd_m.y = -rd_m.y;
    }
    if rd_m.z < 0.0 {
        mirror_mask |= 4;
        ro_m.z = 1.0 - ro_m.z;
        rd_m.z = -rd_m.z;
    }
    let inv_d = Vec3::new(
        1.0 / rd_m.x.max(1e-12),
        1.0 / rd_m.y.max(1e-12),
        1.0 / rd_m.z.max(1e-12),
    );
    let t0 = -ro_m * inv_d;
    let t1 = (Vec3::ONE - ro_m) * inv_d;
    (mirror_mask, t0, t1)
}

#[inline]
fn dda_first_octant(
    t0: Vec3,
    tm: Vec3,
) -> u32 {
    let t_enter = t0.x.max(t0.y).max(t0.z).max(0.0);
    let mut oct = 0u32;
    if t_enter >= tm.x {
        oct |= 1;
    }
    if t_enter >= tm.y {
        oct |= 2;
    }
    if t_enter >= tm.z {
        oct |= 4;
    }
    oct
}

#[inline]
fn dda_advance_octant(
    oct: u32,
    tm: Vec3,
    t1: Vec3,
) -> u32 {
    let cx = if oct & 1 != 0 { t1.x } else { tm.x };
    let cy = if oct & 2 != 0 { t1.y } else { tm.y };
    let cz = if oct & 4 != 0 { t1.z } else { tm.z };
    if cx <= cy && cx <= cz {
        if oct & 1 != 0 { 8 } else { oct | 1 }
    } else if cy <= cz {
        if oct & 2 != 0 { 8 } else { oct | 2 }
    } else if oct & 4 != 0 {
        8
    } else {
        oct | 4
    }
}

impl VoxelWorld {
    /// Exact parametric 3D octree DDA raycast (mirrors `svo_ray_march.wgsl`).
    ///
    /// Visits octants strictly front-to-back with zero per-child AABB slab
    /// tests and at most 1 stack slot per octree level.
    pub fn raycast_dda(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_dist: f32,
    ) -> Option<DdaHit> {
        let dir_len = direction.length();
        if dir_len < 1e-12 || max_dist <= 0.0 {
            return None;
        }
        let rd_world = direction / dir_len;
        let world_size = self.world_size();
        let inv_world_size = 1.0 / world_size;
        let ro_svo = (origin - self.origin()) * inv_world_size;
        let rd_svo = rd_world * inv_world_size;

        let (mirror_mask, root_t0, root_t1) = dda_setup_mirrored(ro_svo, rd_svo);
        let root_enter = root_t0.x.max(root_t0.y).max(root_t0.z);
        let root_exit = root_t1.x.min(root_t1.y).min(root_t1.z);
        if root_enter >= root_exit || root_exit <= 0.0 || root_enter > max_dist
        {
            return None;
        }

        let mut stack = [DdaFrame {
            node_idx: 0,
            aabb_min: Vec3::ZERO,
            aabb_size: 1.0,
            t0: Vec3::ZERO,
            t1: Vec3::ZERO,
            next_oct: 8,
        }; 16];
        let mut sp = 0usize;

        let root_tm = (root_t0 + root_t1) * 0.5;
        stack[0] = DdaFrame {
            node_idx: self.root_index as usize,
            aabb_min: Vec3::ZERO,
            aabb_size: 1.0,
            t0: root_t0,
            t1: root_t1,
            next_oct: dda_first_octant(root_t0, root_tm),
        };
        sp += 1;

        while sp > 0 {
            let top = sp - 1;
            let frame = stack[top];
            let node = self.nodes[frame.node_idx];
            let cmask = node.child_mask();

            if cmask == 0 {
                sp -= 1;
                if node.color_data != 0 {
                    let t_enter =
                        frame.t0.x.max(frame.t0.y).max(frame.t0.z).max(0.0);
                    let t_exit = frame.t1.x.min(frame.t1.y).min(frame.t1.z);
                    if t_enter <= max_dist && t_exit > 0.0 {
                        let normal = if frame.t0.x >= frame.t0.y
                            && frame.t0.x >= frame.t0.z
                        {
                            Vec3::new(
                                if rd_world.x >= 0.0 { -1.0 } else { 1.0 },
                                0.0,
                                0.0,
                            )
                        } else if frame.t0.y >= frame.t0.z {
                            Vec3::new(
                                0.0,
                                if rd_world.y >= 0.0 { -1.0 } else { 1.0 },
                                0.0,
                            )
                        } else {
                            Vec3::new(
                                0.0,
                                0.0,
                                if rd_world.z >= 0.0 { -1.0 } else { 1.0 },
                            )
                        };
                        let cell = (frame.aabb_min * world_size)
                            .round()
                            .as_ivec3();
                        return Some(DdaHit {
                            node_idx: frame.node_idx,
                            t_enter,
                            t_exit,
                            cell,
                            normal,
                        });
                    }
                }
                continue;
            }

            let tm = (frame.t0 + frame.t1) * 0.5;
            let mut oct = frame.next_oct;
            let mut descended = false;

            while oct < 8 {
                let next = dda_advance_octant(oct, tm, frame.t1);
                let real_ci = (oct ^ mirror_mask) as usize;
                if (cmask & (1u8 << real_ci)) != 0 {
                    let ct0 = Vec3::new(
                        if oct & 1 != 0 { tm.x } else { frame.t0.x },
                        if oct & 2 != 0 { tm.y } else { frame.t0.y },
                        if oct & 4 != 0 { tm.z } else { frame.t0.z },
                    );
                    let ct1 = Vec3::new(
                        if oct & 1 != 0 { frame.t1.x } else { tm.x },
                        if oct & 2 != 0 { frame.t1.y } else { tm.y },
                        if oct & 4 != 0 { frame.t1.z } else { tm.z },
                    );
                    let c_enter = ct0.x.max(ct0.y).max(ct0.z);
                    let c_exit = ct1.x.min(ct1.y).min(ct1.z);
                    if c_enter < c_exit && c_exit > 0.0 && c_enter <= max_dist {
                        stack[top].next_oct = next;
                        let child_size = frame.aabb_size * 0.5;
                        let child_min = frame.aabb_min
                            + Vec3::new(
                                (real_ci & 1) as f32,
                                ((real_ci >> 1) & 1) as f32,
                                ((real_ci >> 2) & 1) as f32,
                            ) * child_size;
                        let ctm = (ct0 + ct1) * 0.5;
                        stack[sp] = DdaFrame {
                            node_idx: node.first_child_index() + real_ci,
                            aabb_min: child_min,
                            aabb_size: child_size,
                            t0: ct0,
                            t1: ct1,
                            next_oct: dda_first_octant(ct0, ctm),
                        };
                        sp += 1;
                        descended = true;
                        break;
                    }
                }
                oct = next;
            }

            if !descended {
                sp -= 1;
            }
        }

        None
    }

    fn density(
        &self,
        pos: IVec3,
    ) -> f32 {
        self.descend_to(pos)
            .map(|idx| {
                if self.nodes[idx].color_data != 0 {
                    1.0
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0)
    }
}

#[cfg(test)]
mod dda_tests {
    use super::*;

    fn solid() -> VoxelMaterial {
        VoxelMaterial::new(200, 120, 80, 16)
    }

    #[test]
    fn dda_hits_voxel_from_all_axis_aligned_directions() {
        let mut world = VoxelWorld::new(5); // 32³
        let target = IVec3::new(10, 14, 21);
        world.set_voxel(target, solid());
        let center = target.as_vec3() + Vec3::splat(0.5);

        let dirs = [
            (Vec3::X, -Vec3::X),
            (-Vec3::X, Vec3::X),
            (Vec3::Y, -Vec3::Y),
            (-Vec3::Y, Vec3::Y),
            (Vec3::Z, -Vec3::Z),
            (-Vec3::Z, Vec3::Z),
        ];

        for (dir, expected_normal) in dirs {
            let origin = center - dir * 8.0;
            let hit = world
                .raycast_dda(origin, dir, 50.0)
                .unwrap_or_else(|| panic!("expected hit for dir {dir:?}"));
            assert_eq!(hit.cell, target, "wrong cell for dir {dir:?}");
            assert_eq!(
                hit.normal, expected_normal,
                "wrong normal for dir {dir:?}"
            );
            assert!((hit.t_enter - 7.5).abs() < 1e-3);
        }
    }

    #[test]
    fn dda_hits_voxel_from_all_eight_diagonal_octants() {
        let mut world = VoxelWorld::new(6); // 64³
        let target = IVec3::new(31, 32, 33);
        world.set_voxel(target, solid());
        let center = target.as_vec3() + Vec3::splat(0.5);

        for sx in [-1.0f32, 1.0] {
            for sy in [-1.0f32, 1.0] {
                for sz in [-1.0f32, 1.0] {
                    let dir = Vec3::new(sx, sy * 0.7, sz * 1.3).normalize();
                    let origin = center - dir * 15.0;
                    let hit = world.raycast_dda(origin, dir, 40.0).unwrap_or_else(
                        || panic!("expected diagonal hit for ({sx},{sy},{sz})"),
                    );
                    assert_eq!(hit.cell, target);
                }
            }
        }
    }

    #[test]
    fn dda_returns_closest_voxel_front_to_back() {
        let mut world = VoxelWorld::new(5);
        world.set_voxel(IVec3::new(5, 10, 10), solid());
        world.set_voxel(IVec3::new(15, 10, 10), solid());
        world.set_voxel(IVec3::new(25, 10, 10), solid());

        let hit_pos_x = world
            .raycast_dda(Vec3::new(0.5, 10.5, 10.5), Vec3::X, 50.0)
            .unwrap();
        assert_eq!(hit_pos_x.cell, IVec3::new(5, 10, 10));

        let hit_neg_x = world
            .raycast_dda(Vec3::new(31.5, 10.5, 10.5), -Vec3::X, 50.0)
            .unwrap();
        assert_eq!(hit_neg_x.cell, IVec3::new(25, 10, 10));
    }

    #[test]
    fn dda_handles_depth_12_without_stack_overflow() {
        let mut world = VoxelWorld::new(12); // 4096³
        let target = IVec3::new(2048, 1024, 2048);
        world.set_voxel(target, solid());
        let origin = Vec3::new(2048.5, 1044.5, 2108.5);
        let dir = (target.as_vec3() + Vec3::splat(0.5) - origin).normalize();

        let hit = world.raycast_dda(origin, dir, 200.0).unwrap();
        assert_eq!(hit.cell, target);
    }

    #[test]
    fn dda_respects_max_dist_and_misses_empty_space() {
        let mut world = VoxelWorld::new(5);
        world.set_voxel(IVec3::new(20, 10, 10), solid());

        // Too short
        assert!(world
            .raycast_dda(Vec3::new(0.5, 10.5, 10.5), Vec3::X, 10.0)
            .is_none());
        // Misses completely
        assert!(world
            .raycast_dda(Vec3::new(0.5, 2.5, 10.5), Vec3::X, 50.0)
            .is_none());
    }
}
