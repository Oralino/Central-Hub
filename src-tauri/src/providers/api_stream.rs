//! One streamed reply from a model's HTTP API: the request, its cancel, and turning the answer's
//! lines into `ProviderEvent`s, with exactly one final event (T-231). Shared by `openai` (OpenAI,
//! Grok API, Central API, Strata), `anthropic_api` and `ollama`, which each give only their URL,
//! headers, body and parser.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::credentials::SecretString;
use super::http::{CancelSlot, SseFeed, stream_lines};
use super::{ProviderEvent, RunningTask, shorten};

/// How long a reply may send nothing; local models can load and think for minutes.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Reads one API's reply. Nothing may follow the event that ends it.
pub trait ReplyParser: Send + 'static {
    /// One server-sent event, or one line with an empty `name` (`Framing::JsonLines`).
    fn event(&mut self, name: &str, data: &str) -> Vec<ProviderEvent>;
    /// The connection closed: the final event, if it hasn't come yet.
    fn closed(&mut self) -> Vec<ProviderEvent>;
}

/// How an API splits its reply into messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framing {
    Sse,
    JsonLines,
}

pub struct ApiRequest {
    pub url: String,
    /// Besides the content type and `accept`. Secrets, as one of them carries the key.
    pub headers: Vec<(&'static str, SecretString)>,
    pub body: Value,
    pub framing: Framing,
}

/// A reply that failed before anything was sent, such as for a missing key.
pub fn failed(error: impl Into<String>) -> RunningTask {
    let (tx, rx) = mpsc::channel();
    let _ = tx.send(ProviderEvent::Failed {
        error: error.into(),
    });
    RunningTask::new(rx, Box::new(|| {}))
}

/// Sends `request` on its own thread and streams the reply through `parser`.
pub fn start(request: ApiRequest, mut parser: impl ReplyParser) -> RunningTask {
    let (tx, rx) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let cancel_slot = Arc::new(CancelSlot::default());
    let (flag, slot) = (Arc::clone(&cancelled), Arc::clone(&cancel_slot));

    thread::spawn(move || {
        let ApiRequest {
            url,
            headers: extra,
            body,
            framing,
        } = request;
        let payload = body.to_string().into_bytes();
        let accept = match framing {
            Framing::Sse => "text/event-stream",
            Framing::JsonLines => "application/x-ndjson",
        };
        let mut headers = vec![("content-type", "application/json"), ("accept", accept)];
        headers.extend(extra.iter().map(|(name, value)| (*name, value.expose())));

        let mut sse = SseFeed::default();
        let mut ended = false;
        let outcome = stream_lines(
            "POST",
            &url,
            &headers,
            Some(&payload),
            &flag,
            &slot,
            IDLE_TIMEOUT,
            &mut |line| {
                // What still comes after Stop doesn't count: Ollama answers a closed connection
                // with an error, which would end the reply as failed.
                if flag.load(Ordering::SeqCst) {
                    return false;
                }
                let events = match framing {
                    Framing::Sse => match sse.line(line) {
                        Some((name, data)) => parser.event(&name, &data),
                        None => return true,
                    },
                    Framing::JsonLines => parser.event("", line),
                };
                for event in events {
                    ended = event.is_terminal();
                    if tx.send(event).is_err() || ended {
                        return false;
                    }
                }
                true
            },
        );
        // The key isn't needed any more: its memory is cleared.
        drop(headers);
        drop(extra);

        if ended {
            return;
        }
        let last = match outcome {
            _ if flag.load(Ordering::SeqCst) => vec![ProviderEvent::Cancelled],
            closed_or_failed => {
                // An event whose closing blank line never came still counts.
                let mut events = sse
                    .flush()
                    .map(|(name, data)| parser.event(&name, &data))
                    .unwrap_or_default();
                if !events.iter().any(ProviderEvent::is_terminal) {
                    match closed_or_failed {
                        Ok(_) => events.extend(parser.closed()),
                        Err(e) => events.push(ProviderEvent::Failed {
                            error: shorten(&e, 300),
                        }),
                    }
                }
                events
            }
        };
        for event in last {
            let _ = tx.send(event);
        }
    });

    RunningTask::new(
        rx,
        Box::new(move || {
            cancelled.store(true, Ordering::SeqCst);
            cancel_slot.abort();
        }),
    )
}
