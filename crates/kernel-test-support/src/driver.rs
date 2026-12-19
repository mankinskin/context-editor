//! Headless deterministic Bevy 0.18.1 driver (`HeadlessCorePlugins`, raw message emitters,
//! `ManualDuration` clock, `wait_until`, trace capture, and `GlobalStateGuard`).

use std::{
    sync::{
        Mutex,
        MutexGuard,
    },
    time::Duration,
};

use bevy::{
    app::{
        App,
        Plugin,
        PostUpdate,
    },
    asset::{
        AssetApp,
        AssetPlugin,
    },
    camera::{
        Camera,
        Camera3d,
        CameraPlugin,
        CameraUpdateSystems,
        Projection,
        RenderTargetInfo,
    },
    diagnostic::{
        FrameCount,
        FrameCountPlugin,
    },
    ecs::{
        message::Messages,
        prelude::*,
    },
    input::{
        keyboard::{
            Key,
            KeyCode,
            KeyboardInput,
        },
        mouse::{
            MouseButton,
            MouseButtonInput,
            MouseScrollUnit,
            MouseWheel,
        },
        ButtonState,
        InputPlugin,
    },
    math::{
        Vec2,
        Vec3,
    },
    time::TimeUpdateStrategy,
    transform::{
        components::GlobalTransform,
        TransformPlugin,
    },
    window::{
        CursorMoved,
        ExitCondition,
        PrimaryWindow,
        Window,
        WindowPlugin,
        WindowResolution,
    },
    MinimalPlugins,
};
use kernel_input::PointerCaptureState;
use thiserror::Error;

use crate::{
    diagnostics::{
        FailureDiagnosticBundle,
        ProbeProvider,
        StepDiagnostic,
        TraceRecord,
        TraceStep,
    },
    interaction::{
        ActionAck,
        InteractionLevel,
        InteractionStep,
        MouseButtonKind,
        WaitOutcome,
        WaitPolicy,
    },
    scenario::{
        AliasMap,
        ScenarioDescriptor,
        ViewportSpec,
    },
};

static GLOBAL_STATE_LOCK: Mutex<()> = Mutex::new(());

/// RAII serialization guard for tests touching process-global UI/bridge state.
pub struct GlobalStateGuard {
    _guard: MutexGuard<'static, ()>,
}

pub fn lock_global_state() -> GlobalStateGuard {
    let guard = GLOBAL_STATE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    GlobalStateGuard { _guard: guard }
}

/// Bevy-world-backed diagnostic probe interface.
pub trait WorldProbeProvider {
    fn sample_world_diagnostic(
        &self,
        world: &World,
        index: usize,
        op: &str,
        level: Option<InteractionLevel>,
        frame: u64,
    ) -> StepDiagnostic;

    fn sim_tick(
        &self,
        world: &World,
    ) -> u64;

    fn state_hash(
        &self,
        world: &World,
    ) -> u64;
}

/// Adapter borrowing `(&World, &P)` as a transport-free [`ProbeProvider`].
pub struct WorldProbeRef<'a, P: WorldProbeProvider> {
    pub world: &'a World,
    pub provider: &'a P,
}

impl<'a, P: WorldProbeProvider> ProbeProvider for WorldProbeRef<'a, P> {
    fn sample_step_diagnostic(
        &self,
        index: usize,
        op: &str,
        level: Option<InteractionLevel>,
        frame: u64,
    ) -> StepDiagnostic {
        self.provider
            .sample_world_diagnostic(self.world, index, op, level, frame)
    }

    fn sim_tick(&self) -> u64 {
        self.provider.sim_tick(self.world)
    }

    fn state_hash(&self) -> u64 {
        self.provider.state_hash(self.world)
    }
}

#[derive(Debug, Error)]
pub enum DriverError {
    #[error("no PrimaryWindow entity found in headless World")]
    MissingPrimaryWindow,
    #[error("no active Camera3d entity found in headless World")]
    MissingCamera,
    #[error("failed to project world position {world_pos:?} into viewport: {reason}")]
    ProjectionFailed { world_pos: Vec3, reason: String },
    #[error("unsupported KeyCode name '{0}'")]
    UnknownKey(String),
}

/// Pure-CPU deterministic Bevy 0.18.1 plugin bundle (zero `bevy_render` / `wgpu` / `bevy_winit`).
pub struct HeadlessCorePlugins {
    pub viewport: ViewportSpec,
    pub fixed_frame_dt: Duration,
}

