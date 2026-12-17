//! App-agnostic 3D-to-2D screen-space overlay layer ([`ProjectedOverlayLayer`])
//! with quantized projection and deadband diffing to prevent Vello CPU
//! rasterization wakes on sub-pixel camera jitter.

use bevy::prelude::{
    Camera,
    GlobalTransform,
    Vec2,
    Vec3,
};
use dioxus::prelude::*;

/// Maximum number of projected badges rendered by default.
pub const DEFAULT_MAX_PROJECTED_BADGES: usize = 32;

/// Semantic color tone for projected screen-space badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectedTone {
    Neutral,
    Good,
    Warn,
    Danger,
    Accent,
}

impl ProjectedTone {
    fn css_class(self) -> &'static str {
        match self {
            Self::Neutral => "ui-projected-tone-neutral border-slate-500/70 bg-slate-900/90 text-slate-100",
            Self::Good => "ui-projected-tone-good border-emerald-400/70 bg-emerald-950/90 text-emerald-100",
            Self::Warn => "ui-projected-tone-warn border-amber-400/70 bg-amber-950/90 text-amber-100",
            Self::Danger => "ui-projected-tone-danger border-rose-400/70 bg-rose-950/90 text-rose-100",
            Self::Accent => "ui-projected-tone-accent border-sky-400/70 bg-sky-950/90 text-sky-100",
        }
    }

    fn fill_class(self) -> &'static str {
        match self {
            Self::Neutral => "bg-slate-400",
            Self::Good => "bg-emerald-400",
            Self::Warn => "bg-amber-400",
            Self::Danger => "bg-rose-400",
            Self::Accent => "bg-sky-400",
        }
    }
}

/// Visual payload for a projected screen-space badge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectedBadgeKind {
    Progress {
        label: String,
        current: u32,
        total: u32,
        tone: ProjectedTone,
    },
    Pill {
        text: String,
        tone: ProjectedTone,
    },
    Prompt {
        key_hint: String,
        action_label: String,
    },
}

/// Single 3D-projected badge positioned in quantized screen pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectedBadge {
    pub id: String,
    pub x_px: i32,
    pub y_px: i32,
    pub kind: ProjectedBadgeKind,
}

/// Clip a projected screen coordinate against `ndc_z` (`[0.0, 1.0]`) and
/// `viewport_size`, then quantize `(x, y)` to multiples of `grid_px.max(2)`
/// so sub-pixel jitter does not mutate `PartialEq` snapshots.
pub fn quantize_and_clip_projection(
    screen_pos: Vec2,
    ndc_z: f32,
    viewport_size: Vec2,
    grid_px: i32,
) -> Option<(i32, i32)> {
    if !ndc_z.is_finite()
        || !(0.0..=1.0).contains(&ndc_z)
        || !screen_pos.x.is_finite()
        || !screen_pos.y.is_finite()
        || viewport_size.x <= 0.0
        || viewport_size.y <= 0.0
    {
        return None;
    }
    if screen_pos.x < 0.0
        || screen_pos.x > viewport_size.x
        || screen_pos.y < 0.0
        || screen_pos.y > viewport_size.y
    {
        return None;
    }
    let g = grid_px.max(2);
    let qx = (screen_pos.x.round() as i32 / g) * g;
    let qy = (screen_pos.y.round() as i32 / g) * g;
    Some((qx, qy))
}

/// Project a 3D `world_pos` to quantized 2D viewport coordinates, returning
/// `None` if the point is behind the camera or outside `viewport_size`.
pub fn project_world_to_screen_quantized(
    camera: &Camera,
    cam_tf: &GlobalTransform,
    world_pos: Vec3,
    viewport_size: Vec2,
    grid_px: i32,
) -> Option<(i32, i32)> {
    if (world_pos - cam_tf.translation()).dot(*cam_tf.forward()) <= 0.05 {
        return None;
    }
    let ndc = camera.world_to_ndc(cam_tf, world_pos)?;
    let screen_pos = camera.world_to_viewport(cam_tf, world_pos).ok()?;
    quantize_and_clip_projection(screen_pos, ndc.z, viewport_size, grid_px)
}

/// Returns `true` only if badge count, IDs, kinds, or positions changed by at
/// least `deadband_px` (or `> 0` when `deadband_px <= 0`).
pub fn badges_meaningfully_changed(
    prev: &[ProjectedBadge],
    next: &[ProjectedBadge],
    deadband_px: i32,
) -> bool {
    if prev.len() != next.len() {
        return true;
    }
    prev.iter().zip(next.iter()).any(|(a, b)| {
        if a.id != b.id || a.kind != b.kind {
            return true;
        }
        let dx = (a.x_px - b.x_px).abs();
        let dy = (a.y_px - b.y_px).abs();
        if deadband_px <= 0 {
            dx > 0 || dy > 0
        } else {
            dx >= deadband_px || dy >= deadband_px
        }
    })
}

