//! Day-1 deterministic contract ledger (`ContractLedger`) for construction,
//! hauling, production, ground-pile clearing, and harvest orders (`P1.2`).

use std::collections::BTreeMap;

use serde::{
    Deserialize,
    Serialize,
};
use world_geo::WorldPos;

use crate::archetype::{
    ArchetypeRegistry,
    ItemKind,
};
use crate::command::FactionId;
use crate::economy::EconomyState;
use crate::entity::{
    EntityLifecycle,
    EntityTable,
    SimEntityId,
};

/// Monotonically assigned deterministic contract identifier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ContractId(pub u64);

/// Category and target parameters of a unit-claimable work contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ContractKind {
    HaulToConstruction {
        site_id: SimEntityId,
        item: ItemKind,
        qty_needed: u32,
    },
    BuildStructure {
        site_id: SimEntityId,
    },
    HaulToProduction {
        building_id: SimEntityId,
        item: ItemKind,
        qty_needed: u32,
    },
    OperateProduction {
        building_id: SimEntityId,
    },
    ClearGroundPile {
        pile_id: SimEntityId,
        item: ItemKind,
    },
    HarvestTarget {
        node_id: SimEntityId,
    },
}

impl ContractKind {
    #[inline]
    pub const fn target_entity(self) -> SimEntityId {
        match self {
            Self::HaulToConstruction { site_id, .. } | Self::BuildStructure { site_id } => site_id,
            Self::HaulToProduction { building_id, .. }
            | Self::OperateProduction { building_id } => building_id,
            Self::ClearGroundPile { pile_id, .. } => pile_id,
            Self::HarvestTarget { node_id } => node_id,
        }
    }
}

/// Authoritative contract entry stored in [`ContractLedger`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractEntry {
    pub id: ContractId,
    pub faction: FactionId,
    pub kind: ContractKind,
    pub target_pos: WorldPos,
    pub priority: u8,
    pub claimed_by: Option<SimEntityId>,
    pub source_entity: Option<SimEntityId>,
    pub reserved_qty: u32,
    pub created_tick: u64,
}

/// Deterministic `BTreeMap`-backed contract ledger on `SimWorld`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractLedger {
    pub next_id: u64,
    pub entries: BTreeMap<ContractId, ContractEntry>,
}

impl Default for ContractLedger {
    fn default() -> Self {
        Self {
            next_id: 1,
            entries: BTreeMap::new(),
        }
    }
}

impl ContractLedger {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(
        &mut self,
        faction: FactionId,
        kind: ContractKind,
        target_pos: WorldPos,
        priority: u8,
        source_entity: Option<SimEntityId>,
        created_tick: u64,
    ) -> ContractId {
        let id = ContractId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        self.entries.insert(
            id,
            ContractEntry {
                id,
                faction,
                kind,
                target_pos,
                priority,
                claimed_by: None,
                source_entity,
                reserved_qty: 0,
                created_tick,
            },
        );
        id
    }

    #[inline]
    pub fn get(&self, id: ContractId) -> Option<&ContractEntry> {
        self.entries.get(&id)
    }

    #[inline]
    pub fn get_mut(&mut self, id: ContractId) -> Option<&mut ContractEntry> {
        self.entries.get_mut(&id)
    }

    #[inline]
    pub fn remove(&mut self, id: ContractId) -> Option<ContractEntry> {
        self.entries.remove(&id)
    }

    /// Claim an unclaimed contract for `worker_id` with optional paired `source_entity` and `reserved_qty`.
    pub fn claim(
        &mut self,
        id: ContractId,
        worker_id: SimEntityId,
        source_entity: Option<SimEntityId>,
        reserved_qty: u32,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        if entry.claimed_by.is_some() {
            return false;
        }
        entry.claimed_by = Some(worker_id);
        entry.source_entity = source_entity;
        entry.reserved_qty = reserved_qty;
        true
    }

