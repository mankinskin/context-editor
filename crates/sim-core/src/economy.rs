//! Conserved physical economy (`ItemStack`, `MassLedger`, and sparse `BTreeMap` side-tables) (`P1.1`).
//!
//! All item quantity creation, transfer, recipe transformation, construction delivery/sinking,
//! repair, and decay route through [`EconomyState`] so that [`EconomyState::verify_mass_conservation`]
//! holds at every tick:
//! `seeded_initial + harvested_from_world + produced_by_recipes == live_holdings + consumed_by_recipes + sunk_into_structures + consumed_by_repairs + decayed_or_destroyed`.

use std::collections::BTreeMap;
use std::fmt;

use serde::{
    Deserialize,
    Serialize,
};
use world_geo::SectorId;

use crate::archetype::{
    ArchetypeRegistry,
    ItemKind,
    RecipeId,
};
use crate::command::{
    ArchetypeId,
    FactionId,
};
use crate::entity::SimEntityId;

/// Conserved physical item stack with private `amount` to prevent unledgered minting/destruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ItemStack {
    item: ItemKind,
    amount: u32,
    durability: Option<u16>,
}

impl ItemStack {
    #[inline]
    pub fn item(&self) -> ItemKind {
        self.item
    }

    #[inline]
    pub fn amount(&self) -> u32 {
        self.amount
    }

    #[inline]
    pub fn durability(&self) -> Option<u16> {
        self.durability
    }

    #[inline]
    pub fn is_broken_tool(&self) -> bool {
        self.durability == Some(0)
    }

    #[inline]
    pub(crate) fn new_internal(item: ItemKind, amount: u32, durability: Option<u16>) -> Self {
        Self {
            item,
            amount,
            durability,
        }
    }

    #[inline]
    pub(crate) fn add_amount(&mut self, delta: u32) {
        self.amount = self.amount.saturating_add(delta);
    }

    #[inline]
    pub(crate) fn sub_amount(&mut self, delta: u32) -> u32 {
        let taken = self.amount.min(delta);
        self.amount -= taken;
        taken
    }

    #[inline]
    pub(crate) fn set_durability(&mut self, dur: Option<u16>) {
        self.durability = dur;
    }
}

/// Per-`ItemKind` integer conservation counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemLedgerCounts {
    pub seeded_initial: u64,
    pub harvested_from_world: u64,
    pub produced_by_recipes: u64,
    pub consumed_by_recipes: u64,
    pub sunk_into_structures: u64,
    pub consumed_by_repairs: u64,
    pub decayed_or_destroyed: u64,
}

impl ItemLedgerCounts {
    #[inline]
    pub const fn total_sources(&self) -> u64 {
        self.seeded_initial
            + self.harvested_from_world
            + self.produced_by_recipes
    }

    #[inline]
    pub const fn total_sinks(&self) -> u64 {
        self.consumed_by_recipes
            + self.sunk_into_structures
            + self.consumed_by_repairs
            + self.decayed_or_destroyed
    }
}

/// Global deterministic ledger of all minted and sunk physical items.
pub type MassLedger = BTreeMap<ItemKind, ItemLedgerCounts>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MassConservationError {
    pub item: ItemKind,
    pub total_sources: u64,
    pub live_holdings: u64,
    pub total_sinks: u64,
    pub counts: ItemLedgerCounts,
}

impl fmt::Display for MassConservationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "mass conservation violated for {:?}: sources={} != live({}) + sinks({})",
            self.item, self.total_sources, self.live_holdings, self.total_sinks
        )
    }
}

impl std::error::Error for MassConservationError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EconomyError {
    UnknownItem(ItemKind),
    UnknownRecipe(RecipeId),
    StorageNotFound(SimEntityId),
    StorageFull { entity: SimEntityId, item: ItemKind },
    InsufficientItems { item: ItemKind, needed: u32, available: u32 },
    EquipmentNotFound(SimEntityId),
    NoToolEquipped(SimEntityId),
    ToolNotRepairable(ItemKind),
    ConstructionSiteNotFound(SimEntityId),
    GroundPileNotFound(SimEntityId),
    DepositNotFound(SimEntityId),
    ZeroAmount,
}

impl fmt::Display for EconomyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for EconomyError {}

/// Inventory component stored in `StorageTable`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    pub slots: Vec<ItemStack>,
    pub max_slots: u8,
    pub max_mass: u32,
    pub reserved_out: BTreeMap<ItemKind, u32>,
    pub reserved_in_mass: u32,
}

impl Inventory {
    pub fn new(max_slots: u8, max_mass: u32) -> Self {
        Self {
            slots: Vec::new(),
            max_slots,
            max_mass,
            reserved_out: BTreeMap::new(),
            reserved_in_mass: 0,
        }
    }

    pub fn current_mass(&self, registry: &ArchetypeRegistry) -> u32 {
        self.slots
            .iter()
            .map(|s| {
                let unit_mass = registry.item(s.item()).map_or(1, |d| d.unit_mass as u32);
                unit_mass.saturating_mul(s.amount())
            })
            .sum()
    }

    pub fn count_of(&self, item: ItemKind) -> u32 {
        self.slots
            .iter()
            .filter(|s| s.item() == item)
            .map(|s| s.amount())
            .sum()
    }

    pub fn available_to_take(&self, item: ItemKind) -> u32 {
        let total = self.count_of(item);
        let reserved = self.reserved_out.get(&item).copied().unwrap_or(0);
        total.saturating_sub(reserved)
    }

