//! Unified cross-platform [`PointerLockController`] (Native `CursorOptions` +
//! defensive `wasm32` `web_sys` wrapper).

use bevy::prelude::*;
#[cfg(not(target_arch = "wasm32"))]
use bevy::window::{
    CursorGrabMode,
    CursorOptions,
    PrimaryWindow,
};

/// Cross-platform pointer lock state & request controller.
///
/// Only `PLAY` mode profiles should call [`Self::request_lock`]; `EDIT` mode
/// profiles must never request pointer lock.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerLockController {
    /// Whether the active app mode wants pointer lock enabled.
    pub desired_locked: bool,
    /// Ground-truth pointer lock state (synced from OS / browser each frame).
    pub is_locked: bool,
}

impl PointerLockController {
    pub fn request_lock(&mut self) {
        self.desired_locked = true;
    }

    pub fn release_lock(&mut self) {
        self.desired_locked = false;
    }
}

/// Synchronize [`PointerLockController`] with the platform window / browser canvas.
#[cfg(not(target_arch = "wasm32"))]
pub fn sync_pointer_lock(
    mut controller: ResMut<PointerLockController>,
    mut windows: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let Ok(mut cursor) = windows.single_mut() else {
        controller.is_locked = false;
        return;
    };

    if controller.desired_locked {
        if cursor.grab_mode != CursorGrabMode::Locked {
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
        }
        controller.is_locked = cursor.grab_mode == CursorGrabMode::Locked;
    } else {
        if cursor.grab_mode != CursorGrabMode::None {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        }
        controller.is_locked = false;
    }
}

/// Synchronize [`PointerLockController`] with `#bevy-canvas` on `wasm32`.
/// Defensively ignores missing elements or browser user-gesture cooldown errors
/// and always reads `document.pointer_lock_element().is_some()` as ground truth.
#[cfg(target_arch = "wasm32")]
pub fn sync_pointer_lock(mut controller: ResMut<PointerLockController>) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        controller.is_locked = false;
        return;
    };

    let currently_locked = doc.pointer_lock_element().is_some();

    if controller.desired_locked && !currently_locked {
        if let Some(el) = doc.get_element_by_id("bevy-canvas") {
            el.request_pointer_lock();
        }
    } else if !controller.desired_locked && currently_locked {
        doc.exit_pointer_lock();
    }

    // Re-read ground truth; if browser externally exited lock (Esc), clear desired.
    let now_locked = doc.pointer_lock_element().is_some();
    if controller.is_locked && !now_locked {
        controller.desired_locked = false;
    }
    controller.is_locked = now_locked;
}
