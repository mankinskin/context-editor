//! Deterministic, sparse, sector-chunked surface trample/compaction wear map (`P1.0b`).
//!
//! Stores 2 m × 2 m (`2 * FIXED_SCALE`) `u8` wear intensity (`0..=255`) per active
//! `64 m × 64 m` [`SectorId`] (`32 × 32 = 1,024` bytes per active sector).
//! Untouched or fully recovered wilderness sectors consume 0 bytes.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::coords::WorldPos;
use crate::fixed_math::FIXED_SCALE;
use crate::topology::SectorId;
use crate::DEFAULT_SECTOR_SIZE_M;

/// Side length of a single surface wear cell in meters (`2 m`).
pub const WEAR_CELL_SIZE_M: i64 = 2;

/// Side length of a single surface wear cell in fixed-point world units (`2 * FIXED_SCALE = 2,048`).
pub const WEAR_CELL_SIZE_FP: i64 = WEAR_CELL_SIZE_M * FIXED_SCALE;

/// Number of wear cells along one axis of a `64 m × 64 m` sector (`32`).
pub const SECTOR_WEAR_CELLS_PER_AXIS: i32 = (DEFAULT_SECTOR_SIZE_M / WEAR_CELL_SIZE_M) as i32;

/// Total number of wear cells per `64 m × 64 m` sector (`32 × 32 = 1,024`).
pub const SECTOR_WEAR_CELL_COUNT: usize =
    (SECTOR_WEAR_CELLS_PER_AXIS as usize) * (SECTOR_WEAR_CELLS_PER_AXIS as usize);

/// Quantize a `u8` trample wear value (`0..=255`) into 4 visual tiers (`0..=3`).
#[inline]
pub const fn wear_tier(w: u8) -> u8 {
    w >> 6
}

/// Deterministic, sparse, sector-chunked `2 m × 2 m` surface wear map.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceWearMap {
    #[serde(with = "chunk_map_serde")]
    chunks: BTreeMap<SectorId, Box<[u8; SECTOR_WEAR_CELL_COUNT]>>,
    /// Presentation-only dirty cell queue (`(cell_x, cell_z)`).
    /// Excluded from `hash_into` / `fnv1a_mix` so rendering drains never affect `state_hash()`.
    dirty_cells: BTreeSet<(i32, i32)>,
}

impl SurfaceWearMap {
    #[inline]
    pub const fn new() -> Self {
        Self {
            chunks: BTreeMap::new(),
            dirty_cells: BTreeSet::new(),
        }
    }

    /// Convert an authoritative [`WorldPos`] into global `2 m` wear cell coordinates `(cx, cz)`.
    #[inline]
    pub const fn cell_coords(pos: WorldPos) -> (i32, i32) {
        (
            pos.x.div_euclid(WEAR_CELL_SIZE_FP) as i32,
            pos.z.div_euclid(WEAR_CELL_SIZE_FP) as i32,
        )
    }

    /// Map global `2 m` wear cell coordinates `(cx, cz)` to `(SectorId, cell_index)` on `FlatPlane`.
    #[inline]
    const fn cell_sector_and_index(cx: i32, cz: i32) -> (SectorId, usize) {
        let gx = cx.div_euclid(SECTOR_WEAR_CELLS_PER_AXIS);
        let gz = cz.div_euclid(SECTOR_WEAR_CELLS_PER_AXIS);
        let lx = cx.rem_euclid(SECTOR_WEAR_CELLS_PER_AXIS) as usize;
        let lz = cz.rem_euclid(SECTOR_WEAR_CELLS_PER_AXIS) as usize;
        let idx = lz * (SECTOR_WEAR_CELLS_PER_AXIS as usize) + lx;
        (SectorId::new(0, gx, gz), idx)
    }

    /// Map an authoritative [`WorldPos`] to its owning [`SectorId`] and `0..1024` byte index,
    /// consistent with `SurfaceTopology::FlatPlane.sector_id_of` for `64 m` sectors.
    #[inline]
    pub const fn sector_and_index(pos: WorldPos) -> (SectorId, usize) {
        let (cx, cz) = Self::cell_coords(pos);
        Self::cell_sector_and_index(cx, cz)
    }

    /// Read wear intensity (`0..=255`) at `pos`.
    #[inline]
    pub fn get_wear_q8(&self, pos: WorldPos) -> u8 {
        let (cx, cz) = Self::cell_coords(pos);
        self.get_cell_wear_q8(cx, cz)
    }

