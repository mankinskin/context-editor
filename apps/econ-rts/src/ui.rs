//! Theme-agnostic `HudOverlayLayout` HUD & stable E2E DOM contract for `apps/econ-rts` (`P0.4b`, `P1.5a`).

use std::{
    collections::BTreeMap,
    sync::OnceLock,
};

use dioxus::prelude::*;
use sim_core::{
    ArchetypeId,
    ArchetypeRegistry,
    CanonicalScenario,
    ItemKind,
    RecipeId,
    SimEntityId,
    ThemeId,
};
use ui_shell::{
    use_ui_state_reactive,
    ActionButton,
    CommandPalette,
    DataTable,
    HudOverlayLayout,
    ProjectedOverlayLayer,
    TableAlign,
    TableCell,
    TableColumn,
    TableRow,
};

use crate::{
    interaction::{
        bridge,
        RtsUiCmd,
        E2E_BUILD_ID,
    },
    keymap::{
        palette_actions,
        PROFILE_POSSESSED,
        PROFILE_STRATEGIC_RTS,
    },
};

fn p1_registry() -> &'static ArchetypeRegistry {
    static REG: OnceLock<ArchetypeRegistry> = OnceLock::new();
    REG.get_or_init(ArchetypeRegistry::default_p1)
}

fn item_label(
    item: ItemKind,
    theme: ThemeId,
) -> &'static str {
    p1_registry()
        .item(item)
        .map(|d| d.labels.label(theme))
        .unwrap_or("Item")
}

fn build_button_id(arch: ArchetypeId) -> &'static str {
    match arch {
        ArchetypeId::STOCKPILE => "btn-build-stockpile",
        ArchetypeId::SHELTER => "btn-build-house",
        ArchetypeId::CAMPFIRE => "btn-build-campfire",
        ArchetypeId::WORKBENCH => "btn-build-workbench",
        ArchetypeId::WELL => "btn-build-well",
        ArchetypeId::FARM_PLOT => "btn-build-farm-plot",
        _ => "btn-build-other",
    }
}

const LOCAL_STOCK_ORDER: [ItemKind; 10] = [
    ItemKind::Timber,
    ItemKind::Plank,
    ItemKind::RawStone,
    ItemKind::RawOre,
    ItemKind::MetalIngot,
    ItemKind::PlantFiber,
    ItemKind::Water,
    ItemKind::Berries,
    ItemKind::Grain,
    ItemKind::Rations,
];

#[component]
fn RtsProjectedOverlays() -> Element {
    let ov_sig = use_ui_state_reactive(bridge().overlays.clone());
    let ov = ov_sig.read();
    rsx! {
        ProjectedOverlayLayer {
            id: Some("rts-projected-overlays".to_string()),
            badges: ov.badges.clone(),
            projection_frame: Some(ov.frame),
        }
    }
}

