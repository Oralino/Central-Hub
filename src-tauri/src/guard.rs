//! Keeps a crash (a Rust panic) in one background thread from leaving something waiting for it
//! (T-183). Threads that hold state the owner sees run inside `caught`, and release that state when
//! it returns `None`. Each panic leaves a line in `<app data>/crashes.log`.

use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The log starts over past this size.
const MAX_LOG_BYTES: u64 = 64 * 1024;

static LOG: OnceLock<PathBuf> = OnceLock::new();

/// Runs `f`; `None` when it panicked. `what` names the work in the log. The caller must then put
/// back whatever `f` left half done.
pub fn caught<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    let result = catch_unwind(AssertUnwindSafe(f)).ok();
    if result.is_none() {
        note(&format!("  caught in: {what}"));
    }
    result
}

/// Logs every panic to `<data_dir>/crashes.log`, since a release build has no console. Called once
/// from `run`. Only the place in the code is written: a panic's message can quote a chat.
pub fn log_panics(data_dir: &Path) {
    let _ = LOG.set(data_dir.join("crashes.log"));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map_or("unknown place".into(), |l| {
            format!("{}:{}:{}", l.file(), l.line(), l.column())
        });
        let thread = std::thread::current();
        note(&format!(
            "{} v{} thread '{}' panicked at {place}",
            crate::providers::now_ms(),
            env!("CARGO_PKG_VERSION"),
            thread.name().unwrap_or("unnamed"),
        ));
        default(info);
    }));
}

fn note(line: &str) {
    let Some(path) = LOG.get() else { return };
    let full = std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_LOG_BYTES);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!full)
        .truncate(full)
        .open(path);
    if let Ok(mut file) = file {
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::caught;

    #[test]
    fn a_panic_is_caught_and_a_result_passes_through() {
        assert_eq!(caught("fine", || 7), Some(7));
        assert_eq!(caught("broken", || -> u8 { panic!("test") }), None);
    }
}
