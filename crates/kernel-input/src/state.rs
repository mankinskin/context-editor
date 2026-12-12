//! Per-frame and `FixedUpdate`-latched action state ([`ActionState`]),
//! analog [`AxisState`], and [`ActiveProfile`].

use std::{
    collections::HashSet,
    hash::Hash,
};

use bevy::prelude::*;

use crate::keymap::{
    KeymapProfile,
    ResolvedProfile,
};

/// Action state with dual `Update` and `FixedUpdate` edge buffers so discrete
/// presses are never missed by fixed-timestep gameplay/physics systems.
#[derive(Resource, Debug, Clone)]
pub struct ActionState<A: Copy + Eq + Hash + Send + Sync + 'static> {
    pressed: HashSet<A>,
    just_pressed_frame: HashSet<A>,
    just_released_frame: HashSet<A>,
    just_pressed_fixed: HashSet<A>,
}

impl<A: Copy + Eq + Hash + Send + Sync + 'static> Default for ActionState<A> {
    fn default() -> Self {
        Self {
            pressed: HashSet::new(),
            just_pressed_frame: HashSet::new(),
            just_released_frame: HashSet::new(),
            just_pressed_fixed: HashSet::new(),
        }
    }
}

impl<A: Copy + Eq + Hash + Send + Sync + 'static> ActionState<A> {
    /// Returns `true` while `action` is held during the current frame.
    pub fn pressed(
        &self,
        action: A,
    ) -> bool {
        self.pressed.contains(&action)
    }

    /// Returns `true` on the single render frame `action` transitioned to pressed.
    pub fn just_pressed(
        &self,
        action: A,
    ) -> bool {
        self.just_pressed_frame.contains(&action)
    }

    /// Returns `true` on the single render frame `action` transitioned to released.
    pub fn just_released(
        &self,
        action: A,
    ) -> bool {
        self.just_released_frame.contains(&action)
    }

    /// Returns `true` in `FixedUpdate` if `action` was pressed since the last
    /// `FixedPostUpdate` clear.
    pub fn just_pressed_fixed(
        &self,
        action: A,
    ) -> bool {
        self.just_pressed_fixed.contains(&action)
    }

    /// Update state from the new frame's set of active actions.
    pub fn update_from_active(
        &mut self,
        next_pressed: HashSet<A>,
        next_just_pressed: HashSet<A>,
    ) {
        self.just_pressed_frame.clear();
        self.just_released_frame.clear();

        for &a in &next_pressed {
            if !self.pressed.contains(&a) {
                self.just_pressed_frame.insert(a);
                self.just_pressed_fixed.insert(a);
            }
        }
        for &a in &next_just_pressed {
            self.just_pressed_frame.insert(a);
            self.just_pressed_fixed.insert(a);
        }
        for &a in &self.pressed {
            if !next_pressed.contains(&a) {
                self.just_released_frame.insert(a);
            }
        }
        self.pressed = next_pressed;
    }

    /// Clear `FixedUpdate` edge latches (called in `FixedPostUpdate`).
    pub fn clear_fixed_latches(&mut self) {
        self.just_pressed_fixed.clear();
    }

    /// Clear all held and edge states (called on focus loss or profile switch).
    pub fn clear_all(&mut self) {
        self.pressed.clear();
        self.just_pressed_frame.clear();
        self.just_released_frame.clear();
        self.just_pressed_fixed.clear();
    }
}

/// Normalized analog movement, look, and scroll-zoom state updated every `PreUpdate`.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct AxisState {
    /// Normalized WASD / Arrow movement in camera/character XZ plane
    /// (`x` = right/left, `y` = forward/backward).
    pub move_2d: Vec2,
    /// Vertical fly axis (`+1.0` FlyUp, `-1.0` FlyDown).
    pub vertical: f32,
    /// Pointer look delta in pixels for the current frame (only populated when
    /// `CAMERA_RIG` owns capture or pointer lock is active).
    pub look_delta: Vec2,
    /// Scroll wheel zoom delta (only populated when `!ui_gate.pointer_over_ui`
    /// and `capture.owner != Some(CaptureTargetId::UI_WIDGET)`).
    pub zoom_delta: f32,
}

impl AxisState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Currently active [`ResolvedProfile`] for an app's action type `A`.
#[derive(Resource, Clone, Debug)]
pub struct ActiveProfile<A: Copy + Eq + Send + Sync + 'static> {
    pub profile: ResolvedProfile<A>,
    last_profile_id: &'static str,
}

impl<A: Copy + Eq + Send + Sync + 'static> ActiveProfile<A> {
    pub fn from_static(profile: &KeymapProfile<A>) -> Self {
        Self {
            profile: ResolvedProfile::from_static(profile),
            last_profile_id: profile.id,
        }
    }

    /// Switch to a new static profile. Returns `true` if the profile ID changed.
    pub fn set_static(
        &mut self,
        profile: &KeymapProfile<A>,
    ) -> bool {
        if self.profile.id == profile.id {
            return false;
        }
        self.profile = ResolvedProfile::from_static(profile);
        true
    }

    /// Returns `true` (and updates tracking) if the active profile ID changed
    /// since the last check.
    pub(crate) fn take_profile_changed(&mut self) -> bool {
        if self.last_profile_id != self.profile.id {
            self.last_profile_id = self.profile.id;
            true
        } else {
            false
        }
    }
}
