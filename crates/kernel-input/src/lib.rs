//! `kernel-input` — Standalone layered compile-time-verified keymaps, open
//! pointer-capture priority chain, focus-loss flushing, normalized analog axes,
//! cross-platform pointer lock, and `FixedUpdate`-safe input latching.
//!
//! Strictly standalone: zero dependency on `ui-shell` or `kernel-introspect`.

pub mod capture;
pub mod chord;
pub mod keymap;
pub mod pointer_lock;
pub mod state;

use std::{
    collections::HashSet,
    marker::PhantomData,
};

use bevy::{
    input::mouse::{
        AccumulatedMouseMotion,
        MouseScrollUnit,
        MouseWheel,
    },
    prelude::*,
    window::WindowFocused,
};

pub use capture::{
    ActiveCaptureChain,
    CaptureChain,
    CaptureTargetId,
    PointerCaptureState,
    UiInputGate,
};
pub use chord::{
    InputCode,
    Key,
    KeyChord,
    ModifierMatch,
    Modifiers,
    MouseBtn,
};
pub use keymap::{
    apply_overrides,
    ActionMeta,
    AppAction,
    CameraAction,
    GlobalAction,
    KeyBinding,
    KeymapConflict,
    KeymapLayer,
    KeymapOverrides,
    KeymapProfile,
    ResolvedProfile,
    TriggerKind,
};
pub use pointer_lock::{
    sync_pointer_lock,
    PointerLockController,
};
pub use state::{
    ActionState,
    ActiveProfile,
    AxisState,
};

/// Ordered `PreUpdate` system sets for deterministic capture & keymap evaluation.
#[derive(SystemSet, Debug, Hash, PartialEq, Eq, Clone)]
pub enum InputSet {
    /// Flush held state on window focus loss or profile transitions.
    Flush,
    /// Subsystems (`ui-shell`, `camera_rig`, app tools/gizmos) propose pointer capture.
    ProposeCapture,
    /// `kernel-input` resolves capture proposals against [`ActiveCaptureChain`].
    ResolveCapture,
    /// `kernel-input` evaluates the active [`KeymapProfile`] and updates [`AxisState`].
    Evaluate,
}

/// Marker resource preventing duplicate registration of [`KernelInputCorePlugin`].
#[derive(Resource, Default)]
struct KernelInputCoreInitialized;

/// Idempotent non-generic core plugin that initializes shared input resources
/// (`UiInputGate`, `ActiveCaptureChain`, `PointerCaptureState`, `AxisState`,
/// `ActionState<GlobalAction>`, `ActionState<CameraAction>`, `PointerLockController`).
///
/// Safe to add from both `editor-tools` and `KernelInputPlugin<A>` so apps that
/// do not define a custom [`AppAction`] never panic on missing resources.
pub struct KernelInputCorePlugin;

impl Plugin for KernelInputCorePlugin {
    fn is_unique(&self) -> bool {
        false
    }

    fn build(
        &self,
        app: &mut App,
    ) {
        if app.world().contains_resource::<KernelInputCoreInitialized>() {
            return;
        }
        app.init_resource::<KernelInputCoreInitialized>();
        app.init_resource::<UiInputGate>();
        app.init_resource::<ActiveCaptureChain>();
        app.init_resource::<PointerCaptureState>();
        app.init_resource::<AxisState>();
        app.init_resource::<ActionState<GlobalAction>>();
        app.init_resource::<ActionState<CameraAction>>();
        app.init_resource::<PointerLockController>();

        app.configure_sets(
            PreUpdate,
            (
                InputSet::Flush,
                InputSet::ProposeCapture,
                InputSet::ResolveCapture,
                InputSet::Evaluate,
            )
                .chain()
                .after(bevy::input::InputSystems),
        );

        app.add_systems(
            PreUpdate,
            flush_core_on_focus_loss.in_set(InputSet::Flush),
        );
        app.add_systems(
            PreUpdate,
            resolve_pointer_capture.in_set(InputSet::ResolveCapture),
        );
        app.add_systems(
            PreUpdate,
            sync_pointer_lock.after(InputSet::Evaluate),
        );
        app.add_systems(FixedPostUpdate, clear_core_fixed_latches);
    }
}

