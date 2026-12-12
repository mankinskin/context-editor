//! Composable `AppAction` sub-domains, layered keymap profiles, `const fn`
//! collision validation, and fallible runtime rebinding.

use std::hash::Hash;

use crate::chord::KeyChord;

/// Reusable global UI / workbench actions shared across all apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlobalAction {
    OpenCommandPalette,
    Undo,
    Redo,
    ToggleMode,
    CloseModal,
    ConfirmModal,
}

/// Reusable camera / character movement actions shared across all apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CameraAction {
    MoveForward,
    MoveBackward,
    MoveLeft,
    MoveRight,
    FlyUp,
    FlyDown,
    Sprint,
    Jump,
    LookHold,
    LookLock,
    OrbitHold,
    PanHold,
    ZoomIn,
    ZoomOut,
    FocusSelection,
}

/// Single-source-of-truth metadata for an action (consumed by `ActionButton`,
/// `HintBar`, and `CommandPalette`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

/// Implemented by every app's unified action enum (`LevelEditorAction`,
/// `GraphEditorAction`, `StrategyRpgAction`).
pub trait AppAction: Copy + Eq + Hash + Send + Sync + 'static {
    fn meta(self) -> ActionMeta;
    fn as_global(self) -> Option<GlobalAction>;
    fn as_camera(self) -> Option<CameraAction>;
}

/// Whether a binding represents a discrete tap or a continuous hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind {
    Press,
    Hold,
}

/// Single chord-to-action binding inside a [`KeymapLayer`].
#[derive(Clone, Copy, Debug)]
pub struct KeyBinding<A: Copy> {
    pub chord: KeyChord,
    pub action: A,
    pub trigger: TriggerKind,
    /// When `true`, intentionally shadows a colliding binding in a lower-priority
    /// layer of the same [`KeymapProfile`].
    pub override_lower: bool,
}

impl<A: Copy> KeyBinding<A> {
    pub const fn press(
        chord: KeyChord,
        action: A,
    ) -> Self {
        Self {
            chord,
            action,
            trigger: TriggerKind::Press,
            override_lower: false,
        }
    }

    pub const fn hold(
        chord: KeyChord,
        action: A,
    ) -> Self {
        Self {
            chord,
            action,
            trigger: TriggerKind::Hold,
            override_lower: false,
        }
    }

    pub const fn with_override(mut self) -> Self {
        self.override_lower = true;
        self
    }
}

/// Named group of bindings (e.g. `LAYER_GLOBAL`, `LAYER_EDIT_FREEFLY`).
#[derive(Clone, Copy, Debug)]
pub struct KeymapLayer<A: Copy + 'static> {
    pub id: &'static str,
    pub bindings: &'static [KeyBinding<A>],
}

/// Stacked set of [`KeymapLayer`]s ordered from **lowest** to **highest** priority.
#[derive(Clone, Copy, Debug)]
pub struct KeymapProfile<A: Copy + 'static> {
    pub id: &'static str,
    pub layers: &'static [&'static KeymapLayer<A>],
}

impl<A: Copy + 'static> KeymapProfile<A> {
    /// Compile-time invariant check invoked via `const _: () = PROFILE.validate();`.
    ///
    /// Panics at compile time if:
    /// 1. Any two bindings within the same layer have colliding chords.
    /// 2. A higher-priority layer collides with a lower-priority layer without
    ///    explicitly setting `override_lower: true`.
    pub const fn validate(&self) {
        let mut li = 0;
        while li < self.layers.len() {
            let layer = self.layers[li];

            // 1. Intra-layer duplicate / overlap check (always forbidden).
            let mut bi = 0;
            while bi < layer.bindings.len() {
                let mut bj = bi + 1;
                while bj < layer.bindings.len() {
                    if layer.bindings[bi]
                        .chord
                        .collides_with(layer.bindings[bj].chord)
                    {
                        panic!("duplicate or overlapping key chord within same KeymapLayer");
                    }
                    bj += 1;
                }
                bi += 1;
            }

            // 2. Cross-layer collision check against all lower-priority layers.
            let mut lower_idx = 0;
            while lower_idx < li {
                let lower = self.layers[lower_idx];
                let mut hi_b = 0;
                while hi_b < layer.bindings.len() {
                    let mut lo_b = 0;
                    while lo_b < lower.bindings.len() {
                        if layer.bindings[hi_b]
                            .chord
                            .collides_with(lower.bindings[lo_b].chord)
                            && !layer.bindings[hi_b].override_lower
                        {
                            panic!("cross-layer key chord collision without override_lower: true");
                        }
                        lo_b += 1;
                    }
                    hi_b += 1;
                }
                lower_idx += 1;
            }

            li += 1;
        }
    }
}

impl<A: Copy + Eq + 'static> KeymapProfile<A> {
    /// Format the highest-priority active shortcut badge for `action`, if bound.
    pub fn shortcut_label(
        &self,
        action: A,
    ) -> Option<String> {
        for layer in self.layers.iter().rev() {
            for binding in layer.bindings {
                if binding.action == action {
                    return Some(binding.chord.format_badge());
                }
            }
        }
        None
    }
}

/// User-supplied runtime rebinding overrides (keyed by [`ActionMeta::id`]).
#[derive(Clone, Debug, Default)]
pub struct KeymapOverrides {
    pub bindings: Vec<(&'static str, KeyChord)>,
}

/// Conflict returned by [`apply_overrides`] when a runtime rebind collides with
/// another binding in the same profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeymapConflict {
    pub action_id: &'static str,
    pub conflicting_action_id: &'static str,
    pub chord: KeyChord,
}

/// Runtime-resolved flat list of bindings (ordered highest → lowest priority).
#[derive(Clone, Debug)]
pub struct ResolvedProfile<A: Copy> {
    pub id: &'static str,
    /// Ordered highest-priority layer first.
    pub bindings: Vec<KeyBinding<A>>,
}

impl<A: Copy + Eq> ResolvedProfile<A> {
    pub fn from_static(profile: &KeymapProfile<A>) -> Self {
        let mut bindings = Vec::new();
        for layer in profile.layers.iter().rev() {
            bindings.extend_from_slice(layer.bindings);
        }
        Self {
            id: profile.id,
            bindings,
        }
    }

    pub fn shortcut_label(
        &self,
        action: A,
    ) -> Option<String> {
        self.bindings
            .iter()
            .find(|b| b.action == action)
            .map(|b| b.chord.format_badge())
    }
}

/// Merge runtime [`KeymapOverrides`] onto a validated static [`KeymapProfile`].
/// Never panics — returns `Err(KeymapConflict)` if an override collides with a
/// different action's binding in the same profile.
pub fn apply_overrides<A: AppAction>(
    base: &KeymapProfile<A>,
    overrides: &KeymapOverrides,
) -> Result<ResolvedProfile<A>, KeymapConflict> {
    let mut resolved = ResolvedProfile::from_static(base);
    for &(action_id, new_chord) in &overrides.bindings {
        // Check for collision against any binding belonging to a different action.
        for existing in &resolved.bindings {
            let existing_id = existing.action.meta().id;
            if existing_id != action_id && existing.chord.collides_with(new_chord)
            {
                return Err(KeymapConflict {
                    action_id,
                    conflicting_action_id: existing_id,
                    chord: new_chord,
                });
            }
        }
        for binding in &mut resolved.bindings {
            if binding.action.meta().id == action_id {
                binding.chord = new_chord;
            }
        }
    }
    Ok(resolved)
}
