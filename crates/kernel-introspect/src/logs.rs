//! Bounded structured log ring buffer + `tracing_subscriber::Layer`.

use std::{
    collections::VecDeque,
    fmt,
    sync::{
        atomic::{
            AtomicU64,
            Ordering,
        },
        Arc,
        Mutex,
    },
};

use bevy::prelude::*;
use tracing::{
    field::{
        Field,
        Visit,
    },
    Event,
    Level,
    Subscriber,
};
use tracing_subscriber::{
    layer::Context,
    Layer,
};

/// Log severity captured by [`LogRingBuffer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CapturedLogLevel {
    Info,
    Warn,
    Error,
}

/// One captured structured log record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedLogRecord {
    pub level: CapturedLogLevel,
    pub target: String,
    pub message: String,
    pub timestamp: String,
}

struct RingInner {
    capacity: usize,
    entries: Mutex<VecDeque<CapturedLogRecord>>,
    seq: AtomicU64,
}

/// Thread-safe bounded ring buffer of recent log records, usable as both a
/// Bevy [`Resource`] and the backing store of [`LogRingBufferLayer`].
#[derive(Resource, Clone)]
pub struct LogRingBuffer {
    inner: Arc<RingInner>,
}

impl Default for LogRingBuffer {
    fn default() -> Self {
        Self::with_capacity(256)
    }
}

impl LogRingBuffer {
    /// Create a new ring buffer keeping at most `capacity.max(1)` records.
    pub fn with_capacity(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            inner: Arc::new(RingInner {
                capacity: cap,
                entries: Mutex::new(VecDeque::with_capacity(cap)),
                seq: AtomicU64::new(0),
            }),
        }
    }

    /// Append a log record, evicting the oldest record if at capacity.
    pub fn push(
        &self,
        level: CapturedLogLevel,
        target: impl Into<String>,
        message: impl Into<String>,
    ) {
        let idx = self.inner.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let record = CapturedLogRecord {
            level,
            target: target.into(),
            message: message.into(),
            timestamp: format!("#{idx:04}"),
        };
        if let Ok(mut guard) = self.inner.entries.lock() {
            if guard.len() >= self.inner.capacity {
                guard.pop_front();
            }
            guard.push_back(record);
        }
    }

    /// Return a cloned snapshot of all buffered records (oldest → newest).
    pub fn snapshot(&self) -> Vec<CapturedLogRecord> {
        match self.inner.entries.lock() {
            Ok(guard) => guard.iter().cloned().collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Remove all buffered records.
    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.entries.lock() {
            guard.clear();
        }
    }

    /// Number of currently stored records.
    pub fn len(&self) -> usize {
        self.inner.entries.lock().map_or(0, |g| g.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Build a `tracing_subscriber::Layer` that writes events into this buffer.
    pub fn tracing_layer(&self) -> LogRingBufferLayer {
        LogRingBufferLayer {
            buffer: self.clone(),
        }
    }
}

/// `tracing_subscriber::Layer` forwarding `INFO`/`WARN`/`ERROR` events into a
/// [`LogRingBuffer`].
#[derive(Clone)]
pub struct LogRingBufferLayer {
    buffer: LogRingBuffer,
}

#[derive(Default)]
struct MessageVisitor {
    message: String,
}

impl Visit for MessageVisitor {
    fn record_debug(
        &mut self,
        field: &Field,
        value: &dyn fmt::Debug,
    ) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else if self.message.is_empty() {
            self.message = format!("{}={value:?}", field.name());
        } else {
            self.message
                .push_str(&format!(" {}={value:?}", field.name()));
        }
    }

    fn record_str(
        &mut self,
        field: &Field,
        value: &str,
    ) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else if self.message.is_empty() {
            self.message = format!("{}={value}", field.name());
        } else {
            self.message.push_str(&format!(" {}={value}", field.name()));
        }
    }
}

impl<S: Subscriber> Layer<S> for LogRingBufferLayer {
    fn on_event(
        &self,
        event: &Event<'_>,
        _ctx: Context<'_, S>,
    ) {
        let level = match *event.metadata().level() {
            Level::ERROR => CapturedLogLevel::Error,
            Level::WARN => CapturedLogLevel::Warn,
            Level::INFO => CapturedLogLevel::Info,
            Level::DEBUG | Level::TRACE => return,
        };
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        self.buffer
            .push(level, event.metadata().target(), visitor.message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::prelude::*;

    #[test]
    fn ring_buffer_enforces_capacity_and_captures_tracing_events() {
        let ring = LogRingBuffer::with_capacity(2);
        ring.push(CapturedLogLevel::Info, "boot", "first");
        ring.push(CapturedLogLevel::Warn, "boot", "second");
        ring.push(CapturedLogLevel::Error, "boot", "third");

        let snap = ring.snapshot();
        assert_eq!(snap.len(), 2);
        assert_eq!(snap[0].message, "second");
        assert_eq!(snap[1].message, "third");

        ring.clear();
        assert!(ring.is_empty());

        let subscriber =
            tracing_subscriber::registry().with(ring.tracing_layer());
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "voxel", "svo ready");
            tracing::error!(target: "gpu", "device lost");
        });

        let captured = ring.snapshot();
        assert_eq!(captured.len(), 2);
        assert_eq!(captured[0].level, CapturedLogLevel::Info);
        assert_eq!(captured[0].target, "voxel");
        assert!(captured[0].message.contains("svo ready"));
        assert_eq!(captured[1].level, CapturedLogLevel::Error);
    }
}
