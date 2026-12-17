//! Dual-theme, data-driven RON archetype, item, and recipe registry (`P1.1`).
//!
//! Zero `std::fs` usage: default registry is embedded via `include_str!` and parsed
//! deterministically via `ron::from_str`, guaranteeing bit-exact Native == WASM parity.

use std::collections::BTreeMap;

use serde::{
    Deserialize,
    Serialize,
};

use crate::command::ArchetypeId;

/// Presentation theme selector (simulation logic is 100% theme-agnostic).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ThemeId {
    #[default]
    Medieval,
    Futuristic,
}

/// Dual-theme display labels attached to items, recipes, and archetypes.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThemeLabels {
    pub medieval: String,
    pub futuristic: String,
}

impl ThemeLabels {
    #[inline]
    pub fn label(&self, theme: ThemeId) -> &str {
        match theme {
            ThemeId::Medieval => &self.medieval,
            ThemeId::Futuristic => &self.futuristic,
        }
    }
}

/// Physical item kinds for `P1` (11 raw/bulk/consumables + 5 tools = 16 total).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ItemKind {
    Timber,
    Firewood,
    Plank,
    RawStone,
    RawOre,
    MetalIngot,
    PlantFiber,
    Water,
    Berries,
    Grain,
    Rations,
    StoneAxe,
    StonePick,
    IronAxe,
    IronPick,
    Hoe,
}

impl ItemKind {
    pub const ALL: [ItemKind; 16] = [
        Self::Timber,
        Self::Firewood,
        Self::Plank,
        Self::RawStone,
        Self::RawOre,
        Self::MetalIngot,
        Self::PlantFiber,
        Self::Water,
        Self::Berries,
        Self::Grain,
        Self::Rations,
        Self::StoneAxe,
        Self::StonePick,
        Self::IronAxe,
        Self::IronPick,
        Self::Hoe,
    ];

    #[inline]
    pub const fn as_u16(self) -> u16 {
        match self {
            Self::Timber => 1,
            Self::Firewood => 2,
            Self::Plank => 3,
            Self::RawStone => 4,
            Self::RawOre => 5,
            Self::MetalIngot => 6,
            Self::PlantFiber => 7,
            Self::Water => 8,
            Self::Berries => 9,
            Self::Grain => 10,
            Self::Rations => 11,
            Self::StoneAxe => 12,
            Self::StonePick => 13,
            Self::IronAxe => 14,
            Self::IronPick => 15,
            Self::Hoe => 16,
        }
    }

    #[inline]
    pub const fn is_tool(self) -> bool {
        matches!(
            self,
            Self::StoneAxe | Self::StonePick | Self::IronAxe | Self::IronPick | Self::Hoe
        )
    }
}

/// Functional tool class required/accelerated by harvest or tilling jobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ToolClass {
    Woodcut,
    Mine,
    Till,
}

impl ToolClass {
    #[inline]
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Woodcut => 1,
            Self::Mine => 2,
            Self::Till => 3,
        }
    }
}

/// Static definition of a physical item kind in [`ArchetypeRegistry`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemDef {
    pub kind: ItemKind,
    pub labels: ThemeLabels,
    pub unit_mass: u16,
    pub max_stack: u16,
    pub max_durability: Option<u16>,
    pub tool_class: Option<ToolClass>,
    pub work_speed_permille: u16,
    pub repair_cost: Option<(ItemKind, u32)>,
}

impl ItemDef {
    /// Effective work speed multiplier in permille (`1000 = 1.0x`).
    /// Broken tools (`durability == Some(0)`) degrade to bare-hand `1000` (`1.0x`) rate.
    #[inline]
    pub fn effective_work_speed_permille(&self, durability: Option<u16>) -> u16 {
        if durability == Some(0) {
            1000
        } else {
            self.work_speed_permille
        }
    }
}

/// Deterministic recipe identifier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RecipeId(pub u32);

impl RecipeId {
    pub const CRAFT_STONE_AXE: Self = Self(1);
    pub const CRAFT_STONE_PICK: Self = Self(2);
    pub const COOK_BERRIES_RATIONS: Self = Self(3);
    pub const COOK_GRAIN_RATIONS: Self = Self(4);
    pub const BLOOMERY_SMELT: Self = Self(5);
    pub const SAW_PLANKS: Self = Self(6);
    pub const CRAFT_IRON_AXE: Self = Self(7);
    pub const CRAFT_IRON_PICK: Self = Self(8);
    pub const CRAFT_HOE: Self = Self(9);
    pub const ASSEMBLE_HANDCART: Self = Self(10);
    pub const CULTIVATE_GRAIN_FROM_GRAIN: Self = Self(11);
    pub const CULTIVATE_GRAIN_FROM_BERRIES: Self = Self(12);
    pub const DRAW_WELL_WATER: Self = Self(13);
}