    pub(crate) fn insert_stack(
        &mut self,
        registry: &ArchetypeRegistry,
        entity_id: SimEntityId,
        mut stack: ItemStack,
    ) -> Result<(), EconomyError> {
        if stack.amount() == 0 {
            return Ok(());
        }
        let def = registry
            .item(stack.item())
            .ok_or(EconomyError::UnknownItem(stack.item()))?;
        let added_mass = (def.unit_mass as u32).saturating_mul(stack.amount());
        if self.current_mass(registry).saturating_add(added_mass) > self.max_mass {
            return Err(EconomyError::StorageFull {
                entity: entity_id,
                item: stack.item(),
            });
        }

        // Merge into existing stacks if stackable (tools have max_stack == 1 and durability).
        if stack.durability().is_none() && def.max_stack > 1 {
            let max_stack = def.max_stack as u32;
            for existing in &mut self.slots {
                if existing.item() == stack.item() && existing.durability().is_none() {
                    let room = max_stack.saturating_sub(existing.amount());
                    if room > 0 {
                        let add = room.min(stack.amount());
                        existing.add_amount(add);
                        stack.sub_amount(add);
                        if stack.amount() == 0 {
                            return Ok(());
                        }
                    }
                }
            }
        }

        // Need new slot(s).
        let max_stack = (def.max_stack as u32).max(1);
        while stack.amount() > 0 {
            if self.slots.len() >= self.max_slots as usize {
                return Err(EconomyError::StorageFull {
                    entity: entity_id,
                    item: stack.item(),
                });
            }
            let take = stack.amount().min(max_stack);
            let piece = ItemStack::new_internal(stack.item(), take, stack.durability());
            stack.sub_amount(take);
            self.slots.push(piece);
        }
        Ok(())
    }

    pub(crate) fn remove_amount(&mut self, item: ItemKind, amount: u32) -> Result<Vec<ItemStack>, EconomyError> {
        if amount == 0 {
            return Ok(Vec::new());
        }
        let avail = self.count_of(item);
        if avail < amount {
            return Err(EconomyError::InsufficientItems {
                item,
                needed: amount,
                available: avail,
            });
        }
        let mut remaining = amount;
        let mut removed = Vec::new();
        for slot in &mut self.slots {
            if slot.item() == item && remaining > 0 {
                let taken = slot.sub_amount(remaining);
                if taken > 0 {
                    removed.push(ItemStack::new_internal(item, taken, slot.durability()));
                    remaining -= taken;
                }
            }
        }
        self.slots.retain(|s| s.amount() > 0);
        Ok(removed)
    }
}

/// Tool & hitching equipment slots stored in `EquipmentTable`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipmentSlots {
    pub equipped_tool: Option<ItemStack>,
    pub hitched_cart: Option<SimEntityId>,
    pub hitch_owner: Option<SimEntityId>,
}

/// Active production state stored in `ProductionTable`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductionState {
    pub active_recipe: Option<RecipeId>,
    pub input_buffer: Vec<ItemStack>,
    pub output_buffer: Vec<ItemStack>,
    pub progress_ticks: u32,
    pub assigned_workers: Vec<SimEntityId>,
    pub craft_quota: Option<u32>,
}

/// Construction site state stored in `ConstructionSiteTable`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstructionSiteState {
    pub target_archetype: ArchetypeId,
    pub required: Vec<(ItemKind, u32)>,
    pub delivered: Vec<ItemStack>,
    pub reserved_incoming: BTreeMap<ItemKind, u32>,
    pub work_done_ticks: u32,
    pub work_total_ticks: u32,
    pub pad_flattened: bool,
    pub prioritized: bool,
}

/// Physical ground pile state stored in `GroundPileTable`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundPileState {
    pub stacks: Vec<ItemStack>,
    pub dragged_by: Option<SimEntityId>,
    pub decay_ticks_remaining: Option<u32>,
}

/// Ecological & harvestable deposit state stored in `DepositEcologyTable`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepositEcologyState {
    pub remaining_yields: Vec<(ItemKind, u32)>,
    pub growth_accum_units: u32,
    pub fruit_regrow_ticks: u32,
}

/// Aggregated per-sector summary stored in `SectorSummaryTable`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectorSummary {
    pub structure_count: u16,
    pub worker_count: u16,
    pub flora_count: u16,
    pub local_stock_totals: BTreeMap<ItemKind, u32>,
}

/// Faction-level direct squad / retinue cap state stored in `FactionInfluenceTable`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactionInfluenceState {
    pub retinue_cap: u16,
    pub direct_squad_members: Vec<SimEntityId>,
}

impl Default for FactionInfluenceState {
    fn default() -> Self {
        Self {
            retinue_cap: 5,
            direct_squad_members: Vec::new(),
        }
    }
}

pub type StorageTable = BTreeMap<SimEntityId, Inventory>;
pub type EquipmentTable = BTreeMap<SimEntityId, EquipmentSlots>;
pub type ProductionTable = BTreeMap<SimEntityId, ProductionState>;
pub type ConstructionSiteTable = BTreeMap<SimEntityId, ConstructionSiteState>;
pub type GroundPileTable = BTreeMap<SimEntityId, GroundPileState>;
pub type DepositEcologyTable = BTreeMap<SimEntityId, DepositEcologyState>;
pub type SectorSummaryTable = BTreeMap<SectorId, SectorSummary>;
pub type FactionInfluenceTable = BTreeMap<FactionId, FactionInfluenceState>;

/// Complete conserved physical economy and sparse deterministic side-tables on [`crate::SimWorld`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomyState {
    pub ledger: MassLedger,
    pub storage: StorageTable,
    pub equipment: EquipmentTable,
    pub production: ProductionTable,
    pub construction_sites: ConstructionSiteTable,
    pub ground_piles: GroundPileTable,
    pub deposit_ecology: DepositEcologyTable,
    pub sector_summaries: SectorSummaryTable,
    pub faction_influence: FactionInfluenceTable,
}

impl EconomyState {
    /// Seed initial items directly into an entity's [`Inventory`] (recorded under `seeded_initial`).
    pub fn seed_item_into_storage(
        &mut self,
        registry: &ArchetypeRegistry,
        entity_id: SimEntityId,
        item: ItemKind,
        amount: u32,
    ) -> Result<(), EconomyError> {
        if amount == 0 {
            return Err(EconomyError::ZeroAmount);
        }
        let def = registry.item(item).ok_or(EconomyError::UnknownItem(item))?;
        let inv = self
            .storage
            .get_mut(&entity_id)
            .ok_or(EconomyError::StorageNotFound(entity_id))?;
        let stack = ItemStack::new_internal(item, amount, def.max_durability);
        inv.insert_stack(registry, entity_id, stack)?;
        self.ledger.entry(item).or_default().seeded_initial += amount as u64;
        Ok(())
    }

