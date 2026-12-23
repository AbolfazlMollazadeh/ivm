//! Logging: redacted, non-blocking, lossy under pressure.
//!
//! Log lines go through a bounded in-memory queue to a dedicated writer
//! thread. If stderr is full (a stuck pipe) or closed, lines are dropped
//! instead of blocking the engine. The panic hook formats a redacted message
//! and hands it to the same queue; it never writes to stderr directly, so a
//! panicking job cannot hang the process on a blocked stderr.

use crate::config::LogFormat;
use crate::redact::redact;
use std::io::Write;
use tracing_appender::non_blocking::{NonBlocking, NonBlockingBuilder, WorkerGuard};
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

/// Bounded number of queued log lines before new lines are dropped.
pub const LOG_QUEUE_LINES: usize = 4_096;

#[derive(Clone)]
pub struct RedactingWriter {
    inner: NonBlocking,
}

impl Write for RedactingWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        let clean = redact(&text);
        // Ignore queue-full errors: lossy by design.
        let _ = self.inner.write_all(clean.as_bytes());
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for RedactingWriter {
    type Writer = RedactingWriter;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Guard that flushes queued log lines (bounded wait) when dropped.
pub struct LogGuard {
    _guard: WorkerGuard,
}

/// Install the global subscriber and panic hook. Safe to call once.
pub fn init(level: &str, format: LogFormat) -> LogGuard {
    let (nb, guard) = NonBlockingBuilder::default()
        .lossy(true)
        .buffered_lines_limit(LOG_QUEUE_LINES)
        .thread_name("ivm-log")
        .finish(std::io::stderr());
    let writer = RedactingWriter { inner: nb };
    let own: LevelFilter = level.parse().unwrap_or(LevelFilter::INFO);
    let filter = Targets::new()
        .with_target("ivm", own)
        .with_default(LevelFilter::WARN);
    let builder = tracing_subscriber::fmt()
        .with_max_level(own.max(LevelFilter::WARN))
        .with_writer(writer)
        .with_ansi(false)
        .with_target(false);
    let _ = match format {
        LogFormat::Text => builder.finish().with(filter).try_init(),
        LogFormat::Json => builder.json().finish().with(filter).try_init(),
    };
    install_panic_hook();
    LogGuard { _guard: guard }
}

pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "non-string panic payload".to_string());
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        tracing::error!(%thread, %location, message = %redact(&payload), "panic");
    }));
}
