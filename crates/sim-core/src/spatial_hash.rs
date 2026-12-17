//! Deterministic fixed-point spatial hash grid for O(N) local neighbor queries
//! and collision/separation without HashMap iteration nondeterminism or per-tick heap churn.

use world_geo::fixed_math::FIXED_SCALE;
use world_geo::WorldPos;

/// Default spatial hash cell size (`4 m × 4 m`).
pub const DEFAULT_SPATIAL_CELL_SIZE_FP: i64 = 4 * FIXED_SCALE;

/// Reusable, sorted flat-array spatial hash grid over horizontal `(X, Z)` cells.
#[derive(Clone, Debug)]
pub struct SpatialHashGrid {
    cell_size_fp: i64,
    entries: Vec<(i32, i32, u32)>,
}

impl Default for SpatialHashGrid {
    fn default() -> Self {
        Self::new(DEFAULT_SPATIAL_CELL_SIZE_FP)
    }
}

impl SpatialHashGrid {
    pub fn new(cell_size_fp: i64) -> Self {
        Self {
            cell_size_fp: if cell_size_fp > 0 {
                cell_size_fp
            } else {
                DEFAULT_SPATIAL_CELL_SIZE_FP
            },
            entries: Vec::new(),
        }
    }

    #[inline]
    pub fn cell_of(&self, pos: WorldPos) -> (i32, i32) {
        (
            pos.x.div_euclid(self.cell_size_fp) as i32,
            pos.z.div_euclid(self.cell_size_fp) as i32,
        )
    }

    #[inline]
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    #[inline]
    pub fn insert(&mut self, pos: WorldPos, slot: u32) {
        let (cx, cz) = self.cell_of(pos);
        self.entries.push((cx, cz, slot));
    }

    /// Sort entries by `(cx, cz, slot)` so all cell lookups and neighbor iteration
    /// orders are 100% deterministic.
    #[inline]
    pub fn finalize(&mut self) {
        self.entries.sort_unstable();
    }

    /// Visit every entity slot in the 3×3 cell neighborhood around `pos` in deterministic
    /// `(cx, cz, slot)` order.
    #[inline]
    pub fn for_each_neighbor_3x3(&self, pos: WorldPos, mut f: impl FnMut(u32)) {
        let (cx, cz) = self.cell_of(pos);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let key = (cx.wrapping_add(dx), cz.wrapping_add(dz));
                let start = self.entries.partition_point(|e| (e.0, e.1) < key);
                for &(ex, ez, slot) in &self.entries[start..] {
                    if (ex, ez) != key {
                        break;
                    }
                    f(slot);
                }
            }
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