#[component]
pub fn EconRtsHud() -> Element {
    let b = bridge();
    let snap = use_ui_state_reactive(b.state.clone());
    let s = snap();
    let send = |cmd: RtsUiCmd| b.cmds.send(cmd);

    let hour = (s.time_of_day * 24.0).floor() as u32;
    let minute = ((s.time_of_day * 24.0).fract() * 60.0).floor() as u32;
    let state_hash_hex = format!("0x{:016x}", s.state_hash);
    let active_profile = if s.is_possessed {
        &PROFILE_POSSESSED
    } else {
        &PROFILE_STRATEGIC_RTS
    };

    let default_hint = if s.is_possessed {
        let view_label = if s.is_first_person {
            "1st-Person"
        } else {
            "3rd-Person"
        };
        format!(
            "POSSESSED ({view_label}) · WASD Move · LMB Hold Gather/Build · E Interact · Q Drop · C Hand-Craft · MMB Free-Look · V 1st/3rd · L Ledger · Ctrl+K Palette"
        )
    } else {
        "STRATEGIC RTS · LMB Select/Marquee · RMB Context Order/Move · 1-9 Control Groups · Tab Subgroup · X Cancel Site · B Build · L Ledger · F1 Possess · Ctrl+K Palette".to_string()
    };

    let reg = p1_registry();
    let theme = s.theme;

    let mut role_counts: BTreeMap<String, usize> = BTreeMap::new();
    for item in &s.selected_summary {
        *role_counts.entry(item.role.clone()).or_insert(0) += 1;
    }

    let stock_map: BTreeMap<ItemKind, u32> =
        s.local_stocks.iter().copied().collect();
    let non_zero_stocks: Vec<(ItemKind, u32)> = LOCAL_STOCK_ORDER
        .iter()
        .copied()
        .filter_map(|k| {
            stock_map
                .get(&k)
                .copied()
                .filter(|&v| v > 0)
                .map(|v| (k, v))
        })
        .collect();

    let buildable_archetypes: Vec<(
        ArchetypeId,
        String,
        String,
        Option<String>,
    )> = [
        ArchetypeId::STOCKPILE,
        ArchetypeId::CAMPFIRE,
        ArchetypeId::WORKBENCH,
        ArchetypeId::WELL,
        ArchetypeId::SHELTER,
        ArchetypeId::FARM_PLOT,
    ]
    .into_iter()
    .filter_map(|aid| {
        let arch = reg.archetype(aid)?;
        let build = arch.build_spec.as_ref()?;
        let label = arch.labels.label(theme).to_string();
        let costs = build
            .costs
            .iter()
            .map(|(k, q)| format!("{q} {}", item_label(*k, theme)))
            .collect::<Vec<_>>()
            .join(", ");
        let mut reqs = Vec::new();
        if build.requires_water_table_max_q8.is_some() {
            reqs.push("Aquifer");
        }
        if build.requires_min_soil_depth_q8.is_some() {
            reqs.push("Soil");
        }
        let req_str = if reqs.is_empty() {
            None
        } else {
            Some(reqs.join(" · "))
        };
        Some((aid, label, costs, req_str))
    })
    .collect();

    let stone_axe_cost = reg
        .recipe(RecipeId::CRAFT_STONE_AXE)
        .map(|r| {
            r.inputs
                .iter()
                .map(|(k, q)| format!("{q} {}", item_label(*k, theme)))
                .collect::<Vec<_>>()
                .join(" + ")
        })
        .unwrap_or_default();
    let stone_pick_cost = reg
        .recipe(RecipeId::CRAFT_STONE_PICK)
        .map(|r| {
            r.inputs
                .iter()
                .map(|(k, q)| format!("{q} {}", item_label(*k, theme)))
                .collect::<Vec<_>>()
                .join(" + ")
        })
        .unwrap_or_default();

    let paused_attr = if s.paused { "true" } else { "false" };
    rsx! {
        div {
            id: "rts-hud-root",
            class: "pointer-events-none select-none",
            style: "position: fixed; inset: 0; pointer-events: none; user-select: none;",
            "data-e2e-build-id": E2E_BUILD_ID,
            "data-e2e-tick": "{s.tick}",
            "data-e2e-paused": "{paused_attr}",
            "data-e2e-mode": "{s.camera_mode_attr}",
            "data-e2e-selected-ids": "{s.selected_ids_attr}",
            RtsProjectedOverlays {}
            HudOverlayLayout {
            show_hint_bar: true,
            default_hint: default_hint,
            top_left: rsx! {
                div { class: "flex flex-col gap-1",
                    div { class: "glass-panel ui-interactive flex flex-wrap items-center gap-2 px-3 py-1.5 rounded-xl bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg",
                        span { class: "text-cyan-300 font-semibold", "ECON-RTS" }
                        span { class: "text-slate-600", "|" }
                        span { id: "rts-clock", "{hour:02}:{minute:02} · Y{s.year} D{s.day_of_year + 1} ({s.season})" }
                        span { class: "text-slate-600", "|" }
                        span { id: "rts-wind-compass", class: "text-sky-300", "Wind {s.wind_dir_deg:.0}°" }
                        span { class: "text-slate-600", "|" }
                        span { class: "text-amber-300", "Solar {s.solar_mult:.2}" }
                        span { class: "text-emerald-300", "Work {s.work_mult:.2}" }
                        span { class: "text-lime-300", "Growth {s.growth_mult:.2}" }
                        if let Some(sub) = s.hovered_substrate.as_ref() {
                            span { class: "text-slate-600", "|" }
                            span { id: "rts-hovered-substrate", class: "text-slate-200", "{sub}" }
                        }
                    }
                    div {
                        id: "bar-local-stocks",
                        class: "glass-panel ui-interactive flex flex-wrap items-center gap-1.5 px-3 py-1 rounded-xl bg-slate-950/80 border border-white/15 backdrop-blur-md text-[11px] font-mono shadow-lg",
                        span { class: "text-slate-400 font-semibold", "Known Stockpiles (Local Sum):" }
                        if non_zero_stocks.is_empty() {
                            span { class: "text-slate-500", "0 local stock" }
                        } else {
                            for (kind, qty) in non_zero_stocks {
                                span {
                                    key: "{kind:?}",
                                    class: "px-1.5 py-0.5 rounded bg-white/10 text-slate-100 tabular-nums",
                                    "{item_label(kind, theme)}: {qty}"
                                }
                            }
                        }
                        ActionButton {
                            id: Some("btn-rts-theme-toggle".to_string()),
                            label: if theme == ThemeId::Medieval { "Theme: Medieval" } else { "Theme: Futuristic" },
                            description: "Toggle live dual-theme labels (Medieval <-> Futuristic)",
                            onclick: move |_| send(RtsUiCmd::ToggleTheme),
                        }
                        ActionButton {
                            id: Some("btn-rts-ledger".to_string()),
                            label: "Ledger (L)".to_string(),
                            description: "Open Economy & Contract Ledger (L)",
                            shortcut: Some("L".to_string()),
                            active: s.ledger_open,
                            onclick: move |_| send(RtsUiCmd::ToggleLedger),
                        }
                    }
                }
            },
            top_center: rsx! {
                div {
                    id: "pill-protagonist",
                    class: "glass-panel ui-interactive flex flex-wrap items-center gap-2 px-3 py-1.5 rounded-xl bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg",
                    span {
                        id: "badge-protagonist-mode",
                        class: if s.protagonist_mode == "Possessed" {
                            "px-2 py-0.5 rounded bg-cyan-500/25 text-cyan-200 border border-cyan-400/40 font-semibold"
                        } else {
                            "px-2 py-0.5 rounded bg-slate-800 text-slate-200 border border-white/10"
                        },
                        "{s.protagonist_mode}"
                    }
                    ActionButton {
                        id: Some("badge-avatar-stance".to_string()),
                        label: format!("Stance: {}", s.protagonist_stance),
                        description: "Cycle autonomous protagonist stance (SelfCareAndLocalLead / HoldAndGuard / FollowActiveOrder)",
                        onclick: move |_| send(RtsUiCmd::CycleAvatarStance),
                    }
                    span {
                        id: "badge-retinue-cap",
                        class: "px-2 py-0.5 rounded bg-indigo-500/20 text-indigo-200 border border-indigo-400/30",
                        "Retinue: {s.retinue_used}/{s.retinue_cap}"
                    }
                    ActionButton {
                        id: Some("btn-rts-possess".to_string()),
                        label: if s.is_possessed { "Exit Possessed" } else { "Possess (F1)" },
                        description: "1-click camera swoop into 3rd-person Possessed mode (or exit back to Strategic RTS)",
                        shortcut: Some("F1".to_string()),
                        active: s.is_possessed,
                        onclick: move |_| {
                            if s.is_possessed {
                                send(RtsUiCmd::ExitPossession);
                            } else {
                                send(RtsUiCmd::PossessProtagonist);
                            }
                        },
                    }
                }
            },
            top_right: rsx! {
                div { class: "glass-panel ui-interactive flex flex-col items-end gap-1.5 px-2.5 py-1.5 rounded-xl bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg",
                    div { class: "flex items-center gap-1.5",
                        ActionButton {
                            id: Some("btn-rts-pause".to_string()),
                            label: if s.paused { "Resume" } else { "Pause" },
                            description: "Pause or resume the deterministic simulation clock (Space)",
                            shortcut: Some("Space".to_string()),
                            active: !s.paused,
                            onclick: move |_| send(RtsUiCmd::TogglePause),
                        }
                        ActionButton {
                            id: Some("btn-rts-step".to_string()),
                            label: "Step",
                            description: "Pause and advance the deterministic simulation by exactly 1 tick",
                            onclick: move |_| send(RtsUiCmd::StepOnce),
                        }
                        ActionButton {
                            id: Some("btn-rts-speed-1x".to_string()),
                            label: "1x",
                            description: "1x simulation speed",
                            active: (s.speed - 1.0).abs() < 0.05,
                            onclick: move |_| send(RtsUiCmd::SetSpeed(1.0)),
                        }
                        ActionButton {
                            id: Some("btn-rts-speed-4x".to_string()),
                            label: "4x",
                            description: "4x simulation speed",
                            active: (s.speed - 4.0).abs() < 0.05,
                            onclick: move |_| send(RtsUiCmd::SetSpeed(4.0)),
                        }
                        ActionButton {
                            id: Some("btn-rts-lockstep-p0".to_string()),
                            label: "Lockstep",
                            description: "Run 180-tick P0 deterministic lockstep trace",
                            onclick: move |_| send(RtsUiCmd::RunP0Lockstep),
                        }
                        ActionButton {
                            id: Some("btn-rts-scenario-01".to_string()),
                            label: "S01",
                            description: "Run 1000-tick 01_bootstrap_loop canonical scenario",
                            active: s.active_scenario.as_deref() == Some("01_bootstrap_loop"),
                            onclick: move |_| send(RtsUiCmd::RunCanonicalScenario(CanonicalScenario::S01BootstrapLoop)),
                        }
                        ActionButton {
                            id: Some("btn-rts-scenario-02".to_string()),
                            label: "S02",
                            description: "Run 4000-tick 02_depletion_and_farming canonical scenario",
                            active: s.active_scenario.as_deref() == Some("02_depletion_and_farming"),
                            onclick: move |_| send(RtsUiCmd::RunCanonicalScenario(CanonicalScenario::S02DepletionAndFarming)),
                        }
                        ActionButton {
                            id: Some("btn-rts-scenario-sandbox".to_string()),
                            label: "Sandbox",
                            description: "Reset to Living Valley sandbox scene",
                            onclick: move |_| send(RtsUiCmd::ResetSandbox),
                        }
                    }
                    div {
                        class: "flex items-center gap-2",
                        style: "font-variant-numeric: tabular-nums;",
                        span {
                            id: "rts-tick-badge",
                            class: "text-slate-300 min-w-[132px] text-right",
                            "Tick {s.tick} · {s.fps:.0} FPS"
                        }
                        span {
                            id: "rts-state-hash",
                            "data-state-hash": "{state_hash_hex}",
                            class: "px-1.5 py-0.5 rounded bg-black/40 border border-white/10 text-emerald-300",
                            "{state_hash_hex}"
                        }
                    }
                }
            },
            center: rsx! {
                if let Some([mx, my, mw, mh]) = s.marquee_rect {
                    div {
                        id: "rts-marquee-box",
                        style: "position: fixed; left: {mx}px; top: {my}px; width: {mw}px; height: {mh}px; pointer-events: none;",
                        class: "border-2 border-emerald-400 bg-emerald-400/15 rounded-sm",
                    }
                }
            },
            bottom_left: rsx! {
                div {
                    id: "drawer-commands",
                    class: "glass-panel ui-interactive flex flex-wrap items-center gap-1.5 px-3 py-2 rounded-xl bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg",
                    ActionButton {
                        id: Some("btn-rts-select-all".to_string()),
                        label: format!("Units ({}/{})", s.selected_count, s.entity_count),
                        description: "Select all player mobile units (Ctrl+A), then Right-Click terrain to move",
                        shortcut: Some("Ctrl+A".to_string()),
                        onclick: move |_| send(RtsUiCmd::SelectAllUnits),
                    }
                    ActionButton {
                        id: Some("btn-rts-build-drawer".to_string()),
                        label: "Build",
                        description: "Toggle categorized structure Build Drawer (B)",
                        shortcut: Some("B".to_string()),
                        active: s.build_drawer_open,
                        onclick: move |_| send(RtsUiCmd::ToggleBuildDrawer),
                    }
                    ActionButton {
                        id: Some("btn-rts-crater".to_string()),
                        label: "Test Crater",
                        description: "Apply a deterministic CraterImpact terrain edit at the hovered location",
                        onclick: move |_| send(RtsUiCmd::ApplyTestCrater),
                    }
                    ActionButton {
                        id: Some("btn-rts-map-mode".to_string()),
                        label: if s.open_world {
                            format!("OpenWorld ({} reg)", s.loaded_regions)
                        } else {
                            "BoundedMap".to_string()
                        },
                        description: "Switch between streamed OpenWorld terrain and BoundedMap",
                        onclick: move |_| send(RtsUiCmd::ToggleMapMode),
                    }
                }
            },
            bottom_center: if s.selected_count > 0 {
                Some(rsx! {
                    div {
                        id: "card-selection",
                        class: "glass-panel ui-interactive flex flex-col gap-1.5 px-3 py-2 rounded-xl bg-slate-950/85 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg max-w-lg",
                        if s.selected_count == 1 {
                            if let Some(unit) = s.selected_summary.first() {
                                {
                                    let sel_id = unit.id;
                                    let is_unit = unit.role == "Protagonist" || unit.role == "Pioneer";
                                    rsx! {
                                        div { class: "flex flex-wrap items-center gap-2",
                                            span { class: "text-cyan-300 font-semibold", "{unit.archetype} ({unit.role})" }
                                            span { class: "px-1.5 py-0.5 rounded bg-white/10 text-slate-200", "F{unit.faction}" }
                                            span { class: "px-1.5 py-0.5 rounded bg-sky-500/20 text-sky-200", "{unit.control_mode}" }
                                            span { class: "px-1.5 py-0.5 rounded bg-slate-800 text-slate-300", "{unit.lifecycle}" }
                                            span { class: "text-slate-400", "({unit.world_pos_m[0]:.1}m, {unit.world_pos_m[1]:.1}m, {unit.world_pos_m[2]:.1}m)" }
                                        }
                                        if is_unit {
                                            div { class: "flex flex-wrap items-center gap-2 text-[11px]",
                                                span { id: "sel-unit-job", class: "px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-200", "Job: {unit.job_label}" }
                                                if let Some(tool) = unit.equipped_tool.as_ref() {
                                                    if let Some((cur, max)) = unit.tool_durability {
                                                        span { id: "sel-unit-tool", class: "px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-200", "Tool: {tool} ({cur}/{max})" }
                                                        if s.has_workbench && cur < max {
                                                            ActionButton {
                                                                id: Some("btn-rts-repair-tool".to_string()),
                                                                label: "Repair".to_string(),
                                                                description: "Repair equipped tool at active Workbench",
                                                                onclick: move |_| send(RtsUiCmd::RepairSelectedTool(sel_id)),
                                                            }
                                                        }
                                                    } else {
                                                        span { id: "sel-unit-tool", class: "px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-200", "Tool: {tool}" }
                                                    }
                                                } else {
                                                    span { id: "sel-unit-tool", class: "text-slate-500", "Tool: Bare Hands" }
                                                }
                                                if let Some(cart) = unit.hitched_cart {
                                                    span { class: "px-1.5 py-0.5 rounded bg-indigo-500/20 text-indigo-200", "Cart #{cart.index}" }
                                                }
                                            }
                                            div { id: "sel-unit-carry", class: "flex flex-wrap items-center gap-1 text-[11px]",
                                                span { class: "text-slate-400", "Carry:" }
                                                if unit.carried_items.is_empty() {
                                                    span { class: "text-slate-500", "Empty" }
                                                } else {
                                                    for (k, q) in unit.carried_items.iter().copied() {
                                                        span { key: "{k:?}", class: "px-1.5 py-0.5 rounded bg-white/10 text-slate-100", "{q} {item_label(k, theme)}" }
                                                    }
                                                }
                                            }
                                        }
                                        if let Some(site) = unit.site_progress.as_ref() {
                                            {
                                                let pct = ((site.work_done.min(site.work_total.max(1)) as u64 * 100) / site.work_total.max(1) as u64) as u32;
                                                rsx! {
                                                    div { id: "sel-site-progress", class: "flex flex-col gap-1 text-[11px]",
                                                        div { class: "flex flex-wrap items-center gap-1.5",
                                                            span { class: "text-amber-300 font-semibold", "Site: {site.target_label} ({pct}%)" }
                                                            for (k, del, req) in site.materials.iter().copied() {
                                                                span { key: "{k:?}", class: "px-1.5 py-0.5 rounded bg-white/10 text-slate-200", "{item_label(k, theme)} {del}/{req}" }
                                                            }
                                                        }
                                                        div { class: "flex items-center gap-2",
                                                            div { class: "flex-1 h-1.5 rounded bg-slate-800 overflow-hidden",
                                                                div { class: "h-full bg-emerald-400", style: "width: {pct}%;" }
                                                            }
                                                            ActionButton {
                                                                id: Some("btn-rts-cancel-site".to_string()),
                                                                label: "Cancel Site (X)".to_string(),
                                                                description: "Cancel construction site and spill delivered materials",
                                                                shortcut: Some("X".to_string()),
                                                                onclick: move |_| send(RtsUiCmd::CancelConstruction(sel_id)),
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        if let Some(prod) = unit.production.as_ref() {
                                            div { class: "flex flex-col gap-1 text-[11px]",
                                                div { class: "flex flex-wrap items-center gap-1.5",
                                                    span { class: "text-sky-300", "Workers: {prod.assigned_workers}/{prod.max_workers}" }
                                                    span { class: "text-slate-400", "Progress: {prod.progress_ticks}/{prod.work_ticks}" }
                                                }
                                                div { class: "flex flex-wrap items-center gap-1",
                                                    for rid in prod.available_recipes.iter().copied() {
                                                        {
                                                            let rlabel = reg.recipe(rid).map(|r| r.labels.label(theme)).unwrap_or("Recipe");
                                                            let active = prod.active_recipe == Some(rid);
                                                            rsx! {
                                                                ActionButton {
                                                                    id: Some(format!("btn-recipe-{}", rid.0)),
                                                                    label: rlabel.to_string(),
                                                                    description: format!("Set active recipe: {rlabel}"),
                                                                    active: active,
                                                                    onclick: move |_| send(RtsUiCmd::SetBuildingRecipe(sel_id, rid)),
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                if !prod.inputs.is_empty() || !prod.outputs.is_empty() {
                                                    div { class: "flex flex-wrap items-center gap-1 text-slate-300",
                                                        for (k, q) in prod.inputs.iter().copied() {
                                                            span { class: "px-1 rounded bg-slate-800", "In: {q} {item_label(k, theme)}" }
                                                        }
                                                        for (k, q) in prod.outputs.iter().copied() {
                                                            span { class: "px-1 rounded bg-emerald-900/50 text-emerald-200", "Out: {q} {item_label(k, theme)}" }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        if !is_unit && (unit.storage_mass.1 > 0 || !unit.storage_items.is_empty()) {
                                            {
                                                let cols = vec![
                                                    TableColumn { id: "item".into(), label: "Item".into(), align: TableAlign::Left, sortable: true },
                                                    TableColumn { id: "qty".into(), label: "Qty".into(), align: TableAlign::Right, sortable: true },
                                                ];
                                                let rows: Vec<TableRow> = unit.storage_items.iter().map(|&(k, q)| TableRow {
                                                    key: format!("{k:?}"),
                                                    cells: vec![
                                                        TableCell::text(item_label(k, theme)),
                                                        TableCell::num(q.to_string(), q as i64),
                                                    ],
                                                    selected: false,
                                                }).collect();
                                                rsx! {
                                                    div { class: "flex flex-col gap-1",
                                                        if unit.storage_mass.1 > 0 {
                                                            span { class: "text-[11px] text-slate-400", "Capacity: {unit.storage_mass.0}/{unit.storage_mass.1} kg" }
                                                        }
                                                        DataTable {
                                                            id: Some("sel-storage-table".to_string()),
                                                            columns: cols,
                                                            rows: rows,
                                                            max_rows: 6,
                                                            empty_label: Some("Empty".to_string()),
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        if !unit.deposit_yields.is_empty() || unit.deposit_is_finite {
                                            div { class: "flex flex-wrap items-center gap-1.5 text-[11px]",
                                                span { class: "text-lime-300", if unit.deposit_is_finite { "Finite Deposit:" } else { "Regrowing:" } }
                                                for (k, q) in unit.deposit_yields.iter().copied() {
                                                    span { key: "{k:?}", class: "px-1.5 py-0.5 rounded bg-white/10 text-slate-200", "{q} {item_label(k, theme)}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        } else {
                            {
                                let cols = vec![
                                    TableColumn { id: "unit".into(), label: "Unit".into(), align: TableAlign::Left, sortable: true },
                                    TableColumn { id: "tool".into(), label: "Tool".into(), align: TableAlign::Left, sortable: true },
                                    TableColumn { id: "job".into(), label: "Job".into(), align: TableAlign::Left, sortable: true },
                                    TableColumn { id: "mode".into(), label: "Mode".into(), align: TableAlign::Right, sortable: true },
                                ];
                                let rows: Vec<TableRow> = s.selected_summary.iter().map(|u| TableRow {
                                    key: format!("{}-{}", u.id.index, u.id.generation),
                                    cells: vec![
                                        TableCell::text(format!("{} #{}", u.archetype, u.id.index)),
                                        TableCell::text(u.equipped_tool.as_deref().unwrap_or("—")),
                                        TableCell::text(u.job_label.as_str()),
                                        TableCell::text(u.control_mode.as_str()),
                                    ],
                                    selected: false,
                                }).collect();
                                rsx! {
                                    div { class: "flex flex-wrap items-center gap-2",
                                        span { class: "text-cyan-300 font-semibold", "Selected: {s.selected_count}" }
                                        for (role, count) in role_counts {
                                            span { class: "px-1.5 py-0.5 rounded bg-white/10 text-slate-200", "{count}× {role}" }
                                        }
                                    }
                                    DataTable {
                                        id: Some("sel-roster-table".to_string()),
                                        columns: cols,
                                        rows: rows,
                                        max_rows: 6,
                                        on_row_click: move |key: String| {
                                            if let Some((idx_s, gen_s)) = key.split_once('-') {
                                                if let (Ok(index), Ok(generation)) = (idx_s.parse::<u32>(), gen_s.parse::<u32>()) {
                                                    send(RtsUiCmd::SelectEntity(SimEntityId { index, generation }));
                                                }
                                            }
                                        },
                                    }
                                }
                            }
                        }
                        div { class: "flex items-center justify-end gap-1.5",
                            ActionButton {
                                id: Some("btn-rts-hand-craft".to_string()),
                                label: "Hand-Craft (C)".to_string(),
                                description: "Toggle 0-tech Hand-Craft popover (C)",
                                shortcut: Some("C".to_string()),
                                active: s.hand_craft_open,
                                onclick: move |_| send(RtsUiCmd::ToggleHandCraft),
                            }
                            ActionButton {
                                id: Some("btn-rts-release-auto".to_string()),
                                label: "Release to Autonomous",
                                description: "Release selected DirectSquad units back to Autonomous mode (U)",
                                shortcut: Some("U".to_string()),
                                onclick: move |_| send(RtsUiCmd::ReleaseToAutonomous),
                            }
                        }
                    }
                })
            } else {
                None
            },
            bottom_right: if s.build_drawer_open {
                Some(rsx! {
                    div {
                        id: "drawer-build",
                        class: "glass-panel ui-interactive flex flex-col gap-1.5 px-3 py-2 rounded-xl bg-slate-950/85 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg max-w-md",
                        div { class: "flex items-center justify-between gap-2 text-[11px] uppercase tracking-wide text-slate-400",
                            span { "Build Drawer · Economy & Housing" }
                            if let Some(suit) = s.placement_suitability.as_ref() {
                                span {
                                    id: "badge-build-suitability",
                                    "data-placement-status": "{s.placement_status}",
                                    "data-placement-reason": "{s.placement_reason}",
                                    class: if suit == "Valid" {
                                        "px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-300"
                                    } else {
                                        "px-1.5 py-0.5 rounded bg-rose-500/20 text-rose-300"
                                    },
                                    "{suit} ({s.placement_yaw_deg:.0}°)"
                                }
                            } else {
                                span {
                                    id: "badge-build-suitability",
                                    "data-placement-status": "{s.placement_status}",
                                    "data-placement-reason": "{s.placement_reason}",
                                    class: "text-slate-500",
                                    "Idle"
                                }
                            }
                        }
                        if let Some(err) = s.placement_error.as_ref() {
                            div {
                                id: "badge-build-error",
                                class: "px-2 py-1 rounded bg-rose-500/20 border border-rose-400/40 text-rose-200 text-[11px]",
                                "{err}"
                            }
                        }
                        if s.pending_blueprint_count > 0 {
                            div {
                                id: "badge-pending-blueprints",
                                class: "px-2 py-1 rounded bg-sky-500/20 border border-sky-400/40 text-sky-200 text-[11px]",
                                "Pending (Paused): {s.pending_blueprint_count}"
                            }
                        }
                        div { class: "flex flex-wrap items-center gap-1.5",
                            for (aid, label, costs, req_str) in buildable_archetypes {
                                {
                                    let btn_id = build_button_id(aid).to_string();
                                    let desc = if let Some(req) = req_str {
                                        format!("Place {label} · Cost: {costs} · Req: {req}")
                                    } else {
                                        format!("Place {label} · Cost: {costs}")
                                    };
                                    let active = s.placing_archetype.as_deref() == Some(label.as_str());
                                    rsx! {
                                        ActionButton {
                                            id: Some(btn_id),
                                            label: format!("{label} ({costs})"),
                                            description: desc,
                                            active: active,
                                            "data-archetype-id": "{aid.0}",
                                            onclick: move |_| send(RtsUiCmd::StartPlacement(Some(aid))),
                                        }
                                    }
                                }
                            }
                        }
                        div { class: "flex flex-wrap items-center gap-1.5",
                            ActionButton {
                                id: Some("btn-rts-rotate".to_string()),
                                label: "Rotate 90°",
                                description: "Rotate active blueprint by 90° (R, or Shift+R for 15°)",
                                shortcut: Some("R".to_string()),
                                onclick: move |_| send(RtsUiCmd::RotateBlueprint(90.0)),
                            }
                            ActionButton {
                                id: Some("btn-rts-snap".to_string()),
                                label: if s.grid_snap { "Snap: 1m" } else { "Snap: Free" },
                                description: "Toggle structure placement between free and 1m grid-snapped (G)",
                                shortcut: Some("G".to_string()),
                                active: s.grid_snap,
                                onclick: move |_| send(RtsUiCmd::ToggleGridSnap),
                            }
                            ActionButton {
                                id: Some("btn-rts-cancel-build".to_string()),
                                label: "Cancel",
                                description: "Cancel active blueprint placement (Esc)",
                                shortcut: Some("Esc".to_string()),
                                onclick: move |_| send(RtsUiCmd::StartPlacement(None)),
                            }
                        }
                    }
                })
            } else {
                None
            },
            modal: if s.palette_open {
                Some(rsx! {
                    CommandPalette {
                        open: true,
                        actions: palette_actions(active_profile),
                        on_select: move |id: String| {
                            send(RtsUiCmd::ExecutePaletteAction(id));
                            send(RtsUiCmd::SetPaletteOpen(false));
                        },
                        on_close: move |_| send(RtsUiCmd::SetPaletteOpen(false)),
                    }
                })
            } else if s.hand_craft_open {
                Some(rsx! {
                    div {
                        id: "popover-hand-craft",
                        class: "glass-panel ui-interactive flex flex-col gap-2 px-4 py-3 rounded-xl bg-slate-950/95 border border-white/20 backdrop-blur-md text-xs font-mono shadow-2xl min-w-[280px]",
                        div { class: "flex items-center justify-between gap-2",
                            span { class: "text-amber-300 font-semibold", "0-Tech Hand-Craft" }
                            ActionButton {
                                id: Some("btn-close-hand-craft".to_string()),
                                label: "Close".to_string(),
                                description: "Close Hand-Craft popover (Esc)",
                                onclick: move |_| send(RtsUiCmd::ToggleHandCraft),
                            }
                        }
                        ActionButton {
                            id: Some("btn-craft-stone-axe".to_string()),
                            label: format!("{} ({stone_axe_cost})", reg.recipe(RecipeId::CRAFT_STONE_AXE).map(|r| r.labels.label(theme)).unwrap_or("Stone Axe")),
                            description: "Hand-craft a Woodcut tool from carried or nearby items",
                            onclick: move |_| send(RtsUiCmd::CraftHandRecipe(RecipeId::CRAFT_STONE_AXE)),
                        }
                        ActionButton {
                            id: Some("btn-craft-stone-pick".to_string()),
                            label: format!("{} ({stone_pick_cost})", reg.recipe(RecipeId::CRAFT_STONE_PICK).map(|r| r.labels.label(theme)).unwrap_or("Stone Pick")),
                            description: "Hand-craft a Mining tool from carried or nearby items",
                            onclick: move |_| send(RtsUiCmd::CraftHandRecipe(RecipeId::CRAFT_STONE_PICK)),
                        }
                    }
                })
            } else if s.ledger_open {
                {
                    let stock_cols = vec![
                        TableColumn { id: "sp".into(), label: "Stockpile".into(), align: TableAlign::Left, sortable: true },
                        TableColumn { id: "mass".into(), label: "Mass".into(), align: TableAlign::Right, sortable: true },
                        TableColumn { id: "contents".into(), label: "Contents".into(), align: TableAlign::Left, sortable: false },
                    ];
                    let stock_rows: Vec<TableRow> = s.stockpile_rows.iter().map(|r| TableRow {
                        key: format!("{}-{}", r.id.index, r.id.generation),
                        cells: vec![
                            TableCell::text(r.label.as_str()),
                            TableCell::num(format!("{}/{} kg", r.mass_cur, r.mass_max), r.mass_cur as i64),
                            TableCell::text(r.summary.as_str()),
                        ],
                        selected: false,
                    }).collect();
                    let contract_cols = vec![
                        TableColumn { id: "cid".into(), label: "ID".into(), align: TableAlign::Right, sortable: true },
                        TableColumn { id: "kind".into(), label: "Kind".into(), align: TableAlign::Left, sortable: true },
                        TableColumn { id: "target".into(), label: "Target".into(), align: TableAlign::Left, sortable: true },
                        TableColumn { id: "worker".into(), label: "Claimed".into(), align: TableAlign::Right, sortable: true },
                    ];
                    let contract_rows: Vec<TableRow> = s.contract_rows.iter().map(|c| TableRow {
                        key: format!("c-{}", c.id),
                        cells: vec![
                            TableCell::num(format!("#{}", c.id), c.id as i64),
                            TableCell::text(c.kind_label.as_str()),
                            TableCell::text(c.target_label.as_str()),
                            TableCell::text(c.claimed_by.map(|w| format!("Worker #{}", w.index)).unwrap_or_else(|| "Open".to_string())),
                        ],
                        selected: false,
                    }).collect();
                    Some(rsx! {
                        div {
                            id: "panel-economy-ledger",
                            class: "glass-panel ui-interactive flex flex-col gap-2 px-4 py-3 rounded-xl bg-slate-950/95 border border-white/20 backdrop-blur-md text-xs font-mono shadow-2xl w-[560px] max-w-[90vw]",
                            div { class: "flex items-center justify-between gap-2",
                                div { class: "flex items-center gap-2",
                                    span { class: "text-cyan-300 font-semibold", "Economy & Contract Ledger" }
                                    span {
                                        id: "rts-conservation-badge",
                                        class: if s.mass_conserved {
                                            "px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-300"
                                        } else {
                                            "px-1.5 py-0.5 rounded bg-rose-500/20 text-rose-300"
                                        },
                                        if s.mass_conserved { "Mass Conserved" } else { "Conservation Drift" }
                                    }
                                }
                                ActionButton {
                                    id: Some("btn-rts-ledger-close".to_string()),
                                    label: "Close".to_string(),
                                    description: "Close Economy Ledger (Esc / L)",
                                    onclick: move |_| send(RtsUiCmd::ToggleLedger),
                                }
                            }
                            div { class: "flex items-center gap-1.5",
                                ActionButton {
                                    id: Some("btn-ledger-tab-stockpiles".to_string()),
                                    label: format!("Stockpiles ({})", s.stockpile_rows.len()),
                                    description: "View local stockpile inventories",
                                    active: s.ledger_tab == 0,
                                    onclick: move |_| send(RtsUiCmd::SetLedgerTab(0)),
                                }
                                ActionButton {
                                    id: Some("btn-ledger-tab-contracts".to_string()),
                                    label: format!("Contracts ({})", s.contract_rows.len()),
                                    description: "View active work contracts",
                                    active: s.ledger_tab == 1,
                                    onclick: move |_| send(RtsUiCmd::SetLedgerTab(1)),
                                }
                            }
                            if s.ledger_tab == 0 {
                                DataTable {
                                    id: Some("ledger-stockpiles-table".to_string()),
                                    columns: stock_cols,
                                    rows: stock_rows,
                                    max_rows: 10,
                                    empty_label: Some("No local stockpiles built yet.".to_string()),
                                }
                            } else {
                                DataTable {
                                    id: Some("ledger-contracts-table".to_string()),
                                    columns: contract_cols,
                                    rows: contract_rows,
                                    max_rows: 10,
                                    empty_label: Some("No active work contracts.".to_string()),
                                }
                            }
                        }
                    })
                }
            } else {
                None
            },
        }
        }
    }
}