impl Default for HeadlessCorePlugins {
    fn default() -> Self {
        Self {
            viewport: ViewportSpec::default(),
            fixed_frame_dt: Duration::from_millis(50),
        }
    }
}

impl Plugin for HeadlessCorePlugins {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins(MinimalPlugins);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            self.fixed_frame_dt,
        ));
        if !app.is_plugin_added::<TransformPlugin>() {
            app.add_plugins(TransformPlugin);
        }
        if !app.is_plugin_added::<InputPlugin>() {
            app.add_plugins(InputPlugin);
        }
        if !app.is_plugin_added::<WindowPlugin>() {
            app.add_plugins(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                close_when_requested: false,
                ..Default::default()
            });
        }
        if !app.is_plugin_added::<AssetPlugin>() {
            app.add_plugins(AssetPlugin::default());
        }
        app.init_asset::<bevy::mesh::Mesh>();
        if !app.is_plugin_added::<FrameCountPlugin>() {
            app.add_plugins(FrameCountPlugin);
        }
        if !app.is_plugin_added::<CameraPlugin>() {
            app.add_plugins(CameraPlugin);
        }

        let (phys_w, phys_h) = self.viewport.physical_size();
        app.world_mut().spawn((
            Window {
                resolution: WindowResolution::new(phys_w, phys_h)
                    .with_scale_factor_override(self.viewport.dpr),
                focused: true,
                ..Default::default()
            },
            PrimaryWindow,
        ));

        app.add_systems(
            PostUpdate,
            sync_headless_camera_system.in_set(CameraUpdateSystems),
        );
    }
}

/// Populates `Camera.computed.target_info` & `clip_from_view` from the mock `PrimaryWindow`
/// inside `PostUpdate` (`CameraUpdateSystems`) when no GPU swapchain exists.
pub fn sync_headless_camera_system(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<(&mut Camera, &mut Projection)>,
) {
    let Ok(win) = windows.single() else {
        return;
    };
    let phys_size = win.physical_size();
    let scale_factor = win.scale_factor();
    let logical_w = win.width().max(1.0);
    let logical_h = win.height().max(1.0);

    for (mut cam, mut proj) in &mut cameras {
        cam.computed.target_info = Some(RenderTargetInfo {
            physical_size: phys_size,
            scale_factor,
        });
        proj.update(logical_w, logical_h);
        cam.computed.clip_from_view = proj.get_clip_from_view();
    }
}

fn to_bevy_mouse_button(button: MouseButtonKind) -> MouseButton {
    match button {
        MouseButtonKind::Left => MouseButton::Left,
        MouseButtonKind::Right => MouseButton::Right,
        MouseButtonKind::Middle => MouseButton::Middle,
    }
}

/// Headless Bevy app harness for deterministic raw input injection, condition waiters,
/// boundary diagnostics, and trace recording.
pub struct HeadlessAppHarness {
    pub app: App,
    pub scenario: ScenarioDescriptor,
    pub aliases: AliasMap,
    pub trace: TraceRecord,
    pub diagnostics: Vec<StepDiagnostic>,
    last_cursor_px: Option<Vec2>,
}

impl HeadlessAppHarness {
    pub fn new(
        app: App,
        scenario: ScenarioDescriptor,
        initial_state_hash: u64,
    ) -> Self {
        let trace = TraceRecord::new(scenario.clone(), initial_state_hash);
        Self {
            app,
            scenario,
            aliases: AliasMap::new(),
            trace,
            diagnostics: Vec::new(),
            last_cursor_px: None,
        }
    }

    /// Reset trace, diagnostics, aliases, and cursor delta tracking when reusing an `App`
    /// across A-B-A or ordering isolation runs.
    pub fn reset_harness_recording(
        &mut self,
        scenario: ScenarioDescriptor,
        initial_state_hash: u64,
    ) {
        self.scenario = scenario.clone();
        self.aliases.clear();
        self.trace = TraceRecord::new(scenario, initial_state_hash);
        self.diagnostics.clear();
        self.last_cursor_px = None;
    }