    /// Seed an initial tool directly into an entity's [`EquipmentSlots`] (`seeded_initial`).
    pub fn seed_tool_into_equipment(
        &mut self,
        registry: &ArchetypeRegistry,
        entity_id: SimEntityId,
        tool: ItemKind,
    ) -> Result<(), EconomyError> {
        let def = registry.item(tool).ok_or(EconomyError::UnknownItem(tool))?;
        let equip = self.equipment.entry(entity_id).or_default();
        if let Some(prev) = equip.equipped_tool.take() {
            // Move previous tool into storage if available, otherwise return it to equipped and error.
            if let Some(inv) = self.storage.get_mut(&entity_id) {
                if inv.insert_stack(registry, entity_id, prev).is_err() {
                    equip.equipped_tool = Some(prev);
                    return Err(EconomyError::StorageFull {
                        entity: entity_id,
                        item: prev.item(),
                    });
                }
            } else {
                equip.equipped_tool = Some(prev);
                return Err(EconomyError::StorageNotFound(entity_id));
            }
        }
        equip.equipped_tool = Some(ItemStack::new_internal(tool, 1, def.max_durability));
        self.ledger.entry(tool).or_default().seeded_initial += 1;
        Ok(())
    }

    /// Harvest `amount` of `item` from a `DepositEcologyTable` entry, minting into `harvested_from_world`
    /// and placing into `target_storage` (or `fallback_pile_id` if storage is full/absent).
    pub fn harvest_from_deposit(
        &mut self,
        registry: &ArchetypeRegistry,
        deposit_id: SimEntityId,
        item: ItemKind,
        amount: u32,
        target_storage: Option<SimEntityId>,
        fallback_pile_id: Option<SimEntityId>,
    ) -> Result<u32, EconomyError> {
        if amount == 0 {
            return Ok(0);
        }
        let def = registry.item(item).ok_or(EconomyError::UnknownItem(item))?;
        let dep = self
            .deposit_ecology
            .get_mut(&deposit_id)
            .ok_or(EconomyError::DepositNotFound(deposit_id))?;

        let mut available = 0u32;
        for (k, rem) in &mut dep.remaining_yields {
            if *k == item {
                available = *rem;
                break;
            }
        }
        let harvested = available.min(amount);
        if harvested == 0 {
            return Ok(0);
        }
        for (k, rem) in &mut dep.remaining_yields {
            if *k == item {
                *rem -= harvested;
                break;
            }
        }
        dep.remaining_yields.retain(|(_, rem)| *rem > 0);

        let stack = ItemStack::new_internal(item, harvested, def.max_durability);
        let mut placed = false;
        if let Some(sid) = target_storage {
            if let Some(inv) = self.storage.get_mut(&sid) {
                if inv.insert_stack(registry, sid, stack).is_ok() {
                    placed = true;
                }
            }
        }
        if !placed {
            if let Some(pid) = fallback_pile_id {
                let pile = self.ground_piles.entry(pid).or_default();
                push_merged_stack(&mut pile.stacks, stack);
                placed = true;
            }
        }
        if !placed {
            // Roll back deposit yield if nowhere to place physical stack.
            if let Some(dep) = self.deposit_ecology.get_mut(&deposit_id) {
                if let Some((_, rem)) = dep.remaining_yields.iter_mut().find(|(k, _)| *k == item) {
                    *rem += harvested;
                } else {
                    dep.remaining_yields.push((item, harvested));
                }
            }
            return Err(EconomyError::GroundPileNotFound(deposit_id));
        }

        self.ledger.entry(item).or_default().harvested_from_world += harvested as u64;
        Ok(harvested)
    }

    /// Transfer `amount` of `item` between two `StorageTable` inventories without altering the ledger.
    pub fn transfer_storage_to_storage(
        &mut self,
        registry: &ArchetypeRegistry,
        from_id: SimEntityId,
        to_id: SimEntityId,
        item: ItemKind,
        amount: u32,
    ) -> Result<(), EconomyError> {
        if amount == 0 {
            return Ok(());
        }
        if !self.storage.contains_key(&from_id) {
            return Err(EconomyError::StorageNotFound(from_id));
        }
        if !self.storage.contains_key(&to_id) {
            return Err(EconomyError::StorageNotFound(to_id));
        }
        let removed = self
            .storage
            .get_mut(&from_id)
            .ok_or(EconomyError::StorageNotFound(from_id))?
            .remove_amount(item, amount)?;

        for (idx, stack) in removed.iter().enumerate() {
            if let Err(e) = self
                .storage
                .get_mut(&to_id)
                .ok_or(EconomyError::StorageNotFound(to_id))?
                .insert_stack(registry, to_id, *stack)
            {
                // Roll back already-inserted stacks and restore to `from_id`.
                for rollback in &removed[..idx] {
                    let _ = self
                        .storage
                        .get_mut(&to_id)
                        .and_then(|inv| inv.remove_amount(rollback.item(), rollback.amount()).ok());
                }
                if let Some(from_inv) = self.storage.get_mut(&from_id) {
                    for restore in removed {
                        let _ = from_inv.insert_stack(registry, from_id, restore);
                    }
                }
                return Err(e);
            }
        }
        Ok(())
    }

    /// Deliver `amount` of `item` from `from_id` storage into `site_id` construction site.
    pub fn deliver_to_construction(
        &mut self,
        from_id: SimEntityId,
        site_id: SimEntityId,
        item: ItemKind,
        amount: u32,
    ) -> Result<(), EconomyError> {
        if amount == 0 {
            return Ok(());
        }
        if !self.construction_sites.contains_key(&site_id) {
            return Err(EconomyError::ConstructionSiteNotFound(site_id));
        }
        let removed = self
            .storage
            .get_mut(&from_id)
            .ok_or(EconomyError::StorageNotFound(from_id))?
            .remove_amount(item, amount)?;
        let site = self
            .construction_sites
            .get_mut(&site_id)
            .ok_or(EconomyError::ConstructionSiteNotFound(site_id))?;
        for stack in removed {
            push_merged_stack(&mut site.delivered, stack);
        }
        Ok(())
    }