    /// Release all contract claims held by `worker_id` and cleanly release any paired
    /// `StorageTable::reserved_out` or `ConstructionSiteState::reserved_incoming` reservations.
    pub fn release_claims_for_worker(
        &mut self,
        worker_id: SimEntityId,
        economy: &mut EconomyState,
    ) {
        for entry in self.entries.values_mut() {
            if entry.claimed_by != Some(worker_id) {
                continue;
            }
            let rqty = entry.reserved_qty;
            match entry.kind {
                ContractKind::HaulToConstruction { site_id, item, .. } => {
                    if rqty > 0 {
                        if let Some(src) = entry.source_entity {
                            if let Some(inv) = economy.storage.get_mut(&src) {
                                if let Some(cur) = inv.reserved_out.get_mut(&item) {
                                    *cur = cur.saturating_sub(rqty);
                                    if *cur == 0 {
                                        inv.reserved_out.remove(&item);
                                    }
                                }
                            }
                        }
                        if let Some(site) = economy.construction_sites.get_mut(&site_id) {
                            if let Some(cur) = site.reserved_incoming.get_mut(&item) {
                                *cur = cur.saturating_sub(rqty);
                                if *cur == 0 {
                                    site.reserved_incoming.remove(&item);
                                }
                            }
                        }
                    }
                }
                ContractKind::HaulToProduction { item, .. } => {
                    if rqty > 0 {
                        if let Some(src) = entry.source_entity {
                            if let Some(inv) = economy.storage.get_mut(&src) {
                                if let Some(cur) = inv.reserved_out.get_mut(&item) {
                                    *cur = cur.saturating_sub(rqty);
                                    if *cur == 0 {
                                        inv.reserved_out.remove(&item);
                                    }
                                }
                            }
                        }
                    }
                }
                ContractKind::BuildStructure { .. }
                | ContractKind::OperateProduction { .. }
                | ContractKind::ClearGroundPile { .. }
                | ContractKind::HarvestTarget { .. } => {}
            }
            entry.claimed_by = None;
            entry.source_entity = None;
            entry.reserved_qty = 0;
        }
    }