/// Static production or hand-craft recipe definition.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RecipeDef {
    pub id: RecipeId,
    pub labels: ThemeLabels,
    pub inputs: Vec<(ItemKind, u32)>,
    pub outputs: Vec<(ItemKind, u32)>,
    pub spawns_entity: Option<ArchetypeId>,
    pub work_ticks: u32,
    pub is_hand_craft: bool,
}

/// High-level entity classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ArchetypeCategory {
    Unit,
    Flora,
    Mineral,
    Scatter,
    Structure,
    Vehicle,
    System,
}

impl ArchetypeCategory {
    #[inline]
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Unit => 0,
            Self::Flora => 1,
            Self::Mineral => 2,
            Self::Scatter => 3,
            Self::Structure => 4,
            Self::Vehicle => 5,
            Self::System => 6,
        }
    }
}

/// Build palette grouping for structures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BuildCategory {
    Storage,
    Shelter,
    Production,
    Water,
    Infrastructure,
}

impl BuildCategory {
    #[inline]
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Storage => 0,
            Self::Shelter => 1,
            Self::Production => 2,
            Self::Water => 3,
            Self::Infrastructure => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BuildSpec {
    pub costs: Vec<(ItemKind, u32)>,
    pub work_ticks: u32,
    pub flatten_pad: bool,
    pub requires_water_table_max_q8: Option<u16>,
    pub requires_min_soil_depth_q8: Option<u16>,
    pub build_category: BuildCategory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MobilitySpec {
    pub base_speed_fp_s: i64,
    pub road_bonus_permille: u16,
    pub hitchable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StorageSpec {
    pub max_slots: u8,
    pub max_mass: u32,
    pub is_public_stockpile: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HarvestSpec {
    pub yields: Vec<(ItemKind, u32)>,
    pub work_ticks: u32,
    pub required_tool: Option<ToolClass>,
    pub allow_bare_hand: bool,
    pub bare_hand_speed_permille: u16,
    pub depleted_archetype: Option<ArchetypeId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProductionSpec {
    pub recipes: Vec<RecipeId>,
    pub max_workers: u8,
    pub is_hand_craft: bool,
    pub is_farm_crop: bool,
    pub is_well_pump: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EcologySpec {
    pub is_finite: bool,
    pub growth_ticks_threshold: u32,
    pub seed_parent_radius_fp: i64,
    pub regrow_into: Option<ArchetypeId>,
    pub seasonal_fruit_item: Option<(ItemKind, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EmitterSpec {
    pub moisture_aura_radius_fp: i64,
    pub moisture_floor_q8: u8,
    pub heat_radius_fp: i64,
}

/// Unified capability-block archetype definition for units, flora, minerals, scatter,
/// structures, vehicles, and system entities.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EntityArchetype {
    pub id: ArchetypeId,
    pub labels: ThemeLabels,
    pub category: ArchetypeCategory,
    pub footprint_half_extents_fp: [i64; 3],
    pub radius_fp: i64,
    pub build_spec: Option<BuildSpec>,
    pub mobility_spec: Option<MobilitySpec>,
    pub storage_spec: Option<StorageSpec>,
    pub harvest_spec: Option<HarvestSpec>,
    pub production_spec: Option<ProductionSpec>,
    pub ecology_spec: Option<EcologySpec>,
    pub emitter_spec: Option<EmitterSpec>,
}

#[derive(Debug, Deserialize)]
struct RegistryRonDoc {
    items: Vec<ItemDef>,
    recipes: Vec<RecipeDef>,
    archetypes: Vec<EntityArchetype>,
}

/// Deterministic, immutable-after-load registry of items, recipes, and entity archetypes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchetypeRegistry {
    items: BTreeMap<ItemKind, ItemDef>,
    recipes: BTreeMap<RecipeId, RecipeDef>,
    archetypes: BTreeMap<ArchetypeId, EntityArchetype>,
    registry_hash: u64,
}

impl Default for ArchetypeRegistry {
    fn default() -> Self {
        Self::default_p1()
    }
}

impl ArchetypeRegistry {
    /// Embedded `P1` canonical registry parsed from `assets/p1_archetypes.ron`.
    pub fn default_p1() -> Self {
        Self::from_ron_str(include_str!("../assets/p1_archetypes.ron"))
            .expect("embedded p1_archetypes.ron must be valid")
    }

    /// Parse and validate a registry from a RON string (zero `std::fs`).
    pub fn from_ron_str(ron_src: &str) -> Result<Self, String> {
        let doc: RegistryRonDoc =
            ron::from_str(ron_src).map_err(|e| format!("failed to parse archetype RON: {e}"))?;

        let mut items = BTreeMap::new();
        for item in doc.items {
            if items.insert(item.kind, item).is_some() {
                return Err("duplicate ItemKind in RON registry".to_string());
            }
        }

        let mut recipes = BTreeMap::new();
        for recipe in doc.recipes {
            for (k, _) in &recipe.inputs {
                if !items.contains_key(k) {
                    return Err(format!("recipe {:?} references unknown input {k:?}", recipe.id));
                }
            }
            for (k, _) in &recipe.outputs {
                if !items.contains_key(k) {
                    return Err(format!(
                        "recipe {:?} references unknown output {k:?}",
                        recipe.id
                    ));
                }
            }
            if recipes.insert(recipe.id, recipe).is_some() {
                return Err("duplicate RecipeId in RON registry".to_string());
            }
        }

        let mut archetypes = BTreeMap::new();
        for arch in doc.archetypes {
            if let Some(build) = &arch.build_spec {
                for (k, _) in &build.costs {
                    if !items.contains_key(k) {
                        return Err(format!(
                            "archetype {:?} build_spec references unknown item {k:?}",
                            arch.id
                        ));
                    }
                }
            }
            if let Some(harvest) = &arch.harvest_spec {
                for (k, _) in &harvest.yields {
                    if !items.contains_key(k) {
                        return Err(format!(
                            "archetype {:?} harvest_spec references unknown item {k:?}",
                            arch.id
                        ));
                    }
                }
            }
            if let Some(prod) = &arch.production_spec {
                for rid in &prod.recipes {
                    if !recipes.contains_key(rid) {
                        return Err(format!(
                            "archetype {:?} production_spec references unknown recipe {rid:?}",
                            arch.id
                        ));
                    }
                }
            }
            if archetypes.insert(arch.id, arch).is_some() {
                return Err("duplicate ArchetypeId in RON registry".to_string());
            }
        }

        let registry_hash = compute_registry_hash(&items, &recipes, &archetypes);
        Ok(Self {
            items,
            recipes,
            archetypes,
            registry_hash,
        })
    }

    #[inline]
    pub fn registry_hash(&self) -> u64 {
        self.registry_hash
    }

    #[inline]
    pub fn item(&self, kind: ItemKind) -> Option<&ItemDef> {
        self.items.get(&kind)
    }

    #[inline]
    pub fn recipe(&self, id: RecipeId) -> Option<&RecipeDef> {
        self.recipes.get(&id)
    }

    #[inline]
    pub fn archetype(&self, id: ArchetypeId) -> Option<&EntityArchetype> {
        self.archetypes.get(&id)
    }

    #[inline]
    pub fn items(&self) -> &BTreeMap<ItemKind, ItemDef> {
        &self.items
    }

    #[inline]
    pub fn recipes(&self) -> &BTreeMap<RecipeId, RecipeDef> {
        &self.recipes
    }

    #[inline]
    pub fn archetypes(&self) -> &BTreeMap<ArchetypeId, EntityArchetype> {
        &self.archetypes
    }
}

fn compute_registry_hash(
    items: &BTreeMap<ItemKind, ItemDef>,
    recipes: &BTreeMap<RecipeId, RecipeDef>,
    archetypes: &BTreeMap<ArchetypeId, EntityArchetype>,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };

    mix(&(items.len() as u64).to_le_bytes());
    for (k, def) in items {
        mix(&k.as_u16().to_le_bytes());
        mix(&(def.labels.medieval.len() as u32).to_le_bytes());
        mix(def.labels.medieval.as_bytes());
        mix(&(def.labels.futuristic.len() as u32).to_le_bytes());
        mix(def.labels.futuristic.as_bytes());
        mix(&def.unit_mass.to_le_bytes());
        mix(&def.max_stack.to_le_bytes());
        match def.max_durability {
            None => mix(&[0]),
            Some(d) => {
                mix(&[1]);
                mix(&d.to_le_bytes());
            }
        }
        match def.tool_class {
            None => mix(&[0]),
            Some(tc) => {
                mix(&[1, tc.as_u8()]);
            }
        }
        mix(&def.work_speed_permille.to_le_bytes());
        match def.repair_cost {
            None => mix(&[0]),
            Some((rk, ra)) => {
                mix(&[1]);
                mix(&rk.as_u16().to_le_bytes());
                mix(&ra.to_le_bytes());
            }
        }
    }

    mix(&(recipes.len() as u64).to_le_bytes());
    for (rid, rec) in recipes {
        mix(&rid.0.to_le_bytes());
        mix(&(rec.inputs.len() as u32).to_le_bytes());
        for (ik, ia) in &rec.inputs {
            mix(&ik.as_u16().to_le_bytes());
            mix(&ia.to_le_bytes());
        }
        mix(&(rec.outputs.len() as u32).to_le_bytes());
        for (ok, oa) in &rec.outputs {
            mix(&ok.as_u16().to_le_bytes());
            mix(&oa.to_le_bytes());
        }
        match rec.spawns_entity {
            None => mix(&[0]),
            Some(aid) => {
                mix(&[1]);
                mix(&aid.0.to_le_bytes());
            }
        }
        mix(&rec.work_ticks.to_le_bytes());
        mix(&[rec.is_hand_craft as u8]);
    }

    mix(&(archetypes.len() as u64).to_le_bytes());
    for (aid, arch) in archetypes {
        mix(&aid.0.to_le_bytes());
        mix(&[arch.category.as_u8()]);
        for v in arch.footprint_half_extents_fp {
            mix(&v.to_le_bytes());
        }
        mix(&arch.radius_fp.to_le_bytes());
        mix(&[
            arch.build_spec.is_some() as u8,
            arch.mobility_spec.is_some() as u8,
            arch.storage_spec.is_some() as u8,
            arch.harvest_spec.is_some() as u8,
            arch.production_spec.is_some() as u8,
            arch.ecology_spec.is_some() as u8,
            arch.emitter_spec.is_some() as u8,
        ]);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p1_archetypes_ron_parses_all_items_recipes_and_archetypes() {
        let reg1 = ArchetypeRegistry::default_p1();
        let reg2 = ArchetypeRegistry::default_p1();
        assert_ne!(reg1.registry_hash(), 0);
        assert_eq!(reg1.registry_hash(), reg2.registry_hash());

        for kind in ItemKind::ALL {
            assert!(reg1.item(kind).is_some(), "missing item {kind:?}");
        }
        assert_eq!(reg1.items().len(), 16);

        let stone_axe = reg1.item(ItemKind::StoneAxe).expect("StoneAxe");
        assert_eq!(stone_axe.labels.label(ThemeId::Medieval), "Stone Axe");
        assert_eq!(stone_axe.labels.label(ThemeId::Futuristic), "Flint Plasma Cutter");
        assert_eq!(stone_axe.effective_work_speed_permille(Some(120)), 2500);
        assert_eq!(stone_axe.effective_work_speed_permille(Some(0)), 1000);
        assert_eq!(stone_axe.repair_cost, Some((ItemKind::RawStone, 1)));

        let expected_archetypes = [
            ArchetypeId::PIONEER,
            ArchetypeId::PROTAGONIST,
            ArchetypeId::TIMBER_TREE,
            ArchetypeId::TREE_SAPLING,
            ArchetypeId::TREE_STUMP,
            ArchetypeId::BERRY_BUSH,
            ArchetypeId::STONE_OUTCROP,
            ArchetypeId::IRON_OUTCROP,
            ArchetypeId::EXHAUSTED_VEIN,
            ArchetypeId::FARM_PLOT,
            ArchetypeId::LOOSE_STONE,
            ArchetypeId::FALLEN_BRANCH,
            ArchetypeId::REEDS,
            ArchetypeId::WELL,
            ArchetypeId::CAMPFIRE,
            ArchetypeId::STOCKPILE,
            ArchetypeId::HANDCART,
            ArchetypeId::SHELTER,
            ArchetypeId::WORKBENCH,
            ArchetypeId::GROUND_PILE,
        ];
        for aid in expected_archetypes {
            assert!(reg1.archetype(aid).is_some(), "missing archetype {aid:?}");
        }
        assert_eq!(reg1.recipes().len(), 13);
    }
}