    /// Complete a construction site, sinking all `delivered` items into `sunk_into_structures`.
    pub fn complete_construction_sink(
        &mut self,
        site_id: SimEntityId,
    ) -> Result<Vec<ItemStack>, EconomyError> {
        let site = self
            .construction_sites
            .remove(&site_id)
            .ok_or(EconomyError::ConstructionSiteNotFound(site_id))?;
        for stack in &site.delivered {
            self.ledger
                .entry(stack.item())
                .or_default()
                .sunk_into_structures += stack.amount() as u64;
        }
        Ok(site.delivered)
    }

    /// Cancel a construction site, spilling all `delivered` items into `pile_id` (`GroundPileTable`).
    pub fn cancel_construction_spill(
        &mut self,
        site_id: SimEntityId,
        pile_id: SimEntityId,
    ) -> Result<(), EconomyError> {
        let site = self
            .construction_sites
            .remove(&site_id)
            .ok_or(EconomyError::ConstructionSiteNotFound(site_id))?;
        if !site.delivered.is_empty() {
            let pile = self.ground_piles.entry(pile_id).or_default();
            for stack in site.delivered {
                push_merged_stack(&mut pile.stacks, stack);
            }
        }
        Ok(())
    }

    /// Execute a recipe once: consumes `inputs` from `source_stacks` (`consumed_by_recipes`)
    /// and mints `outputs` into `output_stacks` (`produced_by_recipes`).
    pub fn execute_recipe(
        &mut self,
        registry: &ArchetypeRegistry,
        recipe_id: RecipeId,
        source_stacks: &mut Vec<ItemStack>,
        output_stacks: &mut Vec<ItemStack>,
    ) -> Result<(), EconomyError> {
        let recipe = registry
            .recipe(recipe_id)
            .ok_or(EconomyError::UnknownRecipe(recipe_id))?;

        // Verify all inputs are present first.
        for &(item, needed) in &recipe.inputs {
            let avail: u32 = source_stacks
                .iter()
                .filter(|s| s.item() == item)
                .map(|s| s.amount())
                .sum();
            if avail < needed {
                return Err(EconomyError::InsufficientItems {
                    item,
                    needed,
                    available: avail,
                });
            }
        }

        // Consume inputs.
        for &(item, mut remaining) in &recipe.inputs {
            for stack in source_stacks.iter_mut() {
                if stack.item() == item && remaining > 0 {
                    let taken = stack.sub_amount(remaining);
                    remaining -= taken;
                }
            }
            self.ledger
                .entry(item)
                .or_default()
                .consumed_by_recipes += recipe
                .inputs
                .iter()
                .filter(|(k, _)| *k == item)
                .map(|(_, a)| *a as u64)
                .sum::<u64>();
        }
        source_stacks.retain(|s| s.amount() > 0);

        // Mint outputs.
        for &(item, amount) in &recipe.outputs {
            let def = registry.item(item).ok_or(EconomyError::UnknownItem(item))?;
            if def.max_durability.is_some() {
                for _ in 0..amount {
                    output_stacks.push(ItemStack::new_internal(item, 1, def.max_durability));
                }
            } else {
                push_merged_stack(
                    output_stacks,
                    ItemStack::new_internal(item, amount, None),
                );
            }
            self.ledger
                .entry(item)
                .or_default()
                .produced_by_recipes += amount as u64;
        }
        Ok(())
    }

    /// Apply wear to an entity's equipped tool, clamping at `0` (`Broken`) and never deleting it.
    pub fn apply_tool_wear(&mut self, unit_id: SimEntityId, wear: u16) -> Option<u16> {
        let equip = self.equipment.get_mut(&unit_id)?;
        let tool = equip.equipped_tool.as_mut()?;
        let cur = tool.durability()?;
        let next = cur.saturating_sub(wear);
        tool.set_durability(Some(next));
        Some(next)
    }

    /// Repair an entity's equipped tool to full durability (`25%` repair rule: `1 RawStone` or `1 MetalIngot`).
    pub fn repair_equipped_tool(
        &mut self,
        registry: &ArchetypeRegistry,
        unit_id: SimEntityId,
        material_storage_id: SimEntityId,
    ) -> Result<(), EconomyError> {
        let equip = self
            .equipment
            .get(&unit_id)
            .ok_or(EconomyError::EquipmentNotFound(unit_id))?;
        let tool = equip
            .equipped_tool
            .ok_or(EconomyError::NoToolEquipped(unit_id))?;
        let def = registry
            .item(tool.item())
            .ok_or(EconomyError::UnknownItem(tool.item()))?;
        let (mat_kind, mat_amount) = def
            .repair_cost
            .ok_or(EconomyError::ToolNotRepairable(tool.item()))?;
        let max_dur = def
            .max_durability
            .ok_or(EconomyError::ToolNotRepairable(tool.item()))?;

        let inv = self
            .storage
            .get_mut(&material_storage_id)
            .ok_or(EconomyError::StorageNotFound(material_storage_id))?;
        inv.remove_amount(mat_kind, mat_amount)?;
        self.ledger
            .entry(mat_kind)
            .or_default()
            .consumed_by_repairs += mat_amount as u64;

        if let Some(tool_mut) = self
            .equipment
            .get_mut(&unit_id)
            .and_then(|e| e.equipped_tool.as_mut())
        {
            tool_mut.set_durability(Some(max_dur));
        }
        Ok(())
    }

    /// Decay/destroy an entire `GroundPileTable` entry, recording all items under `decayed_or_destroyed`.
    pub fn decay_ground_pile(&mut self, pile_id: SimEntityId) -> Result<(), EconomyError> {
        let pile = self
            .ground_piles
            .remove(&pile_id)
            .ok_or(EconomyError::GroundPileNotFound(pile_id))?;
        for stack in pile.stacks {
            self.ledger
                .entry(stack.item())
                .or_default()
                .decayed_or_destroyed += stack.amount() as u64;
        }
        Ok(())
    }