    /// Read wear intensity (`0..=255`) at global `2 m` cell `(cell_x, cell_z)`.
    #[inline]
    pub fn get_cell_wear_q8(&self, cell_x: i32, cell_z: i32) -> u8 {
        let (sector, idx) = Self::cell_sector_and_index(cell_x, cell_z);
        self.chunks.get(&sector).map_or(0, |chunk| chunk[idx])
    }

    /// Saturating-add `delta` wear to the cell containing `pos`, returning the new wear value.
    ///
    /// Allocates the sector chunk only if `delta > 0`. Records `(cx, cz)` in `dirty_cells`
    /// whenever `wear_tier(old) != wear_tier(new)`.
    pub fn add_wear(&mut self, pos: WorldPos, delta: u8) -> u8 {
        let (cx, cz) = Self::cell_coords(pos);
        if delta == 0 {
            return self.get_cell_wear_q8(cx, cz);
        }
        let (sector, idx) = Self::cell_sector_and_index(cx, cz);
        let chunk = self
            .chunks
            .entry(sector)
            .or_insert_with(|| Box::new([0u8; SECTOR_WEAR_CELL_COUNT]));
        let old = chunk[idx];
        let new = old.saturating_add(delta);
        if new != old {
            chunk[idx] = new;
            if wear_tier(old) != wear_tier(new) {
                self.dirty_cells.insert((cx, cz));
            }
        }
        new
    }

    /// Raise wear to at least `min_wear_q8` across all `2 m` cells overlapping the
    /// axis-aligned footprint `[center - half_extents, center + half_extents]`.
    pub fn set_footprint_wear_min(
        &mut self,
        center: WorldPos,
        half_extents_fp: [i64; 2],
        min_wear_q8: u8,
    ) {
        if min_wear_q8 == 0 {
            return;
        }
        let hx = half_extents_fp[0].abs();
        let hz = half_extents_fp[1].abs();
        let (cx0, cz0) = Self::cell_coords(WorldPos::new(center.x - hx, center.y, center.z - hz));
        let (cx1, cz1) = Self::cell_coords(WorldPos::new(center.x + hx, center.y, center.z + hz));

        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                let (sector, idx) = Self::cell_sector_and_index(cx, cz);
                let chunk = self
                    .chunks
                    .entry(sector)
                    .or_insert_with(|| Box::new([0u8; SECTOR_WEAR_CELL_COUNT]));
                let old = chunk[idx];
                if old < min_wear_q8 {
                    chunk[idx] = min_wear_q8;
                    if wear_tier(old) != wear_tier(min_wear_q8) {
                        self.dirty_cells.insert((cx, cz));
                    }
                }
            }
        }
    }

    /// Decay all active wear cells by `decay_amount` (`saturating_sub`), recording
    /// tier-crossing `dirty_cells` and pruning any sector chunk whose cells all reach `0`.
    pub fn decay_step(&mut self, decay_amount: u8) {
        if decay_amount == 0 || self.chunks.is_empty() {
            return;
        }
        let mut empty_sectors = Vec::new();
        for (&sector, chunk) in &mut self.chunks {
            let mut all_zero = true;
            for lz in 0..(SECTOR_WEAR_CELLS_PER_AXIS as usize) {
                for lx in 0..(SECTOR_WEAR_CELLS_PER_AXIS as usize) {
                    let idx = lz * (SECTOR_WEAR_CELLS_PER_AXIS as usize) + lx;
                    let old = chunk[idx];
                    if old > 0 {
                        let new = old.saturating_sub(decay_amount);
                        chunk[idx] = new;
                        if wear_tier(old) != wear_tier(new) {
                            let cx = sector.gx * SECTOR_WEAR_CELLS_PER_AXIS + (lx as i32);
                            let cz = sector.gz * SECTOR_WEAR_CELLS_PER_AXIS + (lz as i32);
                            self.dirty_cells.insert((cx, cz));
                        }
                        if new != 0 {
                            all_zero = false;
                        }
                    }
                }
            }
            if all_zero {
                empty_sectors.push(sector);
            }
        }
        for sector in empty_sectors {
            self.chunks.remove(&sector);
        }
    }

    /// Drain up to `max_count` dirty `(cell_x, cell_z, wear_q8)` entries in deterministic order
    /// for budgeted presentation updates (e.g. `RegionPager` surface tinting).
    ///
    /// Presentation-only: calling this method does not alter `hash_into` or `fnv1a_mix`.
    pub fn take_dirty_cells(&mut self, max_count: usize) -> Vec<(i32, i32, u8)> {
        if max_count == 0 || self.dirty_cells.is_empty() {
            return Vec::new();
        }
        let take_n = max_count.min(self.dirty_cells.len());
        let mut out = Vec::with_capacity(take_n);
        for _ in 0..take_n {
            if let Some((cx, cz)) = self.dirty_cells.pop_first() {
                let wear = self.get_cell_wear_q8(cx, cz);
                out.push((cx, cz, wear));
            }
        }
        out
    }

    /// Number of active (`non-zero`) `64 m × 64 m` sector chunks currently allocated.
    #[inline]
    pub fn active_sector_count(&self) -> usize {
        self.chunks.len()
    }

    /// Feed deterministic authoritative wear state into `hasher_fn` in sorted `SectorId` order.
    ///
    /// Excludes transient presentation-only `dirty_cells`.
    pub fn hash_into(&self, mut hasher_fn: impl FnMut(&[u8])) {
        hasher_fn(&(self.chunks.len() as u64).to_le_bytes());
        for (&sector, chunk) in &self.chunks {
            hasher_fn(&[sector.face]);
            hasher_fn(&sector.gx.to_le_bytes());
            hasher_fn(&sector.gz.to_le_bytes());
            hasher_fn(chunk.as_slice());
        }
    }

    /// Mix deterministic authoritative wear state into an FNV-1a 64-bit hash.
    ///
    /// Excludes transient presentation-only `dirty_cells`.
    #[inline]
    pub fn fnv1a_mix(&self, mut hash: u64) -> u64 {
        self.hash_into(|bytes| {
            for &b in bytes {
                hash ^= b as u64;
                hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
            }
        });
        hash
    }
}