    /// Update the headless `PrimaryWindow` resolution and DPR (`scale_factor_override`).
    pub fn set_viewport(
        &mut self,
        viewport: ViewportSpec,
    ) -> Result<(), DriverError> {
        let win_entity = self.primary_window_entity()?;
        let (phys_w, phys_h) = viewport.physical_size();
        if let Some(mut win) = self.app.world_mut().get_mut::<Window>(win_entity) {
            win.resolution = WindowResolution::new(phys_w, phys_h)
                .with_scale_factor_override(viewport.dpr);
            win.set_cursor_position(None);
        }
        self.scenario.viewport = viewport;
        self.last_cursor_px = None;
        Ok(())
    }

    pub fn frame_count(&self) -> u64 {
        self.app
            .world()
            .get_resource::<FrameCount>()
            .map_or(0, |f| f.0 as u64)
    }

    pub fn capture_owner(&self) -> Option<String> {
        self.app
            .world()
            .get_resource::<PointerCaptureState>()
            .and_then(|c| c.owner.map(|id| id.0.to_string()))
    }

    pub fn primary_window_entity(&mut self) -> Result<Entity, DriverError> {
        let world = self.app.world_mut();
        let mut q = world.query_filtered::<Entity, With<PrimaryWindow>>();
        q.single(world).map_err(|_| DriverError::MissingPrimaryWindow)
    }

    /// Update `Window::set_cursor_position` and emit `CursorMoved` before `InputSystems`.
    pub fn move_cursor(
        &mut self,
        logical_px: Vec2,
    ) -> Result<(), DriverError> {
        let win_entity = self.primary_window_entity()?;
        let delta = self
            .last_cursor_px
            .map(|prev| logical_px - prev);
        self.last_cursor_px = Some(logical_px);

        if let Some(mut win) = self.app.world_mut().get_mut::<Window>(win_entity) {
            win.set_cursor_position(Some(logical_px));
        }
        let mut msgs = self
            .app
            .world_mut()
            .resource_mut::<Messages<CursorMoved>>();
        msgs.write(CursorMoved {
            window: win_entity,
            position: logical_px,
            delta,
        });
        Ok(())
    }

    /// Emit raw `MouseButtonInput` message before `InputSystems`.
    pub fn mouse_button(
        &mut self,
        button: MouseButtonKind,
        state: ButtonState,
    ) -> Result<(), DriverError> {
        let win_entity = self.primary_window_entity()?;
        let mut msgs = self
            .app
            .world_mut()
            .resource_mut::<Messages<MouseButtonInput>>();
        msgs.write(MouseButtonInput {
            button: to_bevy_mouse_button(button),
            state,
            window: win_entity,
        });
        Ok(())
    }