    /// Transfer up to `max_amount` of `item` from a `GroundPileTable` entry into `to_id` storage.
    /// Returns the actual quantity transferred.
    pub fn transfer_pile_to_storage(
        &mut self,
        registry: &ArchetypeRegistry,
        pile_id: SimEntityId,
        to_id: SimEntityId,
        item: ItemKind,
        max_amount: u32,
    ) -> u32 {
        if max_amount == 0 {
            return 0;
        }
        let Some(def) = registry.item(item) else {
            return 0;
        };
        let Some(to_inv) = self.storage.get(&to_id) else {
            return 0;
        };
        let free_mass = to_inv.max_mass.saturating_sub(to_inv.current_mass(registry));
        let unit_mass = (def.unit_mass as u32).max(1);
        let max_by_mass = free_mass / unit_mass;
        let cap = max_amount.min(max_by_mass);
        if cap == 0 {
            return 0;
        }

        let Some(pile) = self.ground_piles.get_mut(&pile_id) else {
            return 0;
        };
        let mut taken_total = 0u32;
        let mut taken_stacks = Vec::new();
        for stack in &mut pile.stacks {
            if stack.item() == item && taken_total < cap {
                let want = cap - taken_total;
                let taken = stack.sub_amount(want);
                if taken > 0 {
                    taken_stacks.push(ItemStack::new_internal(item, taken, stack.durability()));
                    taken_total += taken;
                }
            }
        }
        pile.stacks.retain(|s| s.amount() > 0);
        if taken_total == 0 {
            return 0;
        }

        let Some(to_inv) = self.storage.get_mut(&to_id) else {
            return 0;
        };
        let mut actually_stored = 0u32;
        let mut rejected = Vec::new();
        for st in taken_stacks {
            let amt = st.amount();
            if to_inv.insert_stack(registry, to_id, st).is_ok() {
                actually_stored += amt;
            } else {
                rejected.push(st);
            }
        }
        if !rejected.is_empty() {
            if let Some(pile) = self.ground_piles.get_mut(&pile_id) {
                for st in rejected {
                    push_merged_stack(&mut pile.stacks, st);
                }
            }
        }
        actually_stored
    }

    /// Drop the last stack from `from_id`'s storage into `pile_id` (`GroundPileTable`).
    pub fn drop_last_stack_to_pile(
        &mut self,
        from_id: SimEntityId,
        pile_id: SimEntityId,
    ) -> Option<ItemStack> {
        let inv = self.storage.get_mut(&from_id)?;
        let stack = inv.slots.pop()?;
        let pile = self.ground_piles.entry(pile_id).or_default();
        push_merged_stack(&mut pile.stacks, stack);
        Some(stack)
    }

    /// Deliver `amount` of `item` from `from_id` storage into `building_id`'s `ProductionState::input_buffer`.
    pub fn deliver_to_production_input(
        &mut self,
        from_id: SimEntityId,
        building_id: SimEntityId,
        item: ItemKind,
        amount: u32,
    ) -> Result<(), EconomyError> {
        if amount == 0 {
            return Ok(());
        }
        if !self.production.contains_key(&building_id) {
            return Err(EconomyError::StorageNotFound(building_id));
        }
        let removed = self
            .storage
            .get_mut(&from_id)
            .ok_or(EconomyError::StorageNotFound(from_id))?
            .remove_amount(item, amount)?;
        let prod = self
            .production
            .get_mut(&building_id)
            .ok_or(EconomyError::StorageNotFound(building_id))?;
        for stack in removed {
            push_merged_stack(&mut prod.input_buffer, stack);
        }
        Ok(())
    }

    /// Move all items from `building_id`'s `ProductionState::output_buffer` into `to_id` storage.
    pub fn transfer_production_output_to_storage(
        &mut self,
        registry: &ArchetypeRegistry,
        building_id: SimEntityId,
        to_id: SimEntityId,
    ) -> u32 {
        let Some(prod) = self.production.get_mut(&building_id) else {
            return 0;
        };
        if prod.output_buffer.is_empty() {
            return 0;
        }
        let outputs = std::mem::take(&mut prod.output_buffer);
        let mut moved = 0u32;
        let mut remaining = Vec::new();
        for st in outputs {
            let amt = st.amount();
            if let Some(inv) = self.storage.get_mut(&to_id) {
                if inv.insert_stack(registry, to_id, st).is_ok() {
                    moved += amt;
                    continue;
                }
            }
            remaining.push(st);
        }
        if let Some(prod) = self.production.get_mut(&building_id) {
            prod.output_buffer = remaining;
        }
        moved
    }

    /// Execute a hand-craft recipe on `unit_id`, pulling inputs from `unit_id`'s inventory
    /// and any `nearby_piles` (`GroundPileTable`), auto-equipping tool outputs if `equipped_tool`
    /// is `None`, and spilling overflow to `fallback_pile_id` if needed.
    pub fn execute_hand_craft(
        &mut self,
        registry: &ArchetypeRegistry,
        unit_id: SimEntityId,
        recipe_id: RecipeId,
        nearby_piles: &[SimEntityId],
        fallback_pile_id: Option<SimEntityId>,
    ) -> Result<Vec<ItemStack>, EconomyError> {
        let recipe = registry
            .recipe(recipe_id)
            .ok_or(EconomyError::UnknownRecipe(recipe_id))?;

        // Check combined availability across unit inventory + nearby piles.
        let mut total_avail: BTreeMap<ItemKind, u32> = BTreeMap::new();
        if let Some(inv) = self.storage.get(&unit_id) {
            for s in &inv.slots {
                *total_avail.entry(s.item()).or_default() += s.amount();
            }
        }
        for &pid in nearby_piles {
            if let Some(pile) = self.ground_piles.get(&pid) {
                for s in &pile.stacks {
                    *total_avail.entry(s.item()).or_default() += s.amount();
                }
            }
        }
        for &(item, needed) in &recipe.inputs {
            let avail = total_avail.get(&item).copied().unwrap_or(0);
            if avail < needed {
                return Err(EconomyError::InsufficientItems {
                    item,
                    needed,
                    available: avail,
                });
            }
        }

        // Pull exact required inputs into a temporary source_stacks buffer.
        let mut source_stacks: Vec<ItemStack> = Vec::new();
        for &(item, mut remaining) in &recipe.inputs {
            if let Some(inv) = self.storage.get_mut(&unit_id) {
                let take_inv = inv.count_of(item).min(remaining);
                if take_inv > 0 {
                    let removed = inv.remove_amount(item, take_inv)?;
                    for st in removed {
                        push_merged_stack(&mut source_stacks, st);
                    }
                    remaining -= take_inv;
                }
            }
            for &pid in nearby_piles {
                if remaining == 0 {
                    break;
                }
                if let Some(pile) = self.ground_piles.get_mut(&pid) {
                    for s in &mut pile.stacks {
                        if s.item() == item && remaining > 0 {
                            let taken = s.sub_amount(remaining);
                            if taken > 0 {
                                push_merged_stack(
                                    &mut source_stacks,
                                    ItemStack::new_internal(item, taken, s.durability()),
                                );
                                remaining -= taken;
                            }
                        }
                    }
                    pile.stacks.retain(|s| s.amount() > 0);
                }
            }
        }

        let mut output_stacks: Vec<ItemStack> = Vec::new();
        self.execute_recipe(registry, recipe_id, &mut source_stacks, &mut output_stacks)?;

        // Place outputs: auto-equip first tool if equipped_tool is None, else storage, else fallback pile.
        let produced = output_stacks.clone();
        for st in output_stacks {
            if st.item().is_tool() {
                let equip = self.equipment.entry(unit_id).or_default();
                if equip.equipped_tool.is_none() {
                    equip.equipped_tool = Some(st);
                    continue;
                }
            }
            let stored = self
                .storage
                .get_mut(&unit_id)
                .is_some_and(|inv| inv.insert_stack(registry, unit_id, st).is_ok());
            if !stored {
                if let Some(pid) = fallback_pile_id {
                    let pile = self.ground_piles.entry(pid).or_default();
                    push_merged_stack(&mut pile.stacks, st);
                }
            }
        }
        Ok(produced)
    }