mod chunk_map_serde {
    use super::*;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S>(
        map: &BTreeMap<SectorId, Box<[u8; SECTOR_WEAR_CELL_COUNT]>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        use serde::ser::SerializeMap;
        let mut ser_map = serializer.serialize_map(Some(map.len()))?;
        for (k, v) in map {
            ser_map.serialize_entry(k, v.as_slice())?;
        }
        ser_map.end()
    }

    pub fn deserialize<'de, D>(
        deserializer: D,
    ) -> Result<BTreeMap<SectorId, Box<[u8; SECTOR_WEAR_CELL_COUNT]>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ChunkMapVisitor;

        impl<'de> serde::de::Visitor<'de> for ChunkMapVisitor {
            type Value = BTreeMap<SectorId, Box<[u8; SECTOR_WEAR_CELL_COUNT]>>;

            fn expecting(&self, formatter: &mut core::fmt::Formatter) -> core::fmt::Result {
                formatter.write_str("a map of SectorId to 1024-byte wear chunks")
            }

            fn visit_map<M>(self, mut access: M) -> Result<Self::Value, M::Error>
            where
                M: serde::de::MapAccess<'de>,
            {
                let mut map = BTreeMap::new();
                while let Some((k, bytes)) = access.next_entry::<SectorId, Vec<u8>>()? {
                    if bytes.len() != SECTOR_WEAR_CELL_COUNT {
                        return Err(serde::de::Error::invalid_length(
                            bytes.len(),
                            &"1024 bytes",
                        ));
                    }
                    let mut arr = Box::new([0u8; SECTOR_WEAR_CELL_COUNT]);
                    arr.copy_from_slice(&bytes);
                    map.insert(k, arr);
                }
                Ok(map)
            }
        }

        deserializer.deserialize_map(ChunkMapVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topology::SurfaceTopology;

    #[test]
    fn negative_coord_div_euclid_sector_boundaries() {
        let sector_size_fp = DEFAULT_SECTOR_SIZE_M * FIXED_SCALE;
        let test_positions = [
            WorldPos::new(0, 0, 0),
            WorldPos::new(-1, 0, -1),
            WorldPos::new(-WEAR_CELL_SIZE_FP, 0, -WEAR_CELL_SIZE_FP),
            WorldPos::new(-sector_size_fp, 0, -sector_size_fp),
            WorldPos::new(-sector_size_fp - 1, 0, -sector_size_fp - 1),
            WorldPos::new(sector_size_fp - 1, 0, sector_size_fp),
        ];

        for pos in test_positions {
            let expected_sector = SurfaceTopology::FlatPlane.sector_id_of(pos, sector_size_fp);
            let (sector, idx) = SurfaceWearMap::sector_and_index(pos);
            assert_eq!(sector, expected_sector, "sector mismatch at {pos:?}");
            assert!(idx < SECTOR_WEAR_CELL_COUNT);
        }

        // -1 fp is cell (-1, -1) -> last cell (31, 31) of sector (-1, -1).
        let (sec_neg1, idx_neg1) = SurfaceWearMap::sector_and_index(WorldPos::new(-1, 0, -1));
        assert_eq!(sec_neg1, SectorId::new(0, -1, -1));
        assert_eq!(idx_neg1, 31 * 32 + 31);

        // -64m exact is cell (-32, -32) -> first cell (0, 0) of sector (-1, -1).
        let (sec_neg64, idx_neg64) =
            SurfaceWearMap::sector_and_index(WorldPos::new(-sector_size_fp, 0, -sector_size_fp));
        assert_eq!(sec_neg64, SectorId::new(0, -1, -1));
        assert_eq!(idx_neg64, 0);

        // -64m - 1 fp is cell (-33, -33) -> last cell (31, 31) of sector (-2, -2).
        let (sec_neg64_1, idx_neg64_1) = SurfaceWearMap::sector_and_index(WorldPos::new(
            -sector_size_fp - 1,
            0,
            -sector_size_fp - 1,
        ));
        assert_eq!(sec_neg64_1, SectorId::new(0, -2, -2));
        assert_eq!(idx_neg64_1, 31 * 32 + 31);
    }

    #[test]
    fn saturating_wear_and_tier_crossing_dirty_cells() {
        let mut wear = SurfaceWearMap::new();
        let pos = WorldPos::from_whole_meters(-3, 0, 5);
        assert_eq!(wear.active_sector_count(), 0);

        // Adding 0 does not allocate a sector chunk.
        assert_eq!(wear.add_wear(pos, 0), 0);
        assert_eq!(wear.active_sector_count(), 0);

        // 0 -> 40 stays in tier 0 (40 >> 6 == 0), so no dirty cell recorded.
        assert_eq!(wear.add_wear(pos, 40), 40);
        assert_eq!(wear.active_sector_count(), 1);
        assert!(wear.take_dirty_cells(16).is_empty());

        // 40 -> 70 crosses from tier 0 to tier 1 (70 >> 6 == 1).
        assert_eq!(wear.add_wear(pos, 30), 70);
        let dirty = wear.take_dirty_cells(16);
        let (cx, cz) = SurfaceWearMap::cell_coords(pos);
        assert_eq!(dirty, vec![(cx, cz, 70)]);
        assert!(wear.take_dirty_cells(16).is_empty());

        // Saturates at 255.
        assert_eq!(wear.add_wear(pos, 240), 255);
        assert_eq!(wear.get_wear_q8(pos), 255);
        assert_eq!(wear_tier(255), 3);
        assert_eq!(wear.take_dirty_cells(16), vec![(cx, cz, 255)]);
    }

    #[test]
    fn decay_step_records_tier_crossings_and_prunes_empty_chunks() {
        let mut wear = SurfaceWearMap::new();
        let pos = WorldPos::from_whole_meters(10, 0, -10);
        wear.add_wear(pos, 130); // tier 2
        let _ = wear.take_dirty_cells(16);
        assert_eq!(wear.active_sector_count(), 1);

        // 130 -> 120 crosses from tier 2 to tier 1.
        wear.decay_step(10);
        assert_eq!(wear.get_wear_q8(pos), 120);
        let (cx, cz) = SurfaceWearMap::cell_coords(pos);
        assert_eq!(wear.take_dirty_cells(16), vec![(cx, cz, 120)]);
        assert_eq!(wear.active_sector_count(), 1);

        // Decay to 0 prunes the sector chunk completely.
        wear.decay_step(200);
        assert_eq!(wear.get_wear_q8(pos), 0);
        assert_eq!(wear.active_sector_count(), 0);
        assert_eq!(wear.take_dirty_cells(16), vec![(cx, cz, 0)]);
    }

    #[test]
    fn hash_is_invariant_to_take_dirty_cells_and_tracks_footprint() {
        let mut wear_a = SurfaceWearMap::new();
        let mut wear_b = SurfaceWearMap::new();

        let center = WorldPos::from_whole_meters(-2, 0, 2);
        let half = [3 * FIXED_SCALE, 3 * FIXED_SCALE];
        wear_a.set_footprint_wear_min(center, half, 192);
        wear_b.set_footprint_wear_min(center, half, 192);

        let h_before = wear_a.fnv1a_mix(0xCBF2_9CE4_8422_2325);
        let drained = wear_a.take_dirty_cells(4);
        assert_eq!(drained.len(), 4);
        let h_after_partial_drain = wear_a.fnv1a_mix(0xCBF2_9CE4_8422_2325);
        let h_b_undrained = wear_b.fnv1a_mix(0xCBF2_9CE4_8422_2325);

        assert_eq!(h_before, h_after_partial_drain);
        assert_eq!(h_before, h_b_undrained);
    }
}
