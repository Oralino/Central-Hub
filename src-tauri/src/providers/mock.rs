//! Mock provider: a scripted agent with no model and no network. Used by tests, the UI
//! during development, and the release smoke test ("run a job on the mock provider").

use super::{Provider, ProviderEvent, RunningTask, TaskRequest, Usage};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Replies by echoing the prompt in a few text chunks, with a fake tool step and usage.
/// `step_delay` paces the events so cancellation and streaming can be tested.
pub struct MockProvider {
    pub step_delay: Duration,
}

impl Default for MockProvider {
    fn default() -> Self {
        Self {
            step_delay: Duration::from_millis(50),
        }
    }
}

impl Provider for MockProvider {
    fn name(&self) -> &str {
        "mock"
    }

    fn start(&self, request: TaskRequest) -> RunningTask {
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancelled);
        let delay = self.step_delay;

        thread::spawn(move || {
            let response = format!("Mock reply to: {}", request.prompt);
            let mut script = vec![
                ProviderEvent::Started {
                    model: request.model.clone(),
                    session_id: String::new(),
                },
                ProviderEvent::ToolUse {
                    tool: "read_file".into(),
                    detail: "README.md".into(),
                    summary: None,
                },
            ];
            script.extend(
                response
                    .split_inclusive(' ')
                    .map(|chunk| ProviderEvent::TextDelta {
                        text: chunk.to_string(),
                    }),
            );
            script.push(ProviderEvent::Usage(Usage {
                input_tokens: request.prompt.len() as u64,
                output_tokens: response.len() as u64,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            }));
            script.push(ProviderEvent::Done { response });

            for event in script {
                if flag.load(Ordering::SeqCst) {
                    let _ = tx.send(ProviderEvent::Cancelled);
                    return;
                }
                if tx.send(event).is_err() {
                    return; // receiver dropped: nobody is listening any more
                }
                thread::sleep(delay);
            }
        });

        RunningTask::new(
            rx,
            Box::new(move || cancelled.store(true, Ordering::SeqCst)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> TaskRequest {
        TaskRequest {
            prompt: "build a todo app".into(),
            model: "mock-1".into(),
            history: Vec::new(),
        }
    }

    #[test]
    fn streams_a_full_run_ending_in_done() {
        let provider = MockProvider {
            step_delay: Duration::ZERO,
        };
        let events: Vec<_> = provider.start(request()).events.iter().collect();

        assert_eq!(
            events.first(),
            Some(&ProviderEvent::Started {
                model: "mock-1".into(),
                session_id: String::new()
            })
        );
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                ProviderEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "Mock reply to: build a todo app");
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ProviderEvent::Usage(u) if u.total() > 0))
        );
        assert!(matches!(events.last(), Some(ProviderEvent::Done { .. })));
    }

    #[test]
    fn cancel_stops_the_stream_with_cancelled() {
        let provider = MockProvider {
            step_delay: Duration::from_millis(30),
        };
        let task = provider.start(request());
        let first = task.events.recv().unwrap();
        assert!(matches!(first, ProviderEvent::Started { .. }));

        task.cancel();
        let rest: Vec<_> = task.events.iter().collect();
        assert_eq!(rest.last(), Some(&ProviderEvent::Cancelled));
        assert!(!rest.iter().any(|e| matches!(e, ProviderEvent::Done { .. })));
    }

    #[test]
    fn events_serialize_with_a_kind_tag_for_the_ui() {
        let json = serde_json::to_string(&ProviderEvent::TextDelta { text: "hi".into() }).unwrap();
        assert_eq!(json, r#"{"kind":"text_delta","text":"hi"}"#);
    }
}