    /// Scan all live physical holdings across `storage`, `equipment`, `production`,
    /// `construction_sites`, and `ground_piles`, and verify exact integer conservation
    /// against `MassLedger`.
    pub fn verify_mass_conservation(&self) -> Result<(), MassConservationError> {
        let mut live: BTreeMap<ItemKind, u64> = BTreeMap::new();
        let mut add_stacks = |stacks: &[ItemStack]| {
            for s in stacks {
                *live.entry(s.item()).or_default() += s.amount() as u64;
            }
        };

        for inv in self.storage.values() {
            add_stacks(&inv.slots);
        }
        for equip in self.equipment.values() {
            if let Some(tool) = equip.equipped_tool {
                add_stacks(&[tool]);
            }
        }
        for prod in self.production.values() {
            add_stacks(&prod.input_buffer);
            add_stacks(&prod.output_buffer);
        }
        for site in self.construction_sites.values() {
            add_stacks(&site.delivered);
        }
        for pile in self.ground_piles.values() {
            add_stacks(&pile.stacks);
        }

        for kind in ItemKind::ALL {
            let counts = self.ledger.get(&kind).copied().unwrap_or_default();
            let live_qty = live.get(&kind).copied().unwrap_or(0);
            let sources = counts.total_sources();
            let sinks = counts.total_sinks();
            if sources != live_qty.saturating_add(sinks) {
                return Err(MassConservationError {
                    item: kind,
                    total_sources: sources,
                    live_holdings: live_qty,
                    total_sinks: sinks,
                    counts,
                });
            }
        }
        Ok(())
    }