/// Strictly click-through 3D-to-2D floating badge overlay.
///
/// Neither the root container nor any badge carries `.ui-interactive`,
/// `.pointer-events-auto`, or `.glass-panel` so 3D clicks and marquee drags
/// pass straight through to the viewport.
#[component]
pub fn ProjectedOverlayLayer(
    #[props(default)] id: Option<String>,
    badges: Vec<ProjectedBadge>,
    #[props(default = DEFAULT_MAX_PROJECTED_BADGES)] max_badges: usize,
) -> Element {
    rsx! {
        div {
            id: id.unwrap_or_default(),
            class: "ui-projected-overlay-layer fixed inset-0 overflow-hidden pointer-events-none select-none",
            style: "pointer-events: none; user-select: none;",
            for badge in badges.into_iter().take(max_badges) {
                div {
                    key: "{badge.id}",
                    class: "ui-projected-badge pointer-events-none select-none",
                    style: "position: absolute; left: {badge.x_px}px; top: {badge.y_px}px; transform: translate(-50%, -100%); pointer-events: none; user-select: none;",
                    match badge.kind {
                        ProjectedBadgeKind::Progress { label, current, total, tone } => {
                            let pct = if total == 0 {
                                0
                            } else {
                                ((current.min(total) as u64 * 100) / total as u64) as u32
                            };
                            let tone_cls = tone.css_class();
                            let fill_cls = tone.fill_class();
                            rsx! {
                                div {
                                    class: "ui-projected-progress px-2 py-1 rounded border text-[11px] font-mono tabular-nums {tone_cls}",
                                    style: "pointer-events: none; user-select: none;",
                                    div { class: "flex items-center justify-between gap-2",
                                        span { "{label}" }
                                        span { "{current}/{total}" }
                                    }
                                    div { class: "ui-projected-progress-bar mt-0.5 h-1 w-24 rounded bg-black/50 overflow-hidden",
                                        div {
                                            class: "ui-projected-progress-fill h-full {fill_cls}",
                                            style: "width: {pct}%; pointer-events: none;",
                                        }
                                    }
                                }
                            }
                        }
                        ProjectedBadgeKind::Pill { text, tone } => {
                            let tone_cls = tone.css_class();
                            rsx! {
                                span {
                                    class: "ui-projected-pill px-2 py-0.5 rounded-full border text-[11px] font-mono {tone_cls}",
                                    style: "pointer-events: none; user-select: none;",
                                    "{text}"
                                }
                            }
                        }
                        ProjectedBadgeKind::Prompt { key_hint, action_label } => {
                            rsx! {
                                div {
                                    class: "ui-projected-prompt inline-flex items-center gap-1.5 px-2 py-0.5 rounded border border-slate-500/80 bg-slate-950/90 text-slate-100 text-[11px]",
                                    style: "pointer-events: none; user-select: none;",
                                    span { class: "ui-projected-key px-1 rounded bg-amber-400/20 border border-amber-300/40 font-mono text-[10px] text-amber-200",
                                        "[{key_hint}]"
                                    }
                                    span { "{action_label}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pill_badge(
        id: &str,
        x_px: i32,
        y_px: i32,
        text: &str,
    ) -> ProjectedBadge {
        ProjectedBadge {
            id: id.to_string(),
            x_px,
            y_px,
            kind: ProjectedBadgeKind::Pill {
                text: text.to_string(),
                tone: ProjectedTone::Neutral,
            },
        }
    }

    #[test]
    fn quantize_and_clip_rejects_behind_camera_and_offscreen() {
        let viewport = Vec2::new(1280.0, 720.0);

        // Behind camera / invalid NDC depth.
        assert_eq!(
            quantize_and_clip_projection(Vec2::new(400.0, 300.0), -0.1, viewport, 4),
            None
        );
        assert_eq!(
            quantize_and_clip_projection(Vec2::new(400.0, 300.0), 1.05, viewport, 4),
            None
        );

        // Off-screen coordinates.
        assert_eq!(
            quantize_and_clip_projection(Vec2::new(-1.0, 300.0), 0.5, viewport, 4),
            None
        );
        assert_eq!(
            quantize_and_clip_projection(Vec2::new(1281.0, 300.0), 0.5, viewport, 4),
            None
        );
        assert_eq!(
            quantize_and_clip_projection(Vec2::new(400.0, 721.0), 0.5, viewport, 4),
            None
        );
    }

    #[test]
    fn quantize_and_clip_quantizes_to_grid_multiples() {
        let viewport = Vec2::new(1280.0, 720.0);
        // grid_px = 4 -> 103.6 rounds to 104 -> (104 / 4) * 4 = 104; 201.9 rounds to 202 -> (202 / 4) * 4 = 200.
        assert_eq!(
            quantize_and_clip_projection(Vec2::new(103.6, 201.9), 0.5, viewport, 4),
            Some((104, 200))
        );
        // grid_px < 2 is clamped to 2.
        assert_eq!(
            quantize_and_clip_projection(Vec2::new(15.4, 21.4), 0.5, viewport, 1),
            Some((14, 20))
        );
    }

    #[test]
    fn badges_meaningfully_changed_respects_deadband_and_content() {
        let prev = vec![pill_badge("b1", 100, 200, "Timber")];

        // Sub-deadband jitter (< 4px) is ignored.
        let jitter = vec![pill_badge("b1", 102, 203, "Timber")];
        assert!(!badges_meaningfully_changed(&prev, &jitter, 4));

        // Movement >= deadband_px triggers update.
        let moved = vec![pill_badge("b1", 104, 200, "Timber")];
        assert!(badges_meaningfully_changed(&prev, &moved, 4));

        // Same position, different kind/text triggers update.
        let reworded = vec![pill_badge("b1", 100, 200, "Stone")];
        assert!(badges_meaningfully_changed(&prev, &reworded, 4));

        // Different ID or count triggers update.
        let renamed = vec![pill_badge("b2", 100, 200, "Timber")];
        assert!(badges_meaningfully_changed(&prev, &renamed, 4));
        assert!(badges_meaningfully_changed(&prev, &[], 4));
    }
}
