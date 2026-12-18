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
use kernel_input::UiInputGate;

use crate::UiInputState;

// ---------------------------------------------------------------------------
// Cross-platform UI input capture flags (DOM & modal overlay → Bevy)
// ---------------------------------------------------------------------------

static UI_POINTER_OVER: AtomicBool = AtomicBool::new(false);
static UI_POINTER_DRAGGING: AtomicBool = AtomicBool::new(false);
static UI_KEYBOARD_CAPTURED: AtomicBool = AtomicBool::new(false);

/// Mark whether the pointer is currently over an interactive 2D UI element.
pub fn set_ui_pointer_over(captured: bool) {
    UI_POINTER_OVER.store(captured, Ordering::Relaxed);
}

/// Mark whether a DOM pointer drag started on an interactive 2D UI element.
/// On `wasm32`, a one-time `window` `pointerup`/`pointercancel` listener clears
/// this automatically even if the pointer leaves the UI panel onto the canvas.
pub fn set_ui_pointer_dragging(dragging: bool) {
    UI_POINTER_DRAGGING.store(dragging, Ordering::Relaxed);
    #[cfg(target_arch = "wasm32")]
    if dragging {
        ensure_web_pointer_release_listeners();
    }
}

/// Mark whether a 2D UI control or modal (such as `CommandPalette` or a text
/// input) currently captures keyboard input. Mirrors onto
/// `document.body.dataset.uiKeyboardCaptured` on `wasm32`.
pub fn set_ui_keyboard_captured(captured: bool) {
    UI_KEYBOARD_CAPTURED.store(captured, Ordering::Relaxed);
    #[cfg(target_arch = "wasm32")]
    if let Some(body) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.body())
    {
        let _ = body.set_attribute(
            "data-ui-keyboard-captured",
            if captured { "true" } else { "false" },
        );
    }
}

/// Read the explicit UI pointer-capture flag.
pub fn ui_pointer_over() -> bool {
    UI_POINTER_OVER.load(Ordering::Relaxed)
}

/// Read the explicit UI pointer-drag flag.
pub fn ui_pointer_dragging() -> bool {
    UI_POINTER_DRAGGING.load(Ordering::Relaxed)
}

/// Read the explicit UI keyboard-capture flag.
pub fn ui_keyboard_captured() -> bool {
    UI_KEYBOARD_CAPTURED.load(Ordering::Relaxed)
}

#[cfg(target_arch = "wasm32")]
fn ensure_web_pointer_release_listeners() {
    use std::sync::Once;
    use wasm_bindgen::{
        closure::Closure,
        JsCast,
    };

    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let Some(window) = web_sys::window() else {
            return;
        };
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(
            |_evt: web_sys::Event| {
                UI_POINTER_DRAGGING.store(false, Ordering::Relaxed);
            },
        );
        let _ = window.add_event_listener_with_callback(
            "pointerup",
            cb.as_ref().unchecked_ref(),
        );
        let _ = window.add_event_listener_with_callback(
            "pointercancel",
            cb.as_ref().unchecked_ref(),
        );
        cb.forget();
    });
}

/// Bevy `PreUpdate` system that propagates DOM/modal UI capture flags into
/// [`UiInputState`] and [`kernel_input::UiInputGate`]. On native targets,
/// `NativeUiPlugin` also ORs its Blitz hit-test & focus state on top.
pub fn sync_ui_input_state(
    mut ui_input: ResMut<UiInputState>,
    mut ui_gate: Option<ResMut<UiInputGate>>,
) {
    let pointer_over = ui_pointer_over();
    let pointer_dragging = ui_pointer_dragging();
    let keyboard_captured = ui_keyboard_captured();

    ui_input.pointer_over_ui = pointer_over || pointer_dragging;
    ui_input.keyboard_captured = keyboard_captured;

    if let Some(ref mut gate) = ui_gate {
        gate.pointer_over_ui = pointer_over;
        gate.pointer_dragging_ui = pointer_dragging;
        gate.keyboard_captured = keyboard_captured;
    }
}

// ---------------------------------------------------------------------------
// ECS → UI state snapshot channel
// ---------------------------------------------------------------------------

struct UiStateInner<T> {
    value: RwLock<T>,
    version: AtomicU64,
    wakers: Mutex<Vec<std::task::Waker>>,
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
    initial: T
) -> (UiState<T>, UiStateHandle<T>) {
    let inner = Arc::new(UiStateInner {
        value: RwLock::new(initial),
        version: AtomicU64::new(0),
        wakers: Mutex::new(Vec::new()),
    });
    (
        UiState {
            inner: Arc::clone(&inner),
        },
        UiStateHandle { inner },
    )
}