    /// Auto-reconcile derived contracts from `ConstructionSiteTable`, `ProductionTable`,
    /// and `GroundPileTable` without creating duplicates, and prune obsolete contracts.
    pub fn reconcile(
        &mut self,
        entities: &EntityTable,
        economy: &EconomyState,
        registry: &ArchetypeRegistry,
        tick: u64,
    ) {
        // 1. Prune contracts whose target entity is dead or whose backing state is no longer valid.
        let mut to_remove: Vec<ContractId> = Vec::new();
        for (&cid, entry) in &self.entries {
            let valid = match entry.kind {
                ContractKind::HaulToConstruction { site_id, item, .. } => {
                    if let Some(site) = economy.construction_sites.get(&site_id) {
                        let req = site
                            .required
                            .iter()
                            .filter(|(k, _)| *k == item)
                            .map(|(_, q)| *q)
                            .sum::<u32>();
                        let del = site
                            .delivered
                            .iter()
                            .filter(|s| s.item() == item)
                            .map(|s| s.amount())
                            .sum::<u32>();
                        entities.slot_of(site_id).is_some() && req > del
                    } else {
                        false
                    }
                }
                ContractKind::BuildStructure { site_id } => {
                    if let Some(site) = economy.construction_sites.get(&site_id) {
                        let all_delivered = site.required.iter().all(|&(item, req)| {
                            let del: u32 = site
                                .delivered
                                .iter()
                                .filter(|s| s.item() == item)
                                .map(|s| s.amount())
                                .sum();
                            del >= req
                        });
                        entities.slot_of(site_id).is_some()
                            && all_delivered
                            && site.work_done_ticks < site.work_total_ticks
                    } else {
                        false
                    }
                }
                ContractKind::HaulToProduction { building_id, item, .. } => {
                    if let Some(slot) = entities.slot_of(building_id) {
                        if entities.lifecycles[slot] != EntityLifecycle::Active {
                            false
                        } else if let Some(prod) = economy.production.get(&building_id) {
                            prod.active_recipe
                                .and_then(|rid| registry.recipe(rid))
                                .is_some_and(|rec| {
                                    let req: u32 = rec
                                        .inputs
                                        .iter()
                                        .filter(|(k, _)| *k == item)
                                        .map(|(_, q)| *q)
                                        .sum();
                                    let have: u32 = prod
                                        .input_buffer
                                        .iter()
                                        .filter(|s| s.item() == item)
                                        .map(|s| s.amount())
                                        .sum();
                                    req > have
                                })
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                }
                ContractKind::OperateProduction { building_id } => {
                    if let Some(slot) = entities.slot_of(building_id) {
                        if entities.lifecycles[slot] != EntityLifecycle::Active {
                            false
                        } else if let Some(prod) = economy.production.get(&building_id) {
                            prod.active_recipe
                                .and_then(|rid| registry.recipe(rid))
                                .is_some_and(|rec| {
                                    let arch = registry.archetype(entities.archetype_ids[slot]);
                                    let is_farm = arch
                                        .and_then(|a| a.production_spec.as_ref())
                                        .is_some_and(|p| p.is_farm_crop);
                                    if is_farm {
                                        // Farms grow autonomously once planted.
                                        false
                                    } else {
                                        let has_inputs = rec.inputs.iter().all(|&(item, req)| {
                                            let have: u32 = prod
                                                .input_buffer
                                                .iter()
                                                .filter(|s| s.item() == item)
                                                .map(|s| s.amount())
                                                .sum();
                                            have >= req
                                        });
                                        has_inputs || prod.progress_ticks > 0
                                    }
                                })
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                }
                ContractKind::ClearGroundPile { pile_id, .. } => {
                    entities.slot_of(pile_id).is_some()
                        && economy
                            .ground_piles
                            .get(&pile_id)
                            .is_some_and(|p| !p.stacks.is_empty())
                }
                ContractKind::HarvestTarget { node_id } => {
                    entities
                        .slot_of(node_id)
                        .is_some_and(|s| entities.lifecycles[s] == EntityLifecycle::Active)
                        && economy
                            .deposit_ecology
                            .get(&node_id)
                            .is_some_and(|d| !d.remaining_yields.is_empty())
                }
            };
            if !valid {
                to_remove.push(cid);
            }
        }
        for cid in to_remove {
            self.entries.remove(&cid);
        }

        // Index existing contracts in O(C) so steps 2-4 do O(1) lookups instead of O(C) scans.
        let mut haul_constr_idx: std::collections::HashMap<(SimEntityId, ItemKind), ContractId> =
            std::collections::HashMap::with_capacity(self.entries.len());
        let mut build_idx: std::collections::HashSet<SimEntityId> =
            std::collections::HashSet::new();
        let mut haul_prod_idx: std::collections::HashMap<(SimEntityId, ItemKind), ContractId> =
            std::collections::HashMap::new();
        let mut operate_prod_idx: std::collections::HashSet<SimEntityId> =
            std::collections::HashSet::new();
        let mut clear_pile_idx: std::collections::HashSet<SimEntityId> =
            std::collections::HashSet::new();
        for (&cid, e) in &self.entries {
            match e.kind {
                ContractKind::HaulToConstruction { site_id, item, .. } => {
                    haul_constr_idx.entry((site_id, item)).or_insert(cid);
                }
                ContractKind::BuildStructure { site_id } => {
                    build_idx.insert(site_id);
                }
                ContractKind::HaulToProduction {
                    building_id, item, ..
                } => {
                    haul_prod_idx.entry((building_id, item)).or_insert(cid);
                }
                ContractKind::OperateProduction { building_id } => {
                    operate_prod_idx.insert(building_id);
                }
                ContractKind::ClearGroundPile { pile_id, .. } => {
                    clear_pile_idx.insert(pile_id);
                }
                ContractKind::HarvestTarget { .. } => {}
            }
        }

        // 2. Ensure ConstructionSite contracts.
        for (&site_id, site) in &economy.construction_sites {
            let Some(slot) = entities.slot_of(site_id) else {
                continue;
            };
            let pos = entities.positions[slot];
            let faction = entities.factions[slot];
            let prio = if site.prioritized { 200 } else { 120 };

            let mut all_delivered = true;
            for &(item, req_qty) in &site.required {
                let del: u32 = site
                    .delivered
                    .iter()
                    .filter(|s| s.item() == item)
                    .map(|s| s.amount())
                    .sum();
                let missing = req_qty.saturating_sub(del);
                if missing > 0 {
                    all_delivered = false;
                    if let Some(&cid) = haul_constr_idx.get(&(site_id, item)) {
                        if let Some(e) = self.entries.get_mut(&cid) {
                            if e.claimed_by.is_none() {
                                e.kind = ContractKind::HaulToConstruction {
                                    site_id,
                                    item,
                                    qty_needed: missing,
                                };
                            }
                            e.priority = prio;
                        }
                    } else {
                        self.insert(
                            faction,
                            ContractKind::HaulToConstruction {
                                site_id,
                                item,
                                qty_needed: missing,
                            },
                            pos,
                            prio,
                            None,
                            tick,
                        );
                    }
                }
            }

            if all_delivered && site.work_done_ticks < site.work_total_ticks {
                if !build_idx.contains(&site_id) {
                    self.insert(
                        faction,
                        ContractKind::BuildStructure { site_id },
                        pos,
                        prio.saturating_add(10),
                        None,
                        tick,
                    );
                }
            }
        }

        // 3. Ensure ProductionTable contracts.
        for (&building_id, prod) in &economy.production {
            let Some(slot) = entities.slot_of(building_id) else {
                continue;
            };
            if entities.lifecycles[slot] != EntityLifecycle::Active {
                continue;
            }
            let Some(rid) = prod.active_recipe else {
                continue;
            };
            let Some(rec) = registry.recipe(rid) else {
                continue;
            };
            let pos = entities.positions[slot];
            let faction = entities.factions[slot];

            let mut has_all_inputs = true;
            for &(item, req_qty) in &rec.inputs {
                let have: u32 = prod
                    .input_buffer
                    .iter()
                    .filter(|s| s.item() == item)
                    .map(|s| s.amount())
                    .sum();
                let missing = req_qty.saturating_sub(have);
                if missing > 0 {
                    has_all_inputs = false;
                    if let Some(&cid) = haul_prod_idx.get(&(building_id, item)) {
                        if let Some(e) = self.entries.get_mut(&cid) {
                            if e.claimed_by.is_none() {
                                e.kind = ContractKind::HaulToProduction {
                                    building_id,
                                    item,
                                    qty_needed: missing,
                                };
                            }
                        }
                    } else {
                        self.insert(
                            faction,
                            ContractKind::HaulToProduction {
                                building_id,
                                item,
                                qty_needed: missing,
                            },
                            pos,
                            100,
                            None,
                            tick,
                        );
                    }
                }
            }

            let is_farm = registry
                .archetype(entities.archetype_ids[slot])
                .and_then(|a| a.production_spec.as_ref())
                .is_some_and(|p| p.is_farm_crop);

            if !is_farm && (has_all_inputs || prod.progress_ticks > 0) {
                if !operate_prod_idx.contains(&building_id) {
                    self.insert(
                        faction,
                        ContractKind::OperateProduction { building_id },
                        pos,
                        105,
                        None,
                        tick,
                    );
                }
            }
        }

        // 4. Ensure ClearGroundPile contracts when at least one active public stockpile exists.
        let has_stockpile = (0..entities.capacity_len()).any(|i| {
            entities.alive[i]
                && entities.lifecycles[i] == EntityLifecycle::Active
                && registry
                    .archetype(entities.archetype_ids[i])
                    .and_then(|a| a.storage_spec.as_ref())
                    .is_some_and(|s| s.is_public_stockpile)
        });
        if has_stockpile {
            for (&pile_id, pile) in &economy.ground_piles {
                let Some(first_stack) = pile.stacks.first() else {
                    continue;
                };
                let Some(slot) = entities.slot_of(pile_id) else {
                    continue;
                };
                if !clear_pile_idx.contains(&pile_id) {
                    self.insert(
                        FactionId(0),
                        ContractKind::ClearGroundPile {
                            pile_id,
                            item: first_stack.item(),
                        },
                        entities.positions[slot],
                        70,
                        None,
                        tick,
                    );
                }
            }
        }
    }

    pub fn hash_into(&self, mut mix: impl FnMut(&[u8])) {
        mix(&self.next_id.to_le_bytes());
        mix(&(self.entries.len() as u32).to_le_bytes());
        for (&id, entry) in &self.entries {
            mix(&id.0.to_le_bytes());
            mix(&entry.faction.0.to_le_bytes());
            match entry.kind {
                ContractKind::HaulToConstruction {
                    site_id,
                    item,
                    qty_needed,
                } => {
                    mix(&[0]);
                    mix(&site_id.index.to_le_bytes());
                    mix(&site_id.generation.to_le_bytes());
                    mix(&item.as_u16().to_le_bytes());
                    mix(&qty_needed.to_le_bytes());
                }
                ContractKind::BuildStructure { site_id } => {
                    mix(&[1]);
                    mix(&site_id.index.to_le_bytes());
                    mix(&site_id.generation.to_le_bytes());
                }
                ContractKind::HaulToProduction {
                    building_id,
                    item,
                    qty_needed,
                } => {
                    mix(&[2]);
                    mix(&building_id.index.to_le_bytes());
                    mix(&building_id.generation.to_le_bytes());
                    mix(&item.as_u16().to_le_bytes());
                    mix(&qty_needed.to_le_bytes());
                }
                ContractKind::OperateProduction { building_id } => {
                    mix(&[3]);
                    mix(&building_id.index.to_le_bytes());
                    mix(&building_id.generation.to_le_bytes());
                }
                ContractKind::ClearGroundPile { pile_id, item } => {
                    mix(&[4]);
                    mix(&pile_id.index.to_le_bytes());
                    mix(&pile_id.generation.to_le_bytes());
                    mix(&item.as_u16().to_le_bytes());
                }
                ContractKind::HarvestTarget { node_id } => {
                    mix(&[5]);
                    mix(&node_id.index.to_le_bytes());
                    mix(&node_id.generation.to_le_bytes());
                }
            }
            mix(&entry.target_pos.x.to_le_bytes());
            mix(&entry.target_pos.y.to_le_bytes());
            mix(&entry.target_pos.z.to_le_bytes());
            mix(&[entry.priority]);
            match entry.claimed_by {
                None => mix(&[0]),
                Some(wid) => {
                    mix(&[1]);
                    mix(&wid.index.to_le_bytes());
                    mix(&wid.generation.to_le_bytes());
                }
            }
            match entry.source_entity {
                None => mix(&[0]),
                Some(sid) => {
                    mix(&[1]);
                    mix(&sid.index.to_le_bytes());
                    mix(&sid.generation.to_le_bytes());
                }
            }
            mix(&entry.reserved_qty.to_le_bytes());
            mix(&entry.created_tick.to_le_bytes());
        }
    }
}
