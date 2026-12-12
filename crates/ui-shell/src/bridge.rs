//! Typed bidirectional UI ↔ ECS bridge.
//!
//! Replaces ad-hoc `static Atomic*` globals with explicit, thread-safe channels:
//! - **ECS → UI:** [`UiState<T>`] (Bevy `Resource`) paired with [`UiStateHandle<T>`]
//!   (clonable handle for Dioxus components, versioned so UI only updates when
//!   state actually changes).
//! - **UI → ECS:** [`UiCommandSender<C>`] (clonable sender for Dioxus event
//!   handlers) paired with [`UiCommands<C>`] (Bevy `Resource` drained each frame).

use std::{
    collections::VecDeque,
    sync::{
        atomic::{
            AtomicBool,
            AtomicU64,
            Ordering,
        },
        Arc,
        Mutex,
        RwLock,
    },
};

use bevy::prelude::{
    ResMut,
    Resource,
};

use crate::UiInputState;

// ---------------------------------------------------------------------------
// Cross-platform UI input capture flags (DOM & modal overlay → Bevy)
// ---------------------------------------------------------------------------

static UI_POINTER_OVER: AtomicBool = AtomicBool::new(false);
static UI_KEYBOARD_CAPTURED: AtomicBool = AtomicBool::new(false);

/// Mark whether the pointer is currently over an interactive 2D UI element.
pub fn set_ui_pointer_over(captured: bool) {
    UI_POINTER_OVER.store(captured, Ordering::Relaxed);
}

/// Mark whether a 2D UI control or modal (such as `CommandPalette` or a text
/// input) currently captures keyboard input.
pub fn set_ui_keyboard_captured(captured: bool) {
    UI_KEYBOARD_CAPTURED.store(captured, Ordering::Relaxed);
}

/// Read the explicit UI pointer-capture flag.
pub fn ui_pointer_over() -> bool {
    UI_POINTER_OVER.load(Ordering::Relaxed)
}

/// Read the explicit UI keyboard-capture flag.
pub fn ui_keyboard_captured() -> bool {
    UI_KEYBOARD_CAPTURED.load(Ordering::Relaxed)
}

/// Bevy `PreUpdate` system that propagates DOM/modal UI capture flags into
/// [`UiInputState`]. On native targets, `NativeUiPlugin` also ORs its Blitz
/// hit-test & focus state on top of these flags.
pub fn sync_ui_input_state(mut ui_input: ResMut<UiInputState>) {
    ui_input.pointer_over_ui = ui_pointer_over();
    ui_input.keyboard_captured = ui_keyboard_captured();
}

// ---------------------------------------------------------------------------
// ECS → UI state snapshot channel
// ---------------------------------------------------------------------------

struct UiStateInner<T> {
    value: RwLock<T>,
    version: AtomicU64,
}

/// Bevy-side resource for publishing typed state snapshots to the 2D UI.
#[derive(Resource)]
pub struct UiState<T: Send + Sync + 'static> {
    inner: Arc<UiStateInner<T>>,
}

/// UI-side handle for reading typed state snapshots published by Bevy.
pub struct UiStateHandle<T: Send + Sync + 'static> {
    inner: Arc<UiStateInner<T>>,
}

impl<T: Send + Sync + 'static> Clone for UiStateHandle<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// Create a linked `(UiState<T>, UiStateHandle<T>)` pair initialized with `initial`.
pub fn ui_state_channel<T: Send + Sync + 'static>(
    initial: T,
) -> (UiState<T>, UiStateHandle<T>) {
    let inner = Arc::new(UiStateInner {
        value: RwLock::new(initial),
        version: AtomicU64::new(0),
    });
    (
        UiState {
            inner: Arc::clone(&inner),
        },
        UiStateHandle { inner },
    )
}

