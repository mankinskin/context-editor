# Phase 2 (`P2`) — Living Biosphere, Citizen Needs, Physical Markets & Social Assimilation

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned (Deepen after `P1` L4 sign-off)**

---

## Objective

Turn `P1`'s pioneer resource-and-construction loop into a **living ecological, social, and economic world** at valley/regional scale: wild flora and trophic fauna (`Deer`, `Wolf`, `Bear`, `River Fish`, ambient insect/pollinator swarms), sentient biological & comfort needs (`Hunger`, `Hydration`, `Warmth`, `Rest`), physical currency (`ItemStack` coins), local wage & market stalls, and multi-path social assimilation—enabling a lone protagonist to hunt, trade or work inside a foreign settlement, recruit drifters or surrendered foes, and grow an autonomous community.

---

## Deliverables

### 1. `crates/sim-core`
- **Trophic Biosphere & Fauna AI (`EcologySpec`):**
  - Herbivores (`Deer`), territorial omnivores (`Bear`), pack predators (`Wolf`), and aquatic schools (`River Fish` in `water_surface_y` habitats), plus deterministic pollinator/carrion ambient swarm density per sector.
  - Wildlife perception & behavior driven by wind-carried scent, sound, daylight/season (`SimClock::multipliers_at`), grazing/carrying capacity, winter scarcity (wolves probing unlit camps/livestock), and fire/torch deterrence.
  - Over-harvesting / clear-cutting feedback on local canopy cover, soil moisture, and wildlife regeneration.
- **Population Needs & Necessities (`NeedsSpec`):**
  - Deterministic fixed-point vitals (`Hunger`, `Hydration`, `Warmth/Exposure`, `Rest/Stamina`, `Wounds`) evaluated across all sentient units (including the player protagonist).
  - Food spoilage/preservation recipes (smoking/salting/granaries), clothing & hearth warmth mitigation, and progressive penalties (stamina/work slowdown → loyalty loss → starvation/hypothermia).
- **Physical Currency, Property Ownership, Barter/Wages & Full `ContractLedger` Markets:**
  - Currency (`Coin` / `Credit` `ItemStack`s) stored physically in unit pouches, chests, and faction treasuries (closed monetary loop); `OwnerId` (`SimEntityId`, settlement, or `FactionId`) enforced with **witness-based theft/poaching hostility** rather than telepathic aggro.
  - Extend `P1`'s `ContractLedger` on `Market Stall / Job Board` and `Shelter` with explicit **Barter swaps**, floating **Buy/Sell bid-ask orders** (from `SectorSummary` stock scarcity), **WageShift & Piecework/Bounty contracts**, and **Hospitality / Workshop Leases** (`1 Coin` overnight bed/ration in a foreign town), seamlessly alongside **implicit Retainer Provisioning contracts** (where arrears reduce `EconomicSatisfaction` and `Loyalty`).
- **Sentiment, Hostility, Command Bandwidth & Assimilation (`SocialSpec`):**
  - Faction diplomacy matrix (*Allied, TradePartner, Neutral, Wary, Hostile*) decoupled from individual unit `Loyalty`, `Trust`, `Respect/Renown`, `Fear`, and `EconomicSatisfaction`.
  - Protagonist **Influence / Command Bandwidth** governing direct retinue/squad size (`DirectSquad`), expandable via renown, paid lieutenants, and signal structures.
  - Four assimilation paths: voluntary contract recruitment (wages/provisioning/reputation), wild rescue/aid gratitude, morale-break `Surrendered` capture & persuasion, and settlement peaceful patronage.
- **Canonical Scenario:** `10_frontier_valley_ecology_and_assimilation` (5-act deterministic scenario exercising lone-protagonist survival, downwind hunting, foreign hamlet barter/coin trade & overnight lease, drifter/surrendered-outlaw contract recruitment, and winter wolf pack deterrence).

### 2. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Needs, loyalty & active contract/arrears gauges on the Context Inspector, Protagonist + Retinue bar with Influence cap readout, foreign-town trade/lease/recruit/wage options in the **Selection-Dependent Command Drawer**, and ambient wildlife/insect/fish visuals.
- **`apps/level-editor` (Live Sim Debugger):** Ecology trophic population inspector, unit needs/loyalty/inventory live editor, faction diplomacy & market price/wage ledger (`DataTable`), and scenario preset loader for `10_frontier_valley_ecology_and_assimilation`.
