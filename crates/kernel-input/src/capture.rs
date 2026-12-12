//! Open pointer-capture priority chain ([`CaptureTargetId`], [`CaptureChain`]),
//! [`UiInputGate`], and claim-and-resolve [`PointerCaptureState`].

use bevy::prelude::*;

/// Input gate written by `ui-shell` and read by `kernel-input` (preserving
/// a strictly acyclic dependency graph: `ui-shell -> kernel-input`).
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiInputGate {
    /// `true` while the pointer hovers any `.ui-interactive` element.
    pub pointer_over_ui: bool,
    /// `true` while a DOM pointer drag started on a `.ui-interactive` element
    /// (cleared on `window` `pointerup` / `pointercancel`).
    pub pointer_dragging_ui: bool,
    /// `true` while a text input, `<select>`, or modal command palette owns
    /// keyboard focus.
    pub keyboard_captured: bool,
}

/// Open identifier for any pointer-capture consumer.
///
/// `kernel-input` defines only universal targets ([`Self::UI_WIDGET`],
/// [`Self::CAMERA_RIG`]); downstream crates and apps define their own
/// `const` targets (e.g. `GIZMO_HANDLE`, `VOXEL_TOOL`, `GRAPH_NODE_DRAG`,
/// `RTS_BOX_SELECT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CaptureTargetId(pub &'static str);

impl CaptureTargetId {
    pub const UI_WIDGET: Self = Self("kernel.ui_widget");
    pub const CAMERA_RIG: Self = Self("kernel.camera_rig");

    pub const fn const_eq(
        self,
        other: Self,
    ) -> bool {
        let a = self.0.as_bytes();
        let b = other.0.as_bytes();
        if a.len() != b.len() {
            return false;
        }
        let mut i = 0;
        while i < a.len() {
            if a[i] != b[i] {
                return false;
            }
            i += 1;
        }
        true
    }
}

/// Ordered pointer-capture priority chain (index 0 = highest priority).
#[derive(Clone, Copy, Debug)]
pub struct CaptureChain(pub &'static [CaptureTargetId]);

impl CaptureChain {
    /// Default fallback chain containing only kernel targets.
    pub const DEFAULT: Self =
        Self(&[CaptureTargetId::UI_WIDGET, CaptureTargetId::CAMERA_RIG]);

    /// Compile-time invariant check ensuring no [`CaptureTargetId`] appears twice.
    pub const fn validate(&self) {
        let mut i = 0;
        while i < self.0.len() {
            let mut j = i + 1;
            while j < self.0.len() {
                if self.0[i].const_eq(self.0[j]) {
                    panic!("duplicate CaptureTargetId in CaptureChain");
                }
                j += 1;
            }
            i += 1;
        }
    }

    /// Return priority rank (smaller = higher priority), or `None` if unlisted.
    pub fn rank(
        &self,
        target: CaptureTargetId,
    ) -> Option<usize> {
        self.0.iter().position(|t| *t == target)
    }
}

/// Active [`CaptureChain`] resource (apps may swap this per mode, e.g. FPS vs RTS).
#[derive(Resource, Clone, Copy, Debug)]
pub struct ActiveCaptureChain(pub CaptureChain);

impl Default for ActiveCaptureChain {
    fn default() -> Self {
        Self(CaptureChain::DEFAULT)
    }
}

/// Per-frame claim-and-resolve pointer capture state.
#[derive(Resource, Default, Debug)]
pub struct PointerCaptureState {
    /// Current owner of the active pointer drag, if any.
    pub owner: Option<CaptureTargetId>,
    /// Mouse button that initiated the current capture (if mouse-initiated).
    pub button: Option<MouseButton>,
    proposals: Vec<(CaptureTargetId, MouseButton)>,
}

impl PointerCaptureState {
    /// Propose a capture target during [`crate::InputSet::ProposeCapture`].
    pub fn propose(
        &mut self,
        target: CaptureTargetId,
        button: MouseButton,
    ) {
        self.proposals.push((target, button));
    }

    /// Returns `true` if `target` currently owns pointer capture.
    pub fn is_owned_by(
        &self,
        target: CaptureTargetId,
    ) -> bool {
        self.owner == Some(target)
    }

    /// Immediately release any active capture and discard pending proposals.
    pub fn clear(&mut self) {
        self.owner = None;
        self.button = None;
        self.proposals.clear();
    }

    /// Resolve proposals against `chain` and release capture when the captured
    /// button is no longer held (or when a UI DOM drag finishes).
    pub fn resolve(
        &mut self,
        chain: &CaptureChain,
        mouse_buttons: &ButtonInput<MouseButton>,
        ui_gate: &UiInputGate,
    ) {
        // Release existing owner when its button / DOM drag ends.
        if let Some(owner) = self.owner {
            if owner == CaptureTargetId::UI_WIDGET {
                let btn_held = self
                    .button
                    .is_some_and(|b| mouse_buttons.pressed(b));
                if !ui_gate.pointer_dragging_ui && !btn_held {
                    self.owner = None;
                    self.button = None;
                }
            } else if let Some(btn) = self.button {
                if !mouse_buttons.pressed(btn) {
                    self.owner = None;
                    self.button = None;
                }
            }
        }

        // If no owner is locked yet, pick the highest-priority proposal in `chain`.
        if self.owner.is_none() && !self.proposals.is_empty() {
            let winner = self
                .proposals
                .iter()
                .filter_map(|&(target, btn)| {
                    chain.rank(target).map(|rank| (rank, target, btn))
                })
                .min_by_key(|(rank, _, _)| *rank);
            if let Some((_, target, btn)) = winner {
                self.owner = Some(target);
                self.button = Some(btn);
            }
        }

        self.proposals.clear();
    }
}