/// Generic per-app input plugin binding an app's unified [`AppAction`] enum,
/// initial [`KeymapProfile`], and [`CaptureChain`].
pub struct KernelInputPlugin<A: AppAction> {
    initial_profile: &'static KeymapProfile<A>,
    initial_chain: CaptureChain,
    _marker: PhantomData<A>,
}

impl<A: AppAction> KernelInputPlugin<A> {
    pub fn new(
        initial_profile: &'static KeymapProfile<A>,
        initial_chain: CaptureChain,
    ) -> Self {
        Self {
            initial_profile,
            initial_chain,
            _marker: PhantomData,
        }
    }
}

impl<A: AppAction> Plugin for KernelInputPlugin<A> {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins(KernelInputCorePlugin);
        app.insert_resource(ActiveCaptureChain(self.initial_chain));
        app.insert_resource(ActiveProfile::from_static(self.initial_profile));
        app.init_resource::<ActionState<A>>();

        app.add_systems(
            PreUpdate,
            flush_app_on_focus_or_profile_change::<A>.in_set(InputSet::Flush),
        );
        app.add_systems(
            PreUpdate,
            evaluate_keymap_profile::<A>.in_set(InputSet::Evaluate),
        );
        app.add_systems(FixedPostUpdate, clear_app_fixed_latches::<A>);
    }
}

// ---------------------------------------------------------------------------
// Core & generic systems
// ---------------------------------------------------------------------------

fn read_live_modifiers(keys: &ButtonInput<KeyCode>) -> Modifiers {
    let mut mods = Modifiers::NONE;
    if keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight)
    {
        mods = mods.union(Modifiers::CTRL);
    }
    if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        mods = mods.union(Modifiers::SHIFT);
    }
    if keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight) {
        mods = mods.union(Modifiers::ALT);
    }
    if keys.pressed(KeyCode::SuperLeft) || keys.pressed(KeyCode::SuperRight) {
        mods = mods.union(Modifiers::META);
    }
    mods
}

fn flush_core_on_focus_loss(
    mut focus_events: MessageReader<WindowFocused>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse_buttons: ResMut<ButtonInput<MouseButton>>,
    mut capture: ResMut<PointerCaptureState>,
    mut axes: ResMut<AxisState>,
    mut global_state: ResMut<ActionState<GlobalAction>>,
    mut cam_state: ResMut<ActionState<CameraAction>>,
    mut pointer_lock: ResMut<PointerLockController>,
) {
    let lost_focus = focus_events.read().any(|e| !e.focused);
    if lost_focus {
        keys.reset_all();
        mouse_buttons.reset_all();
        capture.clear();
        axes.reset();
        global_state.clear_all();
        cam_state.clear_all();
        pointer_lock.release_lock();
    } else if keys.just_pressed(KeyCode::Escape) {
        capture.clear();
        pointer_lock.release_lock();
    }
}

fn flush_app_on_focus_or_profile_change<A: AppAction>(
    mut focus_events: MessageReader<WindowFocused>,
    mut active_profile: ResMut<ActiveProfile<A>>,
    mut app_state: ResMut<ActionState<A>>,
    mut global_state: ResMut<ActionState<GlobalAction>>,
    mut cam_state: ResMut<ActionState<CameraAction>>,
    mut axes: ResMut<AxisState>,
    mut capture: ResMut<PointerCaptureState>,
) {
    let lost_focus = focus_events.read().any(|e| !e.focused);
    let profile_changed = active_profile.take_profile_changed();
    if lost_focus || profile_changed {
        app_state.clear_all();
        global_state.clear_all();
        cam_state.clear_all();
        axes.reset();
        capture.clear();
    }
}

fn resolve_pointer_capture(
    chain: Res<ActiveCaptureChain>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    ui_gate: Res<UiInputGate>,
    mut capture: ResMut<PointerCaptureState>,
) {
    if ui_gate.pointer_dragging_ui {
        capture.propose(CaptureTargetId::UI_WIDGET, MouseButton::Left);
    }
    capture.resolve(&chain.0, &mouse_buttons, &ui_gate);
}

