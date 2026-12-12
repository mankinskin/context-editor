use super::*;
use dioxus::prelude::*;
use std::time::Duration;

use ui_shell::{
    GlassPanel,
    TreeSection,
};

#[component]
fn RangeInput(
    min: u32,
    max: u32,
    step: u32,
    value: u32,
    class: String,
    oninput: EventHandler<u32>,
) -> Element {
    #[cfg(all(not(target_arch = "wasm32"), feature = "native-ui"))]
    return rsx! {
        div { class: "flex justify-between gap-2 {class}",
            button {
                disabled: value <= min,
                onclick: move |_| oninput.call(value.saturating_sub(step).max(min)),
                "-"
            }
            span { class: "font-mono", "{value}" }
            button {
                disabled: value >= max,
                onclick: move |_| oninput.call(value.saturating_add(step).min(max)),
                "+"
            }
        }
    };

    #[cfg(not(all(not(target_arch = "wasm32"), feature = "native-ui")))]
    rsx! {
        input {
            r#type: "range",
            min: "{min}",
            max: "{max}",
            step: "{step}",
            value: "{value}",
            class,
            oninput: move |evt| {
                if let Ok(value) = evt.value().parse::<u32>() {
                    oninput.call(value);
                }
            }
        }
    }
}

#[component]
pub fn DebugPanel() -> Element {
    let bridge = try_use_context::<DebugBridge>()
        .or_else(default_debug_bridge);

    let mut version = use_signal(|| {
        bridge.as_ref().map(|b| b.state.version()).unwrap_or(0)
    });
    let _ = *version.read();

    let poll_bridge = bridge.clone();
    use_future(move || {
        let poll_bridge = poll_bridge.clone();
        async move {
            loop {
                futures_timer::Delay::new(Duration::from_millis(250)).await;
                let active = poll_bridge.clone().or_else(default_debug_bridge);
                if let Some(b) = active {
                    let next_v = b.state.version();
                    if next_v != *version.read() {
                        version.set(next_v);
                    }
                }
            }
        }
    });

    let snap = bridge
        .as_ref()
        .map(|b| b.state.snapshot())
        .unwrap_or_default();
    let send_cmd = {
        let bridge = bridge.clone();
        move |cmd: DebugCommand| {
            if let Some(b) = bridge.as_ref().cloned().or_else(default_debug_bridge)
            {
                b.commands.send(cmd);
            }
        }
    };

    let frame_us = snap.frame_time_us;
    let fps = if frame_us == 0 {
        0.0
    } else {
        1_000_000.0 / frame_us as f64
    };
    let ms = frame_us as f64 / 1000.0;
    let cpu_threads = snap.cpu_threads;
    let vram_mb = snap.vram_estimate_mb;

    let [cam_x, cam_y, cam_z] = snap.cam_pos;
    let yaw_deg = snap.yaw_deg;
    let pitch_deg = snap.pitch_deg;

    let node_count = snap.svo_node_count;
    let dirty = snap.svo_dirty_ranges;
    let max_depth = snap.svo_max_depth;
    let resolution = if max_depth > 0 { 1u64 << max_depth } else { 0 };
    let capacity = voxel_render::gpu::SVO_CAPACITY_NODES as u64;

    let seed = snap.world_seed;
    let active_preset = snap.world_preset;
    let preset_names = crate::world_preset_names();
    let active_preset_name = preset_names
        .get(active_preset as usize)
        .cloned()
        .unwrap_or_else(|| "?".to_string());

    let mut free_fly = use_signal(|| snap.free_fly);
    let mut neighbor_blend = use_signal(|| snap.neighbor_blend);
    let mut shadow_rays = use_signal(|| snap.shadow_rays);
    let mut reflection_rays = use_signal(|| snap.reflection_rays);
    let mut wireframe_en = use_signal(|| snap.wireframe_enabled);
    let mut depth = use_signal(|| snap.wireframe_depth);
    let mut occupied = use_signal(|| snap.wireframe_occupied_only);
    let mut lod_en = use_signal(|| snap.lod_enabled);
    let mut lod_thresh =
        use_signal(|| (snap.lod_threshold * 1000.0).round() as u32);
    let mut lod_soft =
        use_signal(|| (snap.lod_softness * 1000.0).round() as u32);
    let mut view_mode = use_signal(|| snap.debug_view_mode);

    rsx! {
        GlassPanel { title: "Debug".to_string(),
            div { class: "space-y-0.5 text-xs",
                TreeSection { label: "Performance".to_string(), default_open: true,
                    div { class: "flex justify-between text-white/70",
                        span { "FPS" }
                        span { class: "font-mono text-green-400", "{fps:.0}" }
                    }
                    div { class: "flex justify-between text-white/70",
                        span { "Frame" }
                        span { class: "font-mono", "{ms:.2} ms" }
                    }
                    div { class: "flex justify-between text-white/70",
                        span { "CPU threads" }
                        span { class: "font-mono", "{cpu_threads}" }
                    }
                    div { class: "flex justify-between text-white/70",
                        span { "VRAM est." }
                        span { class: "font-mono", "{vram_mb} MiB" }
                    }
                }

                TreeSection { label: "Camera".to_string(), default_open: true,
                    div { class: "grid grid-cols-2 gap-x-2 text-white/70",
                        span { "X" }
                        span { class: "font-mono text-right", "{cam_x:.1}" }
                        span { "Y" }
                        span { class: "font-mono text-right", "{cam_y:.1}" }
                        span { "Z" }
                        span { class: "font-mono text-right", "{cam_z:.1}" }
                        span { "Yaw" }
                        span { class: "font-mono text-right", "{yaw_deg:.1}°" }
                        span { "Pitch" }
                        span { class: "font-mono text-right", "{pitch_deg:.1}°" }
                    }
                    label { class: "flex items-center gap-2 cursor-pointer text-white/70 hover:text-white mt-1.5",
                        input {
                            r#type: "checkbox",
                            checked: *free_fly.read(),
                            onclick: {
                                let send_cmd = send_cmd.clone();
                                move |_| {
                                    let v = !*free_fly.read();
                                    free_fly.set(v);
                                    send_cmd(DebugCommand::SetFreeFly(v));
                                }
                            }
                        }
                        "Free Fly  (Q/E = up/down)"
                    }
                }

                TreeSection { label: "SVO / Geometry".to_string(), default_open: false,
                    div { class: "grid grid-cols-2 gap-x-2 text-white/70",
                        span { "Max Depth" }
                        span { class: "font-mono text-right", "{max_depth}" }
                        span { "Resolution" }
                        span { class: "font-mono text-right", "{resolution}³" }
                        span { "Nodes" }
                        span { class: "font-mono text-right", "{node_count} / {capacity}" }
                        span { "Dirty ranges" }
                        span { class: "font-mono text-right text-yellow-400", "{dirty}" }
                    }
                    div { class: "flex justify-between text-white/70 mt-1.5",
                        span { "Seed" }
                        span { class: "font-mono text-[10px] text-white/50", "{seed:#018X}" }
                    }
                }

                TreeSection { label: "Rendering".to_string(), default_open: true,
                    div { class: "flex flex-wrap gap-1 mb-1.5",
                        for (label, mode_id) in voxel_render::DebugViewMode::ALL {
                            button {
                                class: if *view_mode.read() == mode_id {
                                    "px-1.5 py-0.5 rounded bg-cyan-500/30 border border-cyan-400/60 text-white text-[10px]"
                                } else {
                                    "px-1.5 py-0.5 rounded bg-white/5 border border-white/10 text-white/60 hover:text-white text-[10px]"
                                },
                                onclick: {
                                    let send_cmd = send_cmd.clone();
                                    move |_| {
                                        view_mode.set(mode_id);
                                        send_cmd(DebugCommand::SetDebugViewMode(mode_id));
                                    }
                                },
                                "{label}"
                            }
                        }
                    }
                    TreeSection { label: "Ray March".to_string(), default_open: true,
                        label { class: "flex items-center gap-2 cursor-pointer text-white/70 hover:text-white",
                            input {
                                r#type: "checkbox",
                                checked: *neighbor_blend.read(),
                                onclick: {
                                    let send_cmd = send_cmd.clone();
                                    move |_| {
                                        let v = !*neighbor_blend.read();
                                        neighbor_blend.set(v);
                                        send_cmd(DebugCommand::SetNeighborBlend(v));
                                    }
                                }
                            }
                            "Neighbor Blend"
                        }
                        label { class: "flex items-center gap-2 cursor-pointer text-white/70 hover:text-white",
                            input {
                                r#type: "checkbox",
                                checked: *shadow_rays.read(),
                                onclick: {
                                    let send_cmd = send_cmd.clone();
                                    move |_| {
                                        let v = !*shadow_rays.read();
                                        shadow_rays.set(v);
                                        send_cmd(DebugCommand::SetShadowRays(v));
                                    }
                                }
                            }
                            "Shadow Rays"
                        }
                        label { class: "flex items-center gap-2 cursor-pointer text-white/70 hover:text-white",
                            input {
                                r#type: "checkbox",
                                checked: *reflection_rays.read(),
                                onclick: {
                                    let send_cmd = send_cmd.clone();
                                    move |_| {
                                        let v = !*reflection_rays.read();
                                        reflection_rays.set(v);
                                        send_cmd(DebugCommand::SetReflectionRays(v));
                                    }
                                }
                            }
                            "Reflections"
                        }
                        TreeSection { label: "LOD Cutoff".to_string(), default_open: true,
                            label { class: "flex items-center gap-2 cursor-pointer text-white/70 hover:text-white",
                                input {
                                    r#type: "checkbox",
                                    checked: *lod_en.read(),
                                    onclick: {
                                        let send_cmd = send_cmd.clone();
                                        move |_| {
                                            let v = !*lod_en.read();
                                            lod_en.set(v);
                                            send_cmd(DebugCommand::SetLodEnabled(v));
                                        }
                                    }
                                }
                                "Enable LOD"
                            }
                            div { class: "text-white/70 mt-1",
                                div { class: "flex justify-between",
                                    span { "Threshold (px)" }
                                    span { class: "font-mono", "{*lod_thresh.read() as f32 / 1000.0:.1}" }
                                }
                                RangeInput {
                                    min: 500,
                                    max: 64000,
                                    step: 500,
                                    value: *lod_thresh.read(),
                                    class: "w-full accent-yellow-400",
                                    oninput: {
                                        let send_cmd = send_cmd.clone();
                                        move |v| {
                                            lod_thresh.set(v);
                                            send_cmd(DebugCommand::SetLodThreshold(v as f32 / 1000.0));
                                        }
                                    }
                                }
                            }
                            div { class: "text-white/70 mt-1",
                                div { class: "flex justify-between",
                                    span { "Softness (px)" }
                                    span { class: "font-mono", "{*lod_soft.read() as f32 / 1000.0:.1}" }
                                }
                                RangeInput {
                                    min: 100,
                                    max: 8000,
                                    step: 100,
                                    value: *lod_soft.read(),
                                    class: "w-full accent-yellow-400",
                                    oninput: {
                                        let send_cmd = send_cmd.clone();
                                        move |v| {
                                            lod_soft.set(v);
                                            send_cmd(DebugCommand::SetLodSoftness(v as f32 / 1000.0));
                                        }
                                    }
                                }
                            }
                        }
                    }

                    TreeSection { label: "Wireframe".to_string(), default_open: false,
                        label { class: "flex items-center gap-2 cursor-pointer text-white/70 hover:text-white",
                            input {
                                r#type: "checkbox",
                                checked: *wireframe_en.read(),
                                onclick: {
                                    let send_cmd = send_cmd.clone();
                                    move |_| {
                                        let v = !*wireframe_en.read();
                                        wireframe_en.set(v);
                                        send_cmd(DebugCommand::SetWireframeEnabled(v));
                                    }
                                }
                            }
                            "Enable  (F3)"
                        }
                        div { class: "text-white/70",
                            div { class: "flex justify-between",
                                span { "Depth  (F4 / F5)" }
                                span { class: "font-mono", "{depth}" }
                            }
                            RangeInput {
                                min: 0,
                                max: 11,
                                step: 1,
                                value: *depth.read(),
                                class: "w-full accent-green-400",
                                oninput: {
                                    let send_cmd = send_cmd.clone();
                                    move |v| {
                                        depth.set(v);
                                        send_cmd(DebugCommand::SetWireframeDepth(v));
                                    }
                                }
                            }
                        }
                        label { class: "flex items-center gap-2 cursor-pointer text-white/70 hover:text-white",
                            input {
                                r#type: "checkbox",
                                checked: *occupied.read(),
                                onclick: {
                                    let send_cmd = send_cmd.clone();
                                    move |_| {
                                        let v = !*occupied.read();
                                        occupied.set(v);
                                        send_cmd(DebugCommand::SetWireframeOccupiedOnly(v));
                                    }
                                }
                            }
                            "Occupied Only  (F6)"
                        }
                    }
                }

                TreeSection { label: "World".to_string(), default_open: false,
                    div { class: "flex justify-between text-white/70 mb-1.5",
                        span { "Active" }
                        span { class: "font-mono text-cyan-400", "{active_preset_name}" }
                    }
                    div { class: "grid grid-cols-2 gap-1",
                        for (i, name) in preset_names.iter().enumerate() {
                            {
                                let idx = i as u32;
                                let name = name.clone();
                                let send_cmd = send_cmd.clone();
                                let cls = if idx == active_preset {
                                    "px-2 py-0.5 text-[10px] rounded bg-cyan-500/40 border border-cyan-400 text-white"
                                } else {
                                    "px-2 py-0.5 text-[10px] rounded bg-white/10 hover:bg-white/20 border border-white/20 text-white/60"
                                };
                                rsx! {
                                    button {
                                        class: "{cls}",
                                        onclick: move |_| { send_cmd(DebugCommand::SetWorldPreset(idx)); },
                                        "{name}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