impl<T: Send + Sync + 'static> UiState<T> {
    /// Replace the shared snapshot and bump the version counter, waking any
    /// reactive UI tasks awaiting changes.
    pub fn set(
        &self,
        next: T,
    ) {
        if let Ok(mut guard) = self.inner.value.write() {
            *guard = next;
            self.inner.version.fetch_add(1, Ordering::Release);
        }
        self.wake_all();
    }

    /// Mutate the shared snapshot in place and bump the version counter, waking
    /// any reactive UI tasks awaiting changes.
    pub fn update(
        &self,
        f: impl FnOnce(&mut T),
    ) {
        if let Ok(mut guard) = self.inner.value.write() {
            f(&mut guard);
            self.inner.version.fetch_add(1, Ordering::Release);
        }
        self.wake_all();
    }

    fn wake_all(&self) {
        let wakers = match self.inner.wakers.lock() {
            Ok(mut list) => std::mem::take(&mut *list),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        for waker in wakers {
            waker.wake();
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

    /// Atomically return `(version, snapshot)` under the same read lock.
    pub fn snapshot_with_version(&self) -> (u64, T) {
        let guard = self.inner.value.read().expect("UiState RwLock poisoned");
        let ver = self.inner.version.load(Ordering::Acquire);
        (ver, guard.clone())
    }
}

impl<T: Send + Sync + 'static> UiStateHandle<T> {
    /// Current monotonic version number (changes only when Bevy writes).
    pub fn version(&self) -> u64 {
        self.inner.version.load(Ordering::Acquire)
    }

    /// Borrow the latest state under a read lock without cloning.
    pub fn with<R>(
        &self,
        f: impl FnOnce(&T) -> R,
    ) -> R {
        let guard = self.inner.value.read().expect("UiState RwLock poisoned");
        f(&guard)
    }

    /// Asynchronously wait until the monotonic version differs from `last_version`,
    /// returning the new version. Zero wakeups can be lost across threads.
    pub async fn wait_for_change(
        &self,
        last_version: u64,
    ) -> u64 {
        std::future::poll_fn(|cx| {
            let cur = self.version();
            if cur != last_version {
                return std::task::Poll::Ready(cur);
            }
            match self.inner.wakers.lock() {
                Ok(mut list) => {
                    // Re-check after acquiring the wakers lock so an intervening
                    // `set`/`update` + `wake_all` cannot be missed.
                    let cur2 = self.version();
                    if cur2 != last_version {
                        return std::task::Poll::Ready(cur2);
                    }
                    if !list.iter().any(|w| w.will_wake(cx.waker())) {
                        list.push(cx.waker().clone());
                    }
                },
                Err(_) => {
                    let cur2 = self.version();
                    if cur2 != last_version {
                        return std::task::Poll::Ready(cur2);
                    }
                },
            }
            std::task::Poll::Pending
        })
        .await
    }
}

/// Event-driven Dioxus hook that awaits [`UiStateHandle::wait_for_change`]
/// without polling timers and updates a [`dioxus::prelude::Signal<T>`]
/// immediately when Bevy writes new state.
pub fn use_ui_state_reactive<T: Clone + Send + Sync + 'static>(
    handle: UiStateHandle<T>
) -> dioxus::prelude::Signal<T> {
    use dioxus::prelude::*;
    let mut init_ver = 0u64;
    let mut snap = use_signal(|| {
        let (v, val) = handle.snapshot_with_version();
        init_ver = v;
        val
    });
    use_future(move || {
        let handle = handle.clone();
        async move {
            let mut last_ver = init_ver;
            loop {
                let next_ver = handle.wait_for_change(last_ver).await;
                let (ver, val) = handle.snapshot_with_version();
                last_ver = ver.max(next_ver);
                snap.set(val);
            }
        }
    });
    snap
}

/// Dioxus hook that polls a [`UiStateHandle<T>`] at `poll_ms` intervals and
/// updates a reactive [`dioxus::prelude::Signal<T>`] only when the monotonic
/// version counter changes.
pub fn use_ui_state<T: Clone + Send + Sync + 'static>(
    handle: UiStateHandle<T>,
    poll_ms: u64,
) -> dioxus::prelude::Signal<T> {
    use dioxus::prelude::*;
    let mut snap = use_signal(|| handle.snapshot());
    use_future(move || {
        let handle = handle.clone();
        async move {
            let mut last_ver = handle.version();
            loop {
                futures_timer::Delay::new(std::time::Duration::from_millis(
                    poll_ms,
                ))
                .await;
                let ver = handle.version();
                if ver != last_ver {
                    last_ver = ver;
                    snap.set(handle.snapshot());
                }
            }
        }
    });
    snap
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
    pub fn send(
        &self,
        cmd: C,
    ) {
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

    #[test]
    fn wait_for_change_wakes_immediately_and_never_drops_wakeups() {
        use std::{
            future::Future,
            sync::atomic::{
                AtomicUsize,
                Ordering,
            },
            task::{
                Context,
                Poll,
                Wake,
                Waker,
            },
        };

        struct CountWake(AtomicUsize);
        impl Wake for CountWake {
            fn wake(self: Arc<Self>) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let (ui_state, handle) = ui_state_channel(10i32);
        let wake_counter = Arc::new(CountWake(AtomicUsize::new(0)));
        let waker = Waker::from(Arc::clone(&wake_counter));
        let mut cx = Context::from_waker(&waker);

        let mut fut = Box::pin(handle.wait_for_change(0));
        assert_eq!(fut.as_mut().poll(&mut cx), Poll::Pending);
        assert_eq!(wake_counter.0.load(Ordering::SeqCst), 0);

        ui_state.set(42);
        assert_eq!(wake_counter.0.load(Ordering::SeqCst), 1);
        assert_eq!(fut.as_mut().poll(&mut cx), Poll::Ready(1));

        // Calling wait_for_change after version already advanced returns Ready immediately.
        let mut fut2 = Box::pin(handle.wait_for_change(0));
        assert_eq!(fut2.as_mut().poll(&mut cx), Poll::Ready(1));

        // Update also wakes registered wakers.
        let mut fut3 = Box::pin(handle.wait_for_change(1));
        assert_eq!(fut3.as_mut().poll(&mut cx), Poll::Pending);
        ui_state.update(|v| *v += 1);
        assert_eq!(wake_counter.0.load(Ordering::SeqCst), 2);
        assert_eq!(fut3.as_mut().poll(&mut cx), Poll::Ready(2));
    }
}
