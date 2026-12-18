//! Scenario descriptors, viewport specs, generation-safe IDs, and semantic alias bindings.

use std::collections::BTreeMap;

use serde::{
    Deserialize,
    Serialize,
};
use thiserror::Error;

use crate::diagnostics::DiagnosticChannel;

/// Logical viewport dimensions and device pixel ratio (`scale_factor`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewportSpec {
    pub logical_width: u32,
    pub logical_height: u32,
    pub dpr: f32,
}

impl Default for ViewportSpec {
    fn default() -> Self {
        Self {
            logical_width: 1280,
            logical_height: 720,
            dpr: 1.0,
        }
    }
}

impl ViewportSpec {
    pub fn new(
        logical_width: u32,
        logical_height: u32,
        dpr: f32,
    ) -> Self {
        Self {
            logical_width,
            logical_height,
            dpr,
        }
    }

    pub fn physical_size(&self) -> (u32, u32) {
        let w = ((self.logical_width as f32) * self.dpr)
            .round()
            .max(1.0) as u32;
        let h = ((self.logical_height as f32) * self.dpr)
            .round()
            .max(1.0) as u32;
        (w, h)
    }

    pub fn logical_size_f32(&self) -> (f32, f32) {
        (self.logical_width as f32, self.logical_height as f32)
    }
}

/// Cross-driver scenario metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScenarioDescriptor {
    pub id: String,
    pub app: String,
    pub fixture: String,
    pub seed: u64,
    pub viewport: ViewportSpec,
    pub required_capabilities: Vec<String>,
    pub diagnostic_channels: Vec<DiagnosticChannel>,
}

/// Target reference for pointer steps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TargetRef {
    ViewportPx([f32; 2]),
    Alias(String),
}

/// Generation-safe domain entity identifier `(index, generation)`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct GenerationSafeId {
    pub index: u32,
    pub generation: u32,
}

impl GenerationSafeId {
    pub const fn new(
        index: u32,
        generation: u32,
    ) -> Self {
        Self { index, generation }
    }
}

/// Runtime binding for a semantic scenario alias.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundAlias {
    pub alias: String,
    pub domain_id: Option<GenerationSafeId>,
    #[cfg(feature = "bevy-driver")]
    #[serde(skip)]
    pub bevy_entity: Option<bevy::ecs::entity::Entity>,
}

impl BoundAlias {
    pub fn domain(
        alias: impl Into<String>,
        domain_id: GenerationSafeId,
    ) -> Self {
        Self {
            alias: alias.into(),
            domain_id: Some(domain_id),
            #[cfg(feature = "bevy-driver")]
            bevy_entity: None,
        }
    }

