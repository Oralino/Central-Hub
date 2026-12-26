//! Keeps a crash (a Rust panic) in one background thread from leaving something waiting for it
//! (T-183). Threads that hold state the owner sees run inside `caught`, and release that state when
//! it returns `None`. Each panic leaves a line in `<app data>/crashes.log`.

use std::future::{Future, poll_fn};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::OnceLock;
use std::task::Poll;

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

/// What the UI gets when a command crashed.
pub const COMMAND_CRASHED: &str = "Central had a problem with that. Try again";

/// Runs an async command's body so that a panic answers the call with an error. Tauri would leave
/// the call without any answer, and whatever waits for it waits until a restart. Every `async fn`
/// command wraps its body in this; the others are guarded by `run_command` in `lib.rs`.
pub async fn answered<T>(body: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    let mut body = pin!(body);
    poll_fn(|cx| {
        caught("an async command", || body.as_mut().poll(cx))
            .unwrap_or_else(|| Poll::Ready(Err(COMMAND_CRASHED.into())))
    })
    .await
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
    use super::{COMMAND_CRASHED, answered, caught};

    #[test]
    fn a_panic_is_caught_and_a_result_passes_through() {
        assert_eq!(caught("fine", || 7), Some(7));
        assert_eq!(caught("broken", || -> u8 { panic!("test") }), None);
    }

    #[test]
    fn a_crashed_async_command_answers_with_an_error() {
        let run = |crash: bool| {
            tauri::async_runtime::block_on(answered(async move {
                tauri::async_runtime::spawn_blocking(|| ()).await.unwrap();
                if crash {
                    panic!("test");
                }
                Ok(7)
            }))
        };
        assert_eq!(run(false), Ok(7));
        assert_eq!(run(true), Err(COMMAND_CRASHED.to_string()));
    }

    /// Every command answers its call even when it crashes: a plain function through
    /// `run_command`, an `async fn` through `answered`, and `ASYNC_COMMANDS` names just those.
    #[test]
    fn every_command_is_guarded() {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    files(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut all = Vec::new();
        files(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut all,
        );
        // Split so this file has no command of its own.
        let mark = concat!("#[tauri::", "command");
        let mut found = Vec::new();
        for path in all {
            let text = std::fs::read_to_string(&path)
                .unwrap()
                .replace("\r\n", "\n");
            for part in text.split(mark).skip(1) {
                let end = part.find("\n}\n").unwrap_or(part.len());
                let command = &part[..end];
                let place = path.display();
                assert!(
                    command.starts_with(']'),
                    "{place}: use the plain attribute, `run_command` keeps it off the UI thread"
                );
                let (head, rest) = command.split_once("fn ").unwrap();
                let name = rest.split(['(', '<']).next().unwrap();
                if head.ends_with("async ") {
                    assert!(command.contains("guard::answered("), "{place}: {name}");
                    found.push(name.to_string());
                }
            }
        }
        found.sort();
        assert!(found.len() > 20);
        assert_eq!(found, crate::ASYNC_COMMANDS);
    }
}