    /// Emit raw `MouseWheel` message before `InputSystems`.
    pub fn emit_wheel(
        &mut self,
        delta_y: f32,
    ) -> Result<(), DriverError> {
        let win_entity = self.primary_window_entity()?;
        let mut msgs = self
            .app
            .world_mut()
            .resource_mut::<Messages<MouseWheel>>();
        msgs.write(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: delta_y,
            window: win_entity,
        });
        Ok(())
    }

    /// Emit raw `KeyboardInput` message before `InputSystems`.
    pub fn key_input(
        &mut self,
        key_code: KeyCode,
        logical_key: Key,
        state: ButtonState,
    ) -> Result<(), DriverError> {
        let win_entity = self.primary_window_entity()?;
        let mut msgs = self
            .app
            .world_mut()
            .resource_mut::<Messages<KeyboardInput>>();
        msgs.write(KeyboardInput {
            key_code,
            logical_key,
            state,
            text: None,
            repeat: false,
            window: win_entity,
        });
        Ok(())
    }

    /// 2-frame deterministic viewport click: move + press -> `update()` -> release -> `update()`.
    pub fn click_viewport(
        &mut self,
        logical_px: Vec2,
        button: MouseButtonKind,
        sim_tick: u64,
    ) -> Result<ActionAck, DriverError> {
        self.move_cursor(logical_px)?;
        self.mouse_button(button, ButtonState::Pressed)?;
        self.app.update();

        self.mouse_button(button, ButtonState::Released)?;
        self.app.update();

        Ok(ActionAck {
            frame: self.frame_count(),
            tick: sim_tick,
            capture_owner: self.capture_owner(),
            projected_px: Some([logical_px.x, logical_px.y]),
        })
    }

    /// Multi-frame drag from `from` to `to` across `steps.max(1)` frames.
    pub fn drag_viewport(
        &mut self,
        from: Vec2,
        to: Vec2,
        button: MouseButtonKind,
        steps: u32,
        sim_tick: u64,
    ) -> Result<ActionAck, DriverError> {
        self.drag_while(from, to, button, steps, sim_tick, |_| true)
    }

    /// Check the controller after each update. An interrupted drag still
    /// releases the button and reports the last point actually reached.
    pub fn drag_while(
        &mut self,
        from: Vec2,
        to: Vec2,
        button: MouseButtonKind,
        steps: u32,
        sim_tick: u64,
        mut keep_going: impl FnMut(&mut World) -> bool,
    ) -> Result<ActionAck, DriverError> {
        let steps = steps.max(1);
        self.move_cursor(from)?;
        self.mouse_button(button, ButtonState::Pressed)?;
        self.app.update();

        // Window cursor events drive hit tests. Camera rigs also consume
        // raw relative motion, which Bevy accumulates separately.
        let mut previous = from;
        for i in 1..=steps {
            if !keep_going(self.app.world_mut()) {
                break;
            }
            let t = (i as f32) / (steps as f32);
            let current = from.lerp(to, t);
            self.move_cursor(current)?;
            self.app.world_mut().write_message(bevy::input::mouse::MouseMotion {
                delta: current - previous,
            });
            previous = current;
            self.app.update();
        }

        self.mouse_button(button, ButtonState::Released)?;
        self.app.update();

        Ok(ActionAck {
            frame: self.frame_count(),
            tick: sim_tick,
            capture_owner: self.capture_owner(),
            projected_px: Some([previous.x, previous.y]),
        })
    }

    /// Scroll wheel at optional viewport coordinate.
    pub fn wheel(
        &mut self,
        target_px: Option<Vec2>,
        delta_y: f32,
        sim_tick: u64,
    ) -> Result<ActionAck, DriverError> {
        if let Some(px) = target_px {
            self.move_cursor(px)?;
        }
        self.emit_wheel(delta_y)?;
        self.app.update();

        Ok(ActionAck {
            frame: self.frame_count(),
            tick: sim_tick,
            capture_owner: self.capture_owner(),
            projected_px: target_px.map(|p| [p.x, p.y]),
        })
    }

    /// 2-frame key tap: press -> `update()` -> release -> `update()`.
    pub fn key_tap(
        &mut self,
        key_code: KeyCode,
        logical_key: Key,
        sim_tick: u64,
    ) -> Result<ActionAck, DriverError> {
        self.key_input(key_code, logical_key.clone(), ButtonState::Pressed)?;
        self.app.update();
        self.key_input(key_code, logical_key, ButtonState::Released)?;
        self.app.update();

        Ok(ActionAck {
            frame: self.frame_count(),
            tick: sim_tick,
            capture_owner: self.capture_owner(),
            projected_px: None,
        })
    }

    /// Project a 3D world position using the real active `Camera3d` & `GlobalTransform`.
    pub fn project_world_to_viewport(
        world: &World,
        world_pos: Vec3,
    ) -> Result<Vec2, DriverError> {
        for archetype in world.archetypes().iter() {
            for arch_entity in archetype.entities() {
                let entity = arch_entity.id();
                if world.get::<Camera3d>(entity).is_some() {
                    if let (Some(cam), Some(gtf)) = (
                        world.get::<Camera>(entity),
                        world.get::<GlobalTransform>(entity),
                    ) {
                        return cam.world_to_viewport(gtf, world_pos).map_err(|e| {
                            DriverError::ProjectionFailed {
                                world_pos,
                                reason: format!("{e:?}"),
                            }
                        });
                    }
                }
            }
        }
        Err(DriverError::MissingCamera)
    }

    /// Record a step + sampled diagnostic into `self.diagnostics` and `self.trace`.
    pub fn record_step<P: WorldProbeProvider>(
        &mut self,
        step: InteractionStep,
        ack: Option<ActionAck>,
        probe: &P,
    ) -> StepDiagnostic {
        let index = self.trace.steps.len();
        let frame = self.frame_count();
        let level = step.level();
        let op = step.op_name().to_string();
        let diag = probe.sample_world_diagnostic(
            self.app.world(),
            index,
            &op,
            level,
            frame,
        );
        let hash = probe.state_hash(self.app.world());
        let hash_str = format!("0x{hash:016x}");
        self.trace.final_state_hash = hash_str.clone();
        self.diagnostics.push(diag.clone());
        self.trace.steps.push(TraceStep {
            index,
            step,
            ack,
            diagnostic: diag.clone(),
            state_hash_after: hash_str,
        });
        diag
    }

    /// Build a [`FailureDiagnosticBundle`] at the next step index.
    pub fn failure_bundle<P: WorldProbeProvider>(
        &self,
        reason: impl Into<String>,
        probe: &P,
    ) -> FailureDiagnosticBundle {
        let current_hash = probe.state_hash(self.app.world());
        FailureDiagnosticBundle {
            scenario_id: self.scenario.id.clone(),
            seed: self.scenario.seed,
            failed_step: self.diagnostics.len(),
            reason: reason.into(),
            initial_state_hash: self.trace.initial_state_hash.clone(),
            current_state_hash: format!("0x{current_hash:016x}"),
            steps: self.diagnostics.clone(),
        }
    }

    /// Deterministic 0-sleep bounded waiter enforcing both `policy.max_frames` and `policy.max_ticks`.
    pub fn wait_until<P, F>(
        &mut self,
        policy: WaitPolicy,
        predicate_name: &str,
        probe: &P,
        mut predicate: F,
    ) -> Result<WaitOutcome, FailureDiagnosticBundle>
    where
        P: WorldProbeProvider,
        F: FnMut(&World) -> bool,
    {
        let start_tick = probe.sim_tick(self.app.world());
        let mut frames_elapsed = 0u32;

        loop {
            let cur_tick = probe.sim_tick(self.app.world());
            let ticks_elapsed = cur_tick.saturating_sub(start_tick);

            if predicate(self.app.world()) {
                let step = InteractionStep::WaitUntil {
                    predicate: predicate_name.to_string(),
                    policy,
                };
                self.record_step(step, None, probe);
                return Ok(WaitOutcome {
                    frames_elapsed,
                    ticks_elapsed,
                    final_frame: self.frame_count(),
                    final_tick: cur_tick,
                });
            }

            if frames_elapsed >= policy.max_frames || ticks_elapsed >= policy.max_ticks {
                let step = InteractionStep::WaitUntil {
                    predicate: predicate_name.to_string(),
                    policy,
                };
                self.record_step(step, None, probe);
                return Err(FailureDiagnosticBundle {
                    scenario_id: self.scenario.id.clone(),
                    seed: self.scenario.seed,
                    failed_step: self.diagnostics.len().saturating_sub(1),
                    reason: format!(
                        "wait_until('{predicate_name}') exhausted budget (frames={frames_elapsed}/{}, ticks={ticks_elapsed}/{})",
                        policy.max_frames, policy.max_ticks
                    ),
                    initial_state_hash: self.trace.initial_state_hash.clone(),
                    current_state_hash: format!(
                        "0x{:016x}",
                        probe.state_hash(self.app.world())
                    ),
                    steps: self.diagnostics.clone(),
                });
            }

            self.app.update();
            frames_elapsed += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle;
    use bevy::{
        input::ButtonInput,
        transform::components::Transform,
    };

    fn run_camera_round_trip(dpr: f32) {
        let viewport = ViewportSpec::new(1280, 720, dpr);
        let mut app = App::new();
        app.add_plugins(HeadlessCorePlugins {
            viewport,
            fixed_frame_dt: Duration::from_millis(50),
        });

        let cam_pos = Vec3::new(12.0, 18.0, 20.0);
        let target = Vec3::new(0.0, 0.0, 0.0);
        let cam_tf = Transform::from_translation(cam_pos).looking_at(target, Vec3::Y);
        let cam_entity = app
            .world_mut()
            .spawn((Camera3d::default(), cam_tf))
            .id();

        app.update();

        let world = app.world();
        let cam = world.get::<Camera>(cam_entity).expect("camera");
        let gtf = world
            .get::<GlobalTransform>(cam_entity)
            .expect("global transform");

        let target_info = cam
            .computed
            .target_info
            .as_ref()
            .expect("target_info populated by sync_headless_camera_system");
        let (expected_pw, expected_ph) = viewport.physical_size();
        assert_eq!(target_info.physical_size.x, expected_pw);
        assert_eq!(target_info.physical_size.y, expected_ph);
        assert!((target_info.scale_factor - dpr).abs() < 1e-5);

        let sample_world = Vec3::new(1.5, 0.9, -2.0);
        let vp_bevy = cam
            .world_to_viewport(gtf, sample_world)
            .expect("world_to_viewport");
        let vp_harness =
            HeadlessAppHarness::project_world_to_viewport(world, sample_world)
                .expect("harness project");
        assert!((vp_bevy - vp_harness).length() < 1e-4);

        // Verify independent oracle projection agrees with Bevy's world_to_viewport.
        let vp_oracle = oracle::project_point_to_viewport(
            sample_world,
            Vec2::new(1280.0, 720.0),
            cam.clip_from_view(),
            gtf.to_matrix().inverse(),
        )
        .expect("oracle project");
        assert!(
            (vp_bevy - vp_oracle).length() < 1e-2,
            "dpr={dpr}: bevy={vp_bevy:?} vs oracle={vp_oracle:?}"
        );

        // Verify viewport_to_world round-trip ray passes through `sample_world`.
        let ray_bevy = cam
            .viewport_to_world(gtf, vp_bevy)
            .expect("viewport_to_world");
        let ray_oracle = oracle::viewport_ray_from_matrices(
            vp_bevy,
            Vec2::new(1280.0, 720.0),
            cam.clip_from_view(),
            gtf.to_matrix(),
        )
        .expect("oracle ray");

        let to_sample = (sample_world - ray_bevy.origin).normalize();
        assert!(
            to_sample.dot(*ray_bevy.direction) > 0.9999,
            "dpr={dpr}: bevy ray missed sample_world"
        );
        assert!(
            ray_oracle.dir.dot(*ray_bevy.direction) > 0.9999,
            "dpr={dpr}: oracle ray dir {:?} != bevy {:?}",
            ray_oracle.dir,
            *ray_bevy.direction
        );
    }

    #[test]
    fn headless_camera_projection_round_trip_at_dpr_1_and_2() {
        run_camera_round_trip(1.0);
        run_camera_round_trip(2.0);
    }

    struct DummyProbe;
    impl WorldProbeProvider for DummyProbe {
        fn sample_world_diagnostic(
            &self,
            _world: &World,
            index: usize,
            op: &str,
            level: Option<InteractionLevel>,
            frame: u64,
        ) -> StepDiagnostic {
            StepDiagnostic {
                index,
                op: op.to_string(),
                level,
                frame,
                tick: frame,
                ..Default::default()
            }
        }
        fn sim_tick(&self, world: &World) -> u64 {
            world.get_resource::<FrameCount>().map_or(0, |f| f.0 as u64)
        }
        fn state_hash(&self, world: &World) -> u64 {
            self.sim_tick(world)
        }
    }

    #[test]
    fn headless_raw_input_and_wait_until_budget_exhaustion() {
        let viewport = ViewportSpec::new(1280, 720, 1.0);
        let mut app = App::new();
        app.add_plugins(HeadlessCorePlugins {
            viewport,
            fixed_frame_dt: Duration::from_millis(50),
        });
        let scenario = ScenarioDescriptor {
            id: "test/wait-budget".to_string(),
            app: "test".to_string(),
            fixture: "empty".to_string(),
            seed: 42,
            viewport,
            required_capabilities: vec![],
            diagnostic_channels: vec![],
        };
        let mut h = HeadlessAppHarness::new(app, scenario, 0);
        let probe = DummyProbe;

        // Raw move + press flows through InputPlugin into Window::cursor_position & ButtonInput.
        h.move_cursor(Vec2::new(320.0, 240.0)).unwrap();
        h.mouse_button(MouseButtonKind::Left, ButtonState::Pressed)
            .unwrap();
        h.app.update();
        let win_entity = h.primary_window_entity().unwrap();
        assert_eq!(
            h.app
                .world()
                .get::<Window>(win_entity)
                .unwrap()
                .cursor_position(),
            Some(Vec2::new(320.0, 240.0))
        );
        assert!(h
            .app
            .world()
            .resource::<ButtonInput<MouseButton>>()
            .pressed(MouseButton::Left));

        // Exhaust wait_until max_frames cleanly with FailureDiagnosticBundle.
        let err = h
            .wait_until(
                WaitPolicy::new(3, 10, None),
                "never_true",
                &probe,
                |_| false,
            )
            .unwrap_err();
        assert_eq!(err.scenario_id, "test/wait-budget");
        assert!(err.reason.contains("exhausted budget"));
        assert_eq!(err.steps.len(), 1);
    }
}