    #[cfg(feature = "bevy-driver")]
    pub fn entity(
        alias: impl Into<String>,
        entity: bevy::ecs::entity::Entity,
        domain_id: Option<GenerationSafeId>,
    ) -> Self {
        Self {
            alias: alias.into(),
            domain_id,
            bevy_entity: Some(entity),
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AliasError {
    #[error("alias '{0}' is already bound (call rebind to overwrite)")]
    DuplicateAlias(String),
    #[error("unknown alias '{0}'")]
    UnknownAlias(String),
    #[error("alias '{0}' has no domain_id bound")]
    MissingDomainId(String),
    #[error("alias '{0}' has no bevy_entity bound")]
    MissingEntity(String),
}

/// Deterministic map of scenario semantic aliases to live domain IDs / Bevy entities.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AliasMap {
    inner: BTreeMap<String, BoundAlias>,
}

impl AliasMap {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bind a new alias; returns `DuplicateAlias` if already bound.
    pub fn bind(
        &mut self,
        entry: BoundAlias,
    ) -> Result<(), AliasError> {
        if self.inner.contains_key(&entry.alias) {
            return Err(AliasError::DuplicateAlias(entry.alias));
        }
        self.inner.insert(entry.alias.clone(), entry);
        Ok(())
    }

    /// Convenience helper to bind a domain `(index, generation)` ID.
    pub fn bind_domain(
        &mut self,
        alias: impl Into<String>,
        domain_id: GenerationSafeId,
    ) -> Result<(), AliasError> {
        self.bind(BoundAlias::domain(alias, domain_id))
    }

    #[cfg(feature = "bevy-driver")]
    pub fn bind_entity(
        &mut self,
        alias: impl Into<String>,
        entity: bevy::ecs::entity::Entity,
        domain_id: Option<GenerationSafeId>,
    ) -> Result<(), AliasError> {
        self.bind(BoundAlias::entity(alias, entity, domain_id))
    }

    /// Explicitly overwrite or insert an alias binding.
    pub fn rebind(
        &mut self,
        entry: BoundAlias,
    ) {
        self.inner.insert(entry.alias.clone(), entry);
    }

    pub fn rebind_domain(
        &mut self,
        alias: impl Into<String>,
        domain_id: GenerationSafeId,
    ) {
        self.rebind(BoundAlias::domain(alias, domain_id));
    }

    pub fn get(
        &self,
        alias: &str,
    ) -> Option<&BoundAlias> {
        self.inner.get(alias)
    }

    pub fn resolve_domain(
        &self,
        alias: &str,
    ) -> Result<GenerationSafeId, AliasError> {
        let entry = self
            .inner
            .get(alias)
            .ok_or_else(|| AliasError::UnknownAlias(alias.to_string()))?;
        entry
            .domain_id
            .ok_or_else(|| AliasError::MissingDomainId(alias.to_string()))
    }

    #[cfg(feature = "bevy-driver")]
    pub fn resolve_entity(
        &self,
        alias: &str,
    ) -> Result<bevy::ecs::entity::Entity, AliasError> {
        let entry = self
            .inner
            .get(alias)
            .ok_or_else(|| AliasError::UnknownAlias(alias.to_string()))?;
        entry
            .bevy_entity
            .ok_or_else(|| AliasError::MissingEntity(alias.to_string()))
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }

    pub fn entries(&self) -> impl Iterator<Item = &BoundAlias> {
        self.inner.values()
    }
}

/// Deterministic SplitMix64 PRNG for zero-dependency test permutation shuffling.
#[derive(Clone, Debug)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Deterministic Fisher-Yates shuffle driven by `seed`.
pub fn deterministic_shuffle<T>(
    items: &mut [T],
    seed: u64,
) {
    if items.len() <= 1 {
        return;
    }
    let mut rng = DeterministicRng::new(seed);
    for i in (1..items.len()).rev() {
        let j = (rng.next_u64() as usize) % (i + 1);
        items.swap(i, j);
    }
}

/// Build the canonical `[forward, reverse, seed_0, seed_1, ...]` ordering schedule.
pub fn build_suite_orderings<T: Clone>(
    items: &[T],
    seeds: &[u64],
) -> Vec<(String, Vec<T>)> {
    let mut out = Vec::with_capacity(2 + seeds.len());
    out.push(("forward".to_string(), items.to_vec()));
    let mut rev = items.to_vec();
    rev.reverse();
    out.push(("reverse".to_string(), rev));
    for &seed in seeds {
        let mut shuffled = items.to_vec();
        deterministic_shuffle(&mut shuffled, seed);
        out.push((format!("seed:0x{seed:X}"), shuffled));
    }
    out
}

/// Outcome of an A-B-A isolation equivalence check on a reused/reset harness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbaOutcome<D> {
    pub a_fresh_initial_hash: u64,
    pub a_fresh_final_hash: u64,
    pub b_final_hash: u64,
    pub a_reused_initial_hash: u64,
    pub a_reused_final_hash: u64,
    pub a_fresh_delta: D,
    pub a_reused_delta: D,
}

/// Run `A (fresh) -> B -> reset -> A (reused)` and assert bit-identical `initial_state_hash`,
/// `final_state_hash`, and scenario delta `D` across all 3 runs (`0 / 3` failures).
pub fn verify_aba_equivalence<S, D, FA, FB, FR>(
    state: &mut S,
    mut run_a: FA,
    mut run_b: FB,
    mut reset_for_next: FR,
) -> Result<AbaOutcome<D>, String>
where
    D: PartialEq + std::fmt::Debug,
    FA: FnMut(&mut S) -> Result<(u64, u64, D), String>,
    FB: FnMut(&mut S) -> Result<u64, String>,
    FR: FnMut(&mut S),
{
    let (a_fresh_initial_hash, a_fresh_final_hash, a_fresh_delta) = run_a(state)?;
    reset_for_next(state);
    let b_final_hash = run_b(state)?;
    reset_for_next(state);
    let (a_reused_initial_hash, a_reused_final_hash, a_reused_delta) = run_a(state)?;

    if a_fresh_initial_hash != a_reused_initial_hash {
        return Err(format!(
            "A-B-A initial_state_hash drift: fresh=0x{a_fresh_initial_hash:016x}, reused=0x{a_reused_initial_hash:016x}"
        ));
    }
    if a_fresh_final_hash != a_reused_final_hash {
        return Err(format!(
            "A-B-A final_state_hash drift: fresh=0x{a_fresh_final_hash:016x}, reused=0x{a_reused_final_hash:016x}"
        ));
    }
    if a_fresh_delta != a_reused_delta {
        return Err(format!(
            "A-B-A delta drift: fresh={a_fresh_delta:?}, reused={a_reused_delta:?}"
        ));
    }

    Ok(AbaOutcome {
        a_fresh_initial_hash,
        a_fresh_final_hash,
        b_final_hash,
        a_reused_initial_hash,
        a_reused_final_hash,
        a_fresh_delta,
        a_reused_delta,
    })
}

/// Run `cases` in `[forward, reverse, seeds...]` orderings and assert every case
/// produces the exact same `(initial_hash, final_hash)` across all orderings.
pub fn verify_ordering_independence<K, F>(
    cases: &[K],
    seeds: &[u64],
    mut run_case: F,
) -> Result<Vec<(String, Vec<(K, u64)>)>, String>
where
    K: Clone + Ord + std::fmt::Debug,
    F: FnMut(&str, &K) -> Result<(u64, u64), String>,
{
    let orderings = build_suite_orderings(cases, seeds);
    let mut baseline: BTreeMap<K, (u64, u64)> = BTreeMap::new();
    let mut records = Vec::with_capacity(orderings.len());

    for (ord_name, ordered_cases) in orderings {
        let mut ord_hashes = Vec::with_capacity(ordered_cases.len());
        for case in &ordered_cases {
            let (init_h, final_h) = run_case(&ord_name, case)?;
            if let Some(&(base_init, base_final)) = baseline.get(case) {
                if init_h != base_init || final_h != base_final {
                    return Err(format!(
                        "ordering '{ord_name}' discrepancy for {case:?}: got (init=0x{init_h:016x}, final=0x{final_h:016x}), baseline (init=0x{base_init:016x}, final=0x{base_final:016x})"
                    ));
                }
            } else {
                baseline.insert(case.clone(), (init_h, final_h));
            }
            ord_hashes.push((case.clone(), final_h));
        }
        records.push((ord_name, ord_hashes));
    }

    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alias_map_refuses_duplicate_and_allows_rebind() {
        let mut map = AliasMap::new();
        let id1 = GenerationSafeId::new(3, 1);
        let id2 = GenerationSafeId::new(3, 2);

        map.bind_domain("worker_1", id1).expect("first bind");
        let err = map.bind_domain("worker_1", id2).unwrap_err();
        assert_eq!(err, AliasError::DuplicateAlias("worker_1".to_string()));
        assert_eq!(map.resolve_domain("worker_1").unwrap(), id1);

        map.rebind_domain("worker_1", id2);
        assert_eq!(map.resolve_domain("worker_1").unwrap(), id2);
        assert_eq!(map.entries().count(), 1);

        map.clear();
        assert_eq!(map.entries().count(), 0);
        assert_eq!(
            map.resolve_domain("worker_1").unwrap_err(),
            AliasError::UnknownAlias("worker_1".to_string())
        );
    }

    #[test]
    fn deterministic_shuffle_and_isolation_helpers_work() {
        let cases = ["a", "b", "c", "d"];
        let orderings = build_suite_orderings(&cases, &[0xA11CE, 0xB0B0, 0xCAFE]);
        assert_eq!(orderings.len(), 5);
        assert_eq!(orderings[0].0, "forward");
        assert_eq!(orderings[1].0, "reverse");
        assert_eq!(orderings[1].1, vec!["d", "c", "b", "a"]);

        let mut counter = 0u64;
        let aba = verify_aba_equivalence(
            &mut counter,
            |c| {
                let init = *c;
                *c += 7;
                Ok((init, *c, vec![7]))
            },
            |c| {
                *c += 99;
                Ok(*c)
            },
            |c| *c = 0,
        )
        .expect("clean A-B-A");
        assert_eq!(aba.a_fresh_final_hash, aba.a_reused_final_hash);

        let ord_res = verify_ordering_independence(
            &cases,
            &[0xA11CE, 0xB0B0, 0xCAFE],
            |_ord, k| Ok((1, k.as_bytes()[0] as u64)),
        );
        assert!(ord_res.is_ok());
    }
}