    /// Deterministic FNV-1a mix over all sparse economy side-tables in sorted key order.
    pub fn hash_into(&self, mut mix: impl FnMut(&[u8])) {
        let mix_entity = |mix: &mut dyn FnMut(&[u8]), id: SimEntityId| {
            mix(&id.index.to_le_bytes());
            mix(&id.generation.to_le_bytes());
        };
        let mix_stacks = |mix: &mut dyn FnMut(&[u8]), stacks: &[ItemStack]| {
            mix(&(stacks.len() as u32).to_le_bytes());
            for s in stacks {
                mix(&s.item().as_u16().to_le_bytes());
                mix(&s.amount().to_le_bytes());
                match s.durability() {
                    None => mix(&[0]),
                    Some(d) => {
                        mix(&[1]);
                        mix(&d.to_le_bytes());
                    }
                }
            }
        };

        // 1. MassLedger
        mix(&(self.ledger.len() as u32).to_le_bytes());
        for (k, c) in &self.ledger {
            mix(&k.as_u16().to_le_bytes());
            mix(&c.seeded_initial.to_le_bytes());
            mix(&c.harvested_from_world.to_le_bytes());
            mix(&c.produced_by_recipes.to_le_bytes());
            mix(&c.consumed_by_recipes.to_le_bytes());
            mix(&c.sunk_into_structures.to_le_bytes());
            mix(&c.consumed_by_repairs.to_le_bytes());
            mix(&c.decayed_or_destroyed.to_le_bytes());
        }

        // 2. StorageTable
        mix(&(self.storage.len() as u32).to_le_bytes());
        for (&id, inv) in &self.storage {
            mix_entity(&mut mix, id);
            mix_stacks(&mut mix, &inv.slots);
            mix(&[inv.max_slots]);
            mix(&inv.max_mass.to_le_bytes());
            mix(&(inv.reserved_out.len() as u32).to_le_bytes());
            for (k, v) in &inv.reserved_out {
                mix(&k.as_u16().to_le_bytes());
                mix(&v.to_le_bytes());
            }
            mix(&inv.reserved_in_mass.to_le_bytes());
        }

        // 3. EquipmentTable
        mix(&(self.equipment.len() as u32).to_le_bytes());
        for (&id, eq) in &self.equipment {
            mix_entity(&mut mix, id);
            match eq.equipped_tool {
                None => mix(&[0]),
                Some(t) => {
                    mix(&[1]);
                    mix_stacks(&mut mix, &[t]);
                }
            }
            match eq.hitched_cart {
                None => mix(&[0]),
                Some(cid) => {
                    mix(&[1]);
                    mix_entity(&mut mix, cid);
                }
            }
            match eq.hitch_owner {
                None => mix(&[0]),
                Some(oid) => {
                    mix(&[1]);
                    mix_entity(&mut mix, oid);
                }
            }
        }

        // 4. ProductionTable
        mix(&(self.production.len() as u32).to_le_bytes());
        for (&id, prod) in &self.production {
            mix_entity(&mut mix, id);
            match prod.active_recipe {
                None => mix(&[0]),
                Some(rid) => {
                    mix(&[1]);
                    mix(&rid.0.to_le_bytes());
                }
            }
            mix_stacks(&mut mix, &prod.input_buffer);
            mix_stacks(&mut mix, &prod.output_buffer);
            mix(&prod.progress_ticks.to_le_bytes());
            mix(&(prod.assigned_workers.len() as u32).to_le_bytes());
            for &wid in &prod.assigned_workers {
                mix_entity(&mut mix, wid);
            }
            match prod.craft_quota {
                None => mix(&[0]),
                Some(q) => {
                    mix(&[1]);
                    mix(&q.to_le_bytes());
                }
            }
        }

        // 5. ConstructionSiteTable
        mix(&(self.construction_sites.len() as u32).to_le_bytes());
        for (&id, site) in &self.construction_sites {
            mix_entity(&mut mix, id);
            mix(&site.target_archetype.0.to_le_bytes());
            mix(&(site.required.len() as u32).to_le_bytes());
            for (k, a) in &site.required {
                mix(&k.as_u16().to_le_bytes());
                mix(&a.to_le_bytes());
            }
            mix_stacks(&mut mix, &site.delivered);
            mix(&site.work_done_ticks.to_le_bytes());
            mix(&site.work_total_ticks.to_le_bytes());
            mix(&[site.pad_flattened as u8, site.prioritized as u8]);
        }

        // 6. GroundPileTable
        mix(&(self.ground_piles.len() as u32).to_le_bytes());
        for (&id, pile) in &self.ground_piles {
            mix_entity(&mut mix, id);
            mix_stacks(&mut mix, &pile.stacks);
            match pile.dragged_by {
                None => mix(&[0]),
                Some(did) => {
                    mix(&[1]);
                    mix_entity(&mut mix, did);
                }
            }
            match pile.decay_ticks_remaining {
                None => mix(&[0]),
                Some(t) => {
                    mix(&[1]);
                    mix(&t.to_le_bytes());
                }
            }
        }

        // 7. DepositEcologyTable
        mix(&(self.deposit_ecology.len() as u32).to_le_bytes());
        for (&id, dep) in &self.deposit_ecology {
            mix_entity(&mut mix, id);
            mix(&(dep.remaining_yields.len() as u32).to_le_bytes());
            for (k, a) in &dep.remaining_yields {
                mix(&k.as_u16().to_le_bytes());
                mix(&a.to_le_bytes());
            }
            mix(&dep.growth_accum_units.to_le_bytes());
            mix(&dep.fruit_regrow_ticks.to_le_bytes());
        }

        // 8. SectorSummaryTable
        mix(&(self.sector_summaries.len() as u32).to_le_bytes());
        for (sec, sum) in &self.sector_summaries {
            mix(&[sec.face]);
            mix(&sec.gx.to_le_bytes());
            mix(&sec.gz.to_le_bytes());
            mix(&sum.structure_count.to_le_bytes());
            mix(&sum.worker_count.to_le_bytes());
            mix(&sum.flora_count.to_le_bytes());
            mix(&(sum.local_stock_totals.len() as u32).to_le_bytes());
            for (k, a) in &sum.local_stock_totals {
                mix(&k.as_u16().to_le_bytes());
                mix(&a.to_le_bytes());
            }
        }

        // 9. FactionInfluenceTable
        mix(&(self.faction_influence.len() as u32).to_le_bytes());
        for (fid, fi) in &self.faction_influence {
            mix(&fid.0.to_le_bytes());
            mix(&fi.retinue_cap.to_le_bytes());
            mix(&(fi.direct_squad_members.len() as u32).to_le_bytes());
            for &mid in &fi.direct_squad_members {
                mix_entity(&mut mix, mid);
            }
        }
    }
}