impl<T: Send + Sync + 'static> UiState<T> {
    /// Replace the shared snapshot and bump the version counter.
    pub fn set(&self, next: T) {
        if let Ok(mut guard) = self.inner.value.write() {
            *guard = next;
            self.inner.version.fetch_add(1, Ordering::Release);
        }
    }

    /// Mutate the shared snapshot in place and bump the version counter.
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        if let Ok(mut guard) = self.inner.value.write() {
            f(&mut guard);
            self.inner.version.fetch_add(1, Ordering::Release);
        }
    }

    /// Current monotonic version number.
    pub fn version(&self) -> u64 {
        self.inner.version.load(Ordering::Acquire)
    }

    /// Create another UI-side handle referencing the same state.
    pub fn handle(&self) -> UiStateHandle<T> {
        UiStateHandle {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<T: Clone + Send + Sync + 'static> UiStateHandle<T> {
    /// Return a cloned snapshot of the latest state.
    pub fn snapshot(&self) -> T {
        self.inner
            .value
            .read()
            .expect("UiState RwLock poisoned")
            .clone()
    }
}

impl<T: Send + Sync + 'static> UiStateHandle<T> {
    /// Current monotonic version number (changes only when Bevy writes).
    pub fn version(&self) -> u64 {
        self.inner.version.load(Ordering::Acquire)
    }

    /// Borrow the latest state under a read lock without cloning.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let guard = self.inner.value.read().expect("UiState RwLock poisoned");
        f(&guard)
    }
}

// ---------------------------------------------------------------------------
// UI → ECS command queue
// ---------------------------------------------------------------------------

/// Bevy-side resource that receives commands pushed by the 2D UI.
#[derive(Resource)]
pub struct UiCommands<C: Send + 'static> {
    queue: Arc<Mutex<VecDeque<C>>>,
}

/// UI-side clonable sender for pushing typed commands into Bevy.
pub struct UiCommandSender<C: Send + 'static> {
    queue: Arc<Mutex<VecDeque<C>>>,
}

impl<C: Send + 'static> Clone for UiCommandSender<C> {
    fn clone(&self) -> Self {
        Self {
            queue: Arc::clone(&self.queue),
        }
    }
}

/// Create a linked `(UiCommands<C>, UiCommandSender<C>)` pair.
pub fn ui_command_channel<C: Send + 'static>(
) -> (UiCommands<C>, UiCommandSender<C>) {
    let queue = Arc::new(Mutex::new(VecDeque::new()));
    (
        UiCommands {
            queue: Arc::clone(&queue),
        },
        UiCommandSender { queue },
    )
}

impl<C: Send + 'static> UiCommandSender<C> {
    /// Enqueue a command to be drained by Bevy on the next frame.
    pub fn send(&self, cmd: C) {
        if let Ok(mut q) = self.queue.lock() {
            q.push_back(cmd);
        }
    }
}

impl<C: Send + 'static> UiCommands<C> {
    /// Drain all pending UI commands in FIFO order.
    pub fn drain(&self) -> Vec<C> {
        match self.queue.lock() {
            Ok(mut q) => q.drain(..).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Create another UI-side sender targeting the same queue.
    pub fn sender(&self) -> UiCommandSender<C> {
        UiCommandSender {
            queue: Arc::clone(&self.queue),
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::*;

    #[derive(Clone, Debug, Default, PartialEq)]
    struct CounterState {
        value: i32,
    }

    #[derive(Debug, PartialEq)]
    enum CounterCmd {
        Add(i32),
        Reset,
    }

    #[test]
    fn state_and_command_round_trip_in_headless_bevy_app() {
        let (ui_state, state_handle) =
            ui_state_channel(CounterState::default());
        let (ui_cmds, cmd_sender) = ui_command_channel::<CounterCmd>();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(ui_state);
        app.insert_resource(ui_cmds);
        app.add_systems(
            Update,
            |cmds: Res<UiCommands<CounterCmd>>,
             state: Res<UiState<CounterState>>| {
                for cmd in cmds.drain() {
                    match cmd {
                        CounterCmd::Add(n) => state.update(|s| s.value += n),
                        CounterCmd::Reset => state.set(CounterState::default()),
                    }
                }
            },
        );

        assert_eq!(state_handle.version(), 0);
        assert_eq!(state_handle.snapshot().value, 0);

        cmd_sender.send(CounterCmd::Add(3));
        cmd_sender.send(CounterCmd::Add(4));
        app.update();

        assert_eq!(state_handle.snapshot().value, 7);
        assert_eq!(state_handle.version(), 2);

        // No new commands: version stays unchanged on subsequent updates.
        app.update();
        assert_eq!(state_handle.version(), 2);

        cmd_sender.send(CounterCmd::Reset);
        app.update();
        assert_eq!(state_handle.snapshot().value, 0);
        assert_eq!(state_handle.version(), 3);
    }
}
