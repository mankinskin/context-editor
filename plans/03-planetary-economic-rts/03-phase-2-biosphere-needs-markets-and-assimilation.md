# Phase 2 (`P2`) — Living Biosphere, Citizen Needs, Physical Markets & Social Assimilation

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned (Deepen after `P1` L4 sign-off)**

---

## Objective

Turn `P1`'s pioneer resource-and-construction loop into a **living ecological, social, and economic world** at valley/regional scale: wild flora and trophic fauna (`Deer`, `Wolf`, `Bear`, `River Fish`, ambient insect/pollinator swarms), sentient biological & comfort needs (`Hunger`, `Hydration`, `Warmth`, `Rest`), physical currency (`ItemStack` coins), local wage & market stalls, and multi-path social assimilation—enabling a lone protagonist to hunt, trade or work inside a foreign settlement, recruit drifters or surrendered foes, and grow an autonomous community.

---

## Deliverables

### 1. `crates/sim-core`
- **Trophic Biosphere, Carcass Dragging & Fauna AI (`EcologySpec`):**
  - Herbivores (`Deer`), territorial omnivores (`Bear`), pack predators (`Wolf`), and aquatic schools (`River Fish` in `water_surface_y` habitats), plus deterministic pollinator/carrion ambient swarm density per sector (full **Livestock Pens / Breeding** explicitly deferred to post-`P5`).
  - Wildlife perception & behavior driven by wind-carried scent (**`P2 → P4` Analytic-to-Spatial Field Bridge:** analytic wind-cone scent & radial light/heat/sound queries in `P2` behind the same `FieldQuery` trait that `P4` upgrades seamlessly to pooled `64×64` spatial field tiles), daylight/season (`SimClock::multipliers_at`), grazing/carrying capacity, winter scarcity (wolves probing unlit camps), fire/torch deterrence, and **carcass dragging** back to camp hearths before carrion flies/predators arrive.
  - Over-harvesting / clear-cutting feedback on local canopy cover, soil moisture, and wildlife regeneration.
- **Grounded Frontier Needs & Necessities (`NeedsSpec`):**
  - Deterministic fixed-point vitals (`Hunger`, `Hydration`, `Warmth/Exposure`, `Rest/Stamina`, `Wounds`) with ~2-day food/water buffers where diet variety (`NutritionVariety`), dry roofed shelter, and warm hearths grant strong `+work / +morale / +loyalty` bonuses rather than 5-minute starvation micro.
  - Food spoilage/preservation recipes (smoking/salting/granaries), clothing & hearth warmth mitigation, and progressive penalties (stamina/work slowdown → loyalty loss → knockout/collapse).
- **Physical Currency, `LockSpec`, `PropertyDeed`, `CreditTab` & Full `ContractLedger` Markets:**
  - Currency (`Coin` / `Credit` `ItemStack`s) stored physically in unit pouches, chests, and faction treasuries (closed monetary loop); `OwnerId` (`SimEntityId`, settlement, or `FactionId`) enforced with optional **`LockSpec` + breach sound + missing-stock suspicion** and **witness-based theft/poaching hostility** rather than telepathic aggro.
  - Extend `P1`'s `ContractLedger` on `Market Stall / Job Board` and `Shelter` with explicit **Barter swaps**, **`CreditTab` / Barter wage fallback**, floating **Buy/Sell bid-ask orders** (from `SectorSummary` stock scarcity), **WageShift & Piecework/Bounty contracts**, foreign **`PropertyDeed` purchase + town tax**, and **Hospitality / Workshop Leases** (`1 Coin` overnight bed/ration in a foreign town), seamlessly alongside **implicit Retainer Provisioning contracts** (anchored to camps or `#12 Handcart / Mobile Depot`, with a **`24h` retainer arrears grace** window before `EconomicSatisfaction` and `Loyalty` decay). `CreditTab` default triggers **capture / ransom / debt-labor** loops rather than instant permadeath.
- **Sentiment, Hostility, Command Bandwidth, `Legitimacy / Consent` & Assimilation (`SocialSpec`):**
  - Faction diplomacy matrix (*Allied, TradePartner, Neutral, Wary, Hostile*) decoupled from individual unit `Loyalty`, `Trust`, `Respect/Renown`, `Fear`, `EconomicSatisfaction`, and settlement **`Legitimacy / Consent`**.
  - Protagonist **Influence / Command Bandwidth** governing direct retinue/squad size (`DirectSquad`, e.g. `Retinue: 3/5` — marquee-selecting autonomous citizens selects all for grouped Role Roster inspection / autonomous stance assignment and consumes `DirectSquad` slots only on direct tactical unit orders, with 1-click *Release to Autonomous*), expandable via renown, paid lieutenants, and signal structures.
  - Four assimilation paths: voluntary contract recruitment (wages/provisioning/reputation), wild rescue/aid gratitude, morale-break `Surrendered` capture & persuasion, and settlement peaceful patronage.
- **Canonical Scenario:** `10_frontier_valley_ecology_and_assimilation` (5-act deterministic scenario exercising lone-protagonist survival, downwind hunting, foreign hamlet barter/coin trade & overnight lease, drifter/surrendered-outlaw contract recruitment, and winter wolf pack deterrence).

### 2. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Needs, loyalty & active contract/arrears gauges on the Context Inspector, Protagonist + Retinue bar with Influence cap readout, foreign-town trade/lease/recruit/wage options in the **Selection-Dependent Command Drawer**, and ambient wildlife/insect/fish visuals.
- **`apps/level-editor` (Live Sim Debugger):** Ecology trophic population inspector, unit needs/loyalty/inventory live editor, faction diplomacy & market price/wage ledger (`DataTable`), and scenario preset loader for `10_frontier_valley_ecology_and_assimilation`.