pub(crate) fn push_merged_stack(stacks: &mut Vec<ItemStack>, stack: ItemStack) {
    if stack.amount() == 0 {
        return;
    }
    if stack.durability().is_none() {
        for existing in stacks.iter_mut() {
            if existing.item() == stack.item() && existing.durability().is_none() {
                existing.add_amount(stack.amount());
                return;
            }
        }
    }
    stacks.push(stack);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::FactionId,
        entity::{
            AvatarStance,
            ControlMode,
            EntityFlags,
            EntitySpawnSpec,
            OwnerId,
        },
        world::{
            SimConfig,
            SimWorld,
        },
    };
    use world_geo::{
        Bam16,
        SectorId,
        WorldPos,
    };

    #[test]
    fn mass_conservation_across_mint_transfer_craft_construct_cancel_despawn_and_repair() {
        let mut world = SimWorld::new(42, SimConfig::default());
        let reg = world.registry.clone();

        let spawn_unit = |w: &mut SimWorld| {
            w.entities.spawn(EntitySpawnSpec {
                archetype_id: ArchetypeId::PIONEER,
                faction: FactionId(1),
                owner: OwnerId::Faction(FactionId(1)),
                flags: EntityFlags::MOBILE,
                pos: WorldPos::ZERO,
                yaw: Bam16::ZERO,
                max_speed_units_s: 4608,
                radius_units: 460,
                sector_id: SectorId::new(0, 0, 0),
                control_mode: ControlMode::Autonomous,
                avatar_stance: AvatarStance::SelfCareAndLocalLead,
            })
        };

        let u1 = spawn_unit(&mut world);
        let u2 = spawn_unit(&mut world);
        let stockpile = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::STOCKPILE,
            faction: FactionId(1),
            owner: OwnerId::Faction(FactionId(1)),
            flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
            pos: WorldPos::from_whole_meters(4, 0, 0),
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: 2048,
            sector_id: SectorId::new(0, 0, 0),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        let tree = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::TIMBER_TREE,
            faction: FactionId(0),
            owner: OwnerId::None,
            flags: EntityFlags::STATIONARY.union(EntityFlags::FLORA),
            pos: WorldPos::from_whole_meters(-4, 0, 0),
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: 600,
            sector_id: SectorId::new(0, 0, 0),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });

        world.economy.storage.insert(u1, Inventory::new(4, 120));
        world.economy.storage.insert(u2, Inventory::new(4, 120));
        world
            .economy
            .storage
            .insert(stockpile, Inventory::new(16, 800));
        world.economy.deposit_ecology.insert(
            tree,
            DepositEcologyState {
                remaining_yields: vec![(ItemKind::Timber, 3), (ItemKind::Firewood, 2)],
                growth_accum_units: 0,
                fruit_regrow_ticks: 0,
            },
        );

        // 1. Seed initial items + tool
        world
            .economy
            .seed_item_into_storage(&reg, stockpile, ItemKind::RawStone, 4)
            .unwrap();
        world
            .economy
            .seed_item_into_storage(&reg, stockpile, ItemKind::PlantFiber, 2)
            .unwrap();
        world
            .economy
            .seed_tool_into_equipment(&reg, u1, ItemKind::StoneAxe)
            .unwrap();
        assert!(world.verify_mass_conservation().is_ok());

        // 2. Harvest from deposit
        let got = world
            .economy
            .harvest_from_deposit(&reg, tree, ItemKind::Timber, 3, Some(u1), None)
            .unwrap();
        assert_eq!(got, 3);
        assert!(world.verify_mass_conservation().is_ok());

        // 3. Transfer between storages
        world
            .economy
            .transfer_storage_to_storage(&reg, u1, stockpile, ItemKind::Timber, 3)
            .unwrap();
        assert!(world.verify_mass_conservation().is_ok());

        // 4. Execute recipes (SawPlanks & CraftStoneAxe)
        let mut src = vec![ItemStack::new_internal(ItemKind::Timber, 1, None)];
        // Move 1 Timber out of stockpile into src via remove_amount for test:
        let removed = world
            .economy
            .storage
            .get_mut(&stockpile)
            .unwrap()
            .remove_amount(ItemKind::Timber, 1)
            .unwrap();
        src = removed;
        let mut out = Vec::new();
        world
            .economy
            .execute_recipe(&reg, RecipeId::SAW_PLANKS, &mut src, &mut out)
            .unwrap();
        for s in out {
            world
                .economy
                .storage
                .get_mut(&stockpile)
                .unwrap()
                .insert_stack(&reg, stockpile, s)
                .unwrap();
        }
        assert!(world.verify_mass_conservation().is_ok());

        // 5. Construction delivery & completion sink
        let site1 = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::WORKBENCH,
            faction: FactionId(1),
            owner: OwnerId::Faction(FactionId(1)),
            flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
            pos: WorldPos::from_whole_meters(8, 0, 0),
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: 1024,
            sector_id: SectorId::new(0, 0, 0),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        world.economy.construction_sites.insert(
            site1,
            ConstructionSiteState {
                target_archetype: ArchetypeId::WORKBENCH,
                required: vec![(ItemKind::Timber, 2)],
                delivered: Vec::new(),
                reserved_incoming: BTreeMap::new(),
                work_done_ticks: 0,
                work_total_ticks: 80,
                pad_flattened: false,
                prioritized: false,
            },
        );
        world
            .economy
            .deliver_to_construction(stockpile, site1, ItemKind::Timber, 2)
            .unwrap();
        world.economy.complete_construction_sink(site1).unwrap();
        assert_eq!(
            world.economy.ledger[&ItemKind::Timber].sunk_into_structures,
            2
        );
        assert!(world.verify_mass_conservation().is_ok());

        // 6. Construction cancellation spills to GroundPile
        let site2 = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::CAMPFIRE,
            faction: FactionId(1),
            owner: OwnerId::Faction(FactionId(1)),
            flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
            pos: WorldPos::from_whole_meters(12, 0, 0),
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: 768,
            sector_id: SectorId::new(0, 0, 0),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        world.economy.construction_sites.insert(
            site2,
            ConstructionSiteState {
                target_archetype: ArchetypeId::CAMPFIRE,
                required: vec![(ItemKind::RawStone, 2)],
                delivered: Vec::new(),
                reserved_incoming: BTreeMap::new(),
                work_done_ticks: 0,
                work_total_ticks: 50,
                pad_flattened: false,
                prioritized: false,
            },
        );
        world
            .economy
            .deliver_to_construction(stockpile, site2, ItemKind::RawStone, 2)
            .unwrap();
        let pile_id = world.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::GROUND_PILE,
            faction: FactionId(0),
            owner: OwnerId::None,
            flags: EntityFlags::STATIONARY.union(EntityFlags::GROUND_PILE),
            pos: WorldPos::from_whole_meters(12, 0, 0),
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: 340,
            sector_id: SectorId::new(0, 0, 0),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        world
            .economy
            .cancel_construction_spill(site2, pile_id)
            .unwrap();
        assert_eq!(world.economy.ground_piles[&pile_id].stacks[0].amount(), 2);
        assert!(world.verify_mass_conservation().is_ok());

        // 7. Tool wear to Broken (durability == Some(0)) & 25% repair (1 RawStone)
        let rem_dur = world.economy.apply_tool_wear(u1, 200).unwrap();
        assert_eq!(rem_dur, 0);
        assert!(world.economy.equipment[&u1].equipped_tool.unwrap().is_broken_tool());
        world
            .economy
            .repair_equipped_tool(&reg, u1, stockpile)
            .unwrap();
        assert_eq!(
            world.economy.equipment[&u1]
                .equipped_tool
                .unwrap()
                .durability(),
            Some(120)
        );
        assert_eq!(
            world.economy.ledger[&ItemKind::RawStone].consumed_by_repairs,
            1
        );
        assert!(world.verify_mass_conservation().is_ok());

        // 8. Cascade despawn spills carried tool & items into GroundPile
        world
            .economy
            .transfer_storage_to_storage(&reg, stockpile, u2, ItemKind::Plank, 2)
            .unwrap();
        assert!(world.despawn_entity_conserved(u1));
        assert!(world.despawn_entity_conserved(u2));
        assert!(world.verify_mass_conservation().is_ok());
    }
}
