//! Ends an Ollama subagent whose model runs with too little context (T-130). Ollama cuts a prompt
//! that doesn't fit without saying so, and the subagent then makes its answer up. `/v1/messages` takes no `num_ctx`, so the hub can't raise it: it stops
//! the run and says where the owner can.

use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::providers::{ProviderEvent, RunningTask};

/// The least context a subagent can work with, however small its task.
const MIN_CONTEXT: u64 = 24_576;
/// Claude Code's lean prompt and tools for a subagent (about 5k tokens, T-134), and room for a
/// few files and the answer.
const BESIDES_PROMPT: u64 = 16_000;
const PROBE_EVERY: Duration = Duration::from_secs(1);
/// Ollama may not say (a cloud model); after this the run goes on unchecked.
const PROBE_FOR: Duration = Duration::from_secs(60);

/// Marks this error, so it isn't taken for a full context that a fresh session would fix
/// (`quota::is_context_limit_error`).
pub(super) const TOO_SMALL: &str = "tokens of context, too few for a subagent";

/// The context a subagent needs for `sent` tokens: task, diff, rules, and the session a
/// follow-up goes on with.
pub(super) fn needed(sent: u64) -> u64 {
    MIN_CONTEXT.max(sent.saturating_add(BESIDES_PROMPT))
}

/// `task`, stopped with an error once `context` reports a window under `need` (`needed`).
/// `context` gives the window the model runs with, `None` when Ollama doesn't say. Called by
/// `launch_real` for Ollama models.
pub(super) fn watch(
    task: RunningTask,
    label: String,
    need: u64,
    context: impl Fn() -> Option<u64> + Send + 'static,
) -> RunningTask {
    let (events, cancel) = task.into_parts();
    let cancel = Arc::new(Mutex::new(cancel));
    let stop = Arc::clone(&cancel);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        // Set by the model's first output. Before it, Ollama may still hold the model with the
        // window another program asked for, which this run's request then replaces.
        let mut answering: Option<Instant> = None;
        let mut next_probe = Instant::now();
        let mut checking = true;
        loop {
            let event = match events.recv_timeout(PROBE_EVERY) {
                Ok(e) => Some(e),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // The answer is held back for a last look, however soon it comes.
            let last = matches!(event, Some(ProviderEvent::Done { .. }));
            if answering.is_none()
                && matches!(
                    event,
                    Some(
                        ProviderEvent::TextDelta { .. }
                            | ProviderEvent::ThinkingDelta { .. }
                            | ProviderEvent::ToolUse { .. }
                            | ProviderEvent::Done { .. }
                    )
                )
            {
                answering = Some(Instant::now());
            }
            if checking
                && let Some(since) = answering
                && (last || Instant::now() >= next_probe)
            {
                next_probe = Instant::now() + PROBE_EVERY;
                match context() {
                    Some(n) if n < need => {
                        (stop.lock().unwrap_or_else(|e| e.into_inner()))();
                        let _ = tx.send(ProviderEvent::Failed {
                            error: error(&label, n, need),
                        });
                        // Kept open until the process tree has gone, as for any stopped run.
                        while events.recv().is_ok() {}
                        return;
                    }
                    Some(_) => checking = false,
                    None => checking = since.elapsed() < PROBE_FOR,
                }
            }
            if let Some(e) = event
                && tx.send(e).is_err()
            {
                return;
            }
        }
    });
    RunningTask::new(
        rx,
        Box::new(move || (cancel.lock().unwrap_or_else(|e| e.into_inner()))()),
    )
}

fn error(label: &str, context: u64, need: u64) -> String {
    format!(
        "Ollama runs {label} with {context} {TOO_SMALL} (it needs at least {need}), so it would only see part of its task. Ask the owner to raise the context length in the Ollama app's settings (or set OLLAMA_CONTEXT_LENGTH and restart Ollama; Ollama advises 64000), or use another model."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A run that has already sent `text` and its answer; its stream ends when it is stopped.
    fn run(context: Option<u64>) -> (Vec<ProviderEvent>, bool) {
        let (tx, rx) = channel();
        tx.send(ProviderEvent::TextDelta { text: "hi".into() })
            .unwrap();
        tx.send(ProviderEvent::Done {
            response: "hi".into(),
        })
        .unwrap();
        let open = Arc::new(Mutex::new(Some(tx)));
        let stopped = Arc::new(AtomicBool::new(false));
        let (o, s) = (Arc::clone(&open), Arc::clone(&stopped));
        let task = RunningTask::new(
            rx,
            Box::new(move || {
                s.store(true, Ordering::SeqCst);
                o.lock().unwrap().take();
            }),
        );
        let (events, _cancel) =
            watch(task, "llama".into(), needed(30_000), move || context).into_parts();
        if context.is_none_or(|n| n >= needed(30_000)) {
            open.lock().unwrap().take();
        }
        (events.iter().collect(), stopped.load(Ordering::SeqCst))
    }

    #[test]
    fn a_large_diff_needs_more_context_than_a_question() {
        assert_eq!(needed(500), MIN_CONTEXT);
        assert_eq!(needed(30_000), 46_000);
        assert!(run(Some(32_768)).1, "the diff wouldn't fit");
    }

    #[test]
    fn a_model_with_too_little_context_fails_instead_of_answering() {
        let (events, stopped) = run(Some(4096));
        assert!(stopped);
        let [ProviderEvent::Failed { error }] = &events[..] else {
            panic!("{events:?}");
        };
        assert!(error.contains("4096") && error.contains("OLLAMA_CONTEXT_LENGTH"));
        // Not a full context: a fresh session would hit the same wall.
        assert!(!super::super::quota::is_context_limit_error(error));
    }

    #[test]
    fn enough_or_unknown_context_changes_nothing() {
        for context in [Some(65_536), None] {
            let (events, stopped) = run(context);
            assert!(!stopped);
            assert!(
                matches!(&events[..], [_, ProviderEvent::Done { .. }]),
                "{events:?}"
            );
        }
    }

    #[test]
    fn nothing_is_asked_before_the_model_answers() {
        let (tx, rx) = channel();
        tx.send(ProviderEvent::Started {
            model: "llama".into(),
            session_id: "s".into(),
        })
        .unwrap();
        drop(tx);
        let task = RunningTask::new(rx, Box::new(|| {}));
        let (events, _cancel) = watch(task, "llama".into(), needed(0), || Some(4096)).into_parts();
        assert!(matches!(
            &events.iter().collect::<Vec<_>>()[..],
            [ProviderEvent::Started { .. }]
        ));
    }

    #[test]
    fn stopping_the_watched_run_stops_the_run_itself() {
        let (tx, rx) = channel::<ProviderEvent>();
        let open = Mutex::new(Some(tx));
        let task = RunningTask::new(rx, Box::new(move || drop(open.lock().unwrap().take())));
        let (events, cancel) = watch(task, "llama".into(), needed(0), || None).into_parts();
        cancel();
        assert_eq!(events.iter().count(), 0);
    }
}