fn normalized_wheel_y(event: &MouseWheel) -> f32 {
    match event.unit {
        MouseScrollUnit::Line => event.y,
        // Browsers and smooth trackpads emit pixel deltas (~100–120 px per notch).
        MouseScrollUnit::Pixel => event.y / 100.0,
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_keymap_profile<A: AppAction>(
    active_profile: Res<ActiveProfile<A>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mut wheel_events: MessageReader<MouseWheel>,
    ui_gate: Res<UiInputGate>,
    capture: Res<PointerCaptureState>,
    pointer_lock: Res<PointerLockController>,
    mut app_state: ResMut<ActionState<A>>,
    mut global_state: ResMut<ActionState<GlobalAction>>,
    mut cam_state: ResMut<ActionState<CameraAction>>,
    mut axes: ResMut<AxisState>,
) {
    let live_mods = read_live_modifiers(&keys);

    let scroll_allowed = !ui_gate.pointer_over_ui
        && !capture.is_owned_by(CaptureTargetId::UI_WIDGET);
    let scroll_y: f32 = if scroll_allowed {
        wheel_events.read().map(normalized_wheel_y).sum()
    } else {
        wheel_events.clear();
        0.0
    };

    let mouse_blocked_by_ui = capture.is_owned_by(CaptureTargetId::UI_WIDGET)
        || (ui_gate.pointer_over_ui && capture.owner.is_none());

    let mut consumed_codes: HashSet<InputCode> = HashSet::new();
    let mut next_pressed: HashSet<A> = HashSet::new();
    let mut next_just_pressed: HashSet<A> = HashSet::new();

    let eval_binding = |binding: &KeyBinding<A>,
                        consumed: &mut HashSet<InputCode>,
                        pressed_out: &mut HashSet<A>,
                        just_pressed_out: &mut HashSet<A>,
                        consume_on_match: bool| {
        if consumed.contains(&binding.chord.input) {
            return;
        }
        if !binding.chord.matches_modifiers(live_mods) {
            return;
        }

        let (is_down, is_just) = match binding.chord.input {
            InputCode::Key(k) => {
                // When a UI text input owns keyboard focus, block non-modal
                // keyboard chords (Escape / Enter / Ctrl+K still pass through
                // so users can close modals or toggle the palette).
                if ui_gate.keyboard_captured
                    && !matches!(
                        binding.action.as_global(),
                        Some(
                            GlobalAction::CloseModal
                                | GlobalAction::ConfirmModal
                                | GlobalAction::OpenCommandPalette
                        )
                    )
                {
                    return;
                }
                let kc = k.to_bevy();
                (keys.pressed(kc), keys.just_pressed(kc))
            },
            InputCode::Mouse(m) => {
                if mouse_blocked_by_ui {
                    return;
                }
                let mb = m.to_bevy();
                (mouse_buttons.pressed(mb), mouse_buttons.just_pressed(mb))
            },
            InputCode::ScrollUp => {
                if !scroll_allowed {
                    return;
                }
                let fired = scroll_y > f32::EPSILON;
                (fired, fired)
            },
            InputCode::ScrollDown => {
                if !scroll_allowed {
                    return;
                }
                let fired = scroll_y < -f32::EPSILON;
                (fired, fired)
            },
        };

        let matched = match binding.trigger {
            TriggerKind::Press => is_just,
            TriggerKind::Hold => is_down,
        };

        if is_down || is_just {
            if consume_on_match {
                consumed.insert(binding.chord.input);
            }
        }
        if matched {
            if binding.trigger == TriggerKind::Hold {
                pressed_out.insert(binding.action);
            }
            if is_just {
                just_pressed_out.insert(binding.action);
            }
        }
    };

    // Pass 1: Exact chords (highest priority first) consume their InputCode so
    // `Ctrl+S` never also fires bare `S`.
    for binding in &active_profile.profile.bindings {
        if binding.chord.match_mode == ModifierMatch::Exact {
            eval_binding(
                binding,
                &mut consumed_codes,
                &mut next_pressed,
                &mut next_just_pressed,
                true,
            );
        }
    }

    // Pass 2: AllowShift holds evaluate only unconsumed InputCodes so `Shift+W`
    // triggers both `Sprint` and `MoveForward`.
    for binding in &active_profile.profile.bindings {
        if binding.chord.match_mode == ModifierMatch::AllowShift {
            eval_binding(
                binding,
                &mut consumed_codes,
                &mut next_pressed,
                &mut next_just_pressed,
                false,
            );
        }
    }

    // Mirror into GlobalAction & CameraAction shared states.
    let global_pressed: HashSet<GlobalAction> = next_pressed
        .iter()
        .filter_map(|a| a.as_global())
        .collect();
    let global_just: HashSet<GlobalAction> = next_just_pressed
        .iter()
        .filter_map(|a| a.as_global())
        .collect();

    let cam_pressed: HashSet<CameraAction> = next_pressed
        .iter()
        .filter_map(|a| a.as_camera())
        .collect();
    let cam_just: HashSet<CameraAction> = next_just_pressed
        .iter()
        .filter_map(|a| a.as_camera())
        .collect();

    app_state.update_from_active(next_pressed, next_just_pressed);
    global_state.update_from_active(global_pressed, global_just);
    cam_state.update_from_active(cam_pressed, cam_just);

    // Populate normalized AxisState from CameraAction + mouse/scroll deltas.
    let mut move_2d = Vec2::ZERO;
    if cam_state.pressed(CameraAction::MoveForward) {
        move_2d.y += 1.0;
    }
    if cam_state.pressed(CameraAction::MoveBackward) {
        move_2d.y -= 1.0;
    }
    if cam_state.pressed(CameraAction::MoveRight) {
        move_2d.x += 1.0;
    }
    if cam_state.pressed(CameraAction::MoveLeft) {
        move_2d.x -= 1.0;
    }
    if move_2d.length_squared() > 1.0 {
        move_2d = move_2d.normalize();
    }

    let mut vertical = 0.0_f32;
    if cam_state.pressed(CameraAction::FlyUp) {
        vertical += 1.0;
    }
    if cam_state.pressed(CameraAction::FlyDown) {
        vertical -= 1.0;
    }

    let look_allowed = pointer_lock.is_locked
        || capture.is_owned_by(CaptureTargetId::CAMERA_RIG);
    axes.move_2d = move_2d;
    axes.vertical = vertical;
    axes.look_delta = if look_allowed {
        mouse_motion.delta
    } else {
        Vec2::ZERO
    };
    axes.zoom_delta = scroll_y;
}

fn clear_core_fixed_latches(
    mut global_state: ResMut<ActionState<GlobalAction>>,
    mut cam_state: ResMut<ActionState<CameraAction>>,
) {
    global_state.clear_fixed_latches();
    cam_state.clear_fixed_latches();
}

fn clear_app_fixed_latches<A: AppAction>(
    mut app_state: ResMut<ActionState<A>>
) {
    app_state.clear_fixed_latches();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum TestAction {
        Save,
        MoveForward,
        MoveBackward,
        Sprint,
        Jump,
        ToggleMode,
    }

    impl AppAction for TestAction {
        fn meta(self) -> ActionMeta {
            match self {
                Self::Save => ActionMeta {
                    id: "save",
                    label: "Save",
                    description: "Save scene",
                },
                Self::MoveForward => ActionMeta {
                    id: "move_forward",
                    label: "Move Forward",
                    description: "Move forward",
                },
                Self::MoveBackward => ActionMeta {
                    id: "move_backward",
                    label: "Move Backward",
                    description: "Move backward",
                },
                Self::Sprint => ActionMeta {
                    id: "sprint",
                    label: "Sprint",
                    description: "Sprint",
                },
                Self::Jump => ActionMeta {
                    id: "jump",
                    label: "Jump",
                    description: "Jump",
                },
                Self::ToggleMode => ActionMeta {
                    id: "toggle_mode",
                    label: "Toggle Mode",
                    description: "Toggle Edit/Play",
                },
            }
        }

        fn as_global(self) -> Option<GlobalAction> {
            match self {
                Self::ToggleMode => Some(GlobalAction::ToggleMode),
                _ => None,
            }
        }

        fn as_camera(self) -> Option<CameraAction> {
            match self {
                Self::MoveForward => Some(CameraAction::MoveForward),
                Self::MoveBackward => Some(CameraAction::MoveBackward),
                Self::Sprint => Some(CameraAction::Sprint),
                Self::Jump => Some(CameraAction::Jump),
                _ => None,
            }
        }
    }

    const LAYER_BASE: KeymapLayer<TestAction> = KeymapLayer {
        id: "base",
        bindings: &[
            KeyBinding::press(KeyChord::ctrl(Key::KeyS), TestAction::Save),
            KeyBinding::press(KeyChord::key(Key::Tab), TestAction::ToggleMode),
        ],
    };

    const LAYER_MOVE: KeymapLayer<TestAction> = KeymapLayer {
        id: "move",
        bindings: &[
            KeyBinding::hold(
                KeyChord::key_allow_shift(Key::KeyW),
                TestAction::MoveForward,
            ),
            KeyBinding::hold(
                KeyChord::key_allow_shift(Key::KeyS),
                TestAction::MoveBackward,
            ),
            KeyBinding::hold(
                KeyChord::key_allow_shift(Key::ShiftLeft),
                TestAction::Sprint,
            ),
            KeyBinding::press(KeyChord::key(Key::Space), TestAction::Jump),
        ],
    };

    const TEST_PROFILE: KeymapProfile<TestAction> = KeymapProfile {
        id: "test",
        layers: &[&LAYER_BASE, &LAYER_MOVE],
    };
    const _: () = TEST_PROFILE.validate();

    #[test]
    #[should_panic(expected = "duplicate or overlapping key chord")]
    fn rejects_same_layer_collision() {
        const BAD_LAYER: KeymapLayer<TestAction> = KeymapLayer {
            id: "bad",
            bindings: &[
                KeyBinding::hold(
                    KeyChord::key_allow_shift(Key::KeyW),
                    TestAction::MoveForward,
                ),
                KeyBinding::press(
                    KeyChord::shift(Key::KeyW),
                    TestAction::Save,
                ),
            ],
        };
        const BAD_PROFILE: KeymapProfile<TestAction> = KeymapProfile {
            id: "bad",
            layers: &[&BAD_LAYER],
        };
        BAD_PROFILE.validate();
    }

    #[test]
    #[should_panic(expected = "cross-layer key chord collision")]
    fn rejects_cross_layer_collision_without_override() {
        const OVERRIDE_MISSING: KeymapLayer<TestAction> = KeymapLayer {
            id: "upper",
            bindings: &[KeyBinding::press(
                KeyChord::key(Key::Tab),
                TestAction::Jump,
            )],
        };
        const BAD_PROFILE: KeymapProfile<TestAction> = KeymapProfile {
            id: "bad",
            layers: &[&LAYER_BASE, &OVERRIDE_MISSING],
        };
        BAD_PROFILE.validate();
    }

    #[test]
    fn allows_cross_layer_collision_with_explicit_override() {
        const OVERRIDE_OK: KeymapLayer<TestAction> = KeymapLayer {
            id: "upper",
            bindings: &[
                KeyBinding::press(KeyChord::key(Key::Tab), TestAction::Jump)
                    .with_override(),
            ],
        };
        const OK_PROFILE: KeymapProfile<TestAction> = KeymapProfile {
            id: "ok",
            layers: &[&LAYER_BASE, &OVERRIDE_OK],
        };
        OK_PROFILE.validate();
        assert_eq!(
            OK_PROFILE.shortcut_label(TestAction::Jump).as_deref(),
            Some("Tab")
        );
    }

    fn test_app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>();
        app.init_resource::<ButtonInput<MouseButton>>();
        app.init_resource::<AccumulatedMouseMotion>();
        app.add_message::<MouseWheel>();
        app.add_message::<WindowFocused>();
        app.add_plugins(KernelInputPlugin::new(
            &TEST_PROFILE,
            CaptureChain::DEFAULT,
        ));
        app
    }

    #[test]
    fn ctrl_s_does_not_leak_to_move_backward_and_shift_w_triggers_both() {
        let mut app = test_app();

        // Frame 1: Ctrl+S should trigger Save ONLY, not MoveBackward.
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
            keys.press(KeyCode::KeyS);
        }
        app.world_mut().run_schedule(PreUpdate);
        {
            let state = app.world().resource::<ActionState<TestAction>>();
            assert!(state.just_pressed(TestAction::Save));
            assert!(!state.pressed(TestAction::MoveBackward));
        }

        // Frame 2: Shift+W should trigger BOTH Sprint and MoveForward.
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::ShiftLeft);
            keys.press(KeyCode::KeyW);
        }
        app.world_mut().run_schedule(PreUpdate);
        {
            let state = app.world().resource::<ActionState<TestAction>>();
            assert!(state.pressed(TestAction::Sprint));
            assert!(state.pressed(TestAction::MoveForward));
            let axes = app.world().resource::<AxisState>();
            assert!((axes.move_2d.y - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn pointer_capture_persists_ui_drag_and_focus_loss_flushes() {
        let mut app = test_app();

        // Start a UI drag.
        app.world_mut().resource_mut::<UiInputGate>().pointer_dragging_ui = true;
        app.world_mut().run_schedule(PreUpdate);
        assert!(app
            .world()
            .resource::<PointerCaptureState>()
            .is_owned_by(CaptureTargetId::UI_WIDGET));

        // Pointer leaves UI panel while still dragging — capture stays on UI_WIDGET!
        app.world_mut().resource_mut::<UiInputGate>().pointer_over_ui = false;
        app.world_mut().run_schedule(PreUpdate);
        assert!(app
            .world()
            .resource::<PointerCaptureState>()
            .is_owned_by(CaptureTargetId::UI_WIDGET));

        // Window focus loss flushes capture, held actions, and raw ButtonInput
        // so missed keyup/mouseup events never leave movement stuck.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.world_mut().run_schedule(PreUpdate);
        assert!(app
            .world()
            .resource::<ActionState<TestAction>>()
            .pressed(TestAction::MoveForward));

        app.world_mut().resource_mut::<UiInputGate>().pointer_dragging_ui = false;
        app.world_mut().write_message(WindowFocused {
            window: Entity::PLACEHOLDER,
            focused: false,
        });
        app.world_mut().run_schedule(PreUpdate);
        assert_eq!(app.world().resource::<PointerCaptureState>().owner, None);
        assert!(!app
            .world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyW));
        assert!(!app
            .world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Right));
        assert!(!app
            .world()
            .resource::<ActionState<TestAction>>()
            .pressed(TestAction::MoveForward));
        assert_eq!(app.world().resource::<AxisState>().move_2d, Vec2::ZERO);

        // Next frame stays cleared (no re-latching from stale ButtonInput).
        app.world_mut().run_schedule(PreUpdate);
        assert!(!app
            .world()
            .resource::<ActionState<TestAction>>()
            .pressed(TestAction::MoveForward));
        assert_eq!(app.world().resource::<AxisState>().move_2d, Vec2::ZERO);
    }

    #[test]
    fn fixed_update_latch_survives_until_fixed_post_update() {
        let mut app = test_app();

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        app.world_mut().run_schedule(PreUpdate);
        assert!(app
            .world()
            .resource::<ActionState<TestAction>>()
            .just_pressed_fixed(TestAction::Jump));

        // Release Space on next render frame before FixedPostUpdate runs:
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut().run_schedule(PreUpdate);
        assert!(!app
            .world()
            .resource::<ActionState<TestAction>>()
            .just_pressed(TestAction::Jump));
        assert!(app
            .world()
            .resource::<ActionState<TestAction>>()
            .just_pressed_fixed(TestAction::Jump));

        // FixedPostUpdate clears the latch.
        app.world_mut().run_schedule(FixedPostUpdate);
        assert!(!app
            .world()
            .resource::<ActionState<TestAction>>()
            .just_pressed_fixed(TestAction::Jump));
    }

    #[test]
    fn kernel_input_core_plugin_is_idempotent() {
        let mut app = App::new();
        app.add_plugins((KernelInputCorePlugin, KernelInputCorePlugin));
        assert!(app.world().contains_resource::<UiInputGate>());
    }

    #[test]
    fn runtime_override_conflict_returns_err_without_panicking() {
        let overrides = KeymapOverrides {
            bindings: vec![("jump", KeyChord::key(Key::Tab))],
        };
        let res = apply_overrides(&TEST_PROFILE, &overrides);
        assert!(res.is_err());
        let err = res.unwrap_err();
        assert_eq!(err.action_id, "jump");
        assert_eq!(err.conflicting_action_id, "toggle_mode");
    }
}
