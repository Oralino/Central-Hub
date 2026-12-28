//! What a provider attached to its tool calls and wants back with the next request (T-193).
//! Google's Gemini 3 and 4 refuse a request whose tool call lost its `thought_signature`, and
//! neither Claude Code nor Codex has a place for it, so the relay remembers it by call id.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

/// Tool calls remembered; the oldest goes first. A long chat makes a few hundred.
const MAX_KEPT: usize = 5_000;
/// A larger attachment isn't kept.
const MAX_CHARS: usize = 64 * 1024;
/// Google's documented stand-in for a call it has no signature for: one made by another model,
/// or before Central restarted.
const STAND_IN: &str = "skip_thought_signature_validator";

#[derive(Default)]
struct Kept {
    /// By provider and call id.
    by_call: HashMap<(String, String), Value>,
    order: VecDeque<(String, String)>,
}

#[derive(Default)]
pub struct Signatures(Mutex<Kept>);

impl Signatures {
    /// Remembers what came with the tool calls of an answer, or of one chunk of it. Called by
    /// `relay` on the provider's own JSON, before it is translated.
    pub fn keep(&self, entry: &str, answer: &Value) {
        for choice in answer["choices"].as_array().into_iter().flatten() {
            let calls = ["delta", "message"]
                .iter()
                .find_map(|k| choice[*k]["tool_calls"].as_array());
            for call in calls.into_iter().flatten() {
                let extra = &call["extra_content"];
                let Some(id) = call["id"].as_str().filter(|id| !id.is_empty()) else {
                    continue;
                };
                if !extra.is_object() || extra.to_string().len() > MAX_CHARS {
                    continue;
                }
                let key = (entry.to_string(), id.to_string());
                let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                if kept.by_call.insert(key.clone(), extra.clone()).is_none() {
                    kept.order.push_back(key);
                    if kept.order.len() > MAX_KEPT
                        && let Some(oldest) = kept.order.pop_front()
                    {
                        kept.by_call.remove(&oldest);
                    }
                }
            }
        }
    }

    /// Puts them back on the tool calls of a Chat Completions request to the same provider.
    /// Called by `relay` for each candidate.
    pub fn restore(&self, entry: &str, model: &str, chat: &mut Value) {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let messages = chat.get_mut("messages").and_then(Value::as_array_mut);
        for message in messages.into_iter().flatten() {
            let Some(calls) = message.get_mut("tool_calls").and_then(Value::as_array_mut) else {
                continue;
            };
            for call in calls.iter_mut() {
                let id = call["id"].as_str().unwrap_or_default().to_string();
                if call["extra_content"].is_null()
                    && let Some(extra) = kept.by_call.get(&(entry.to_string(), id))
                {
                    call["extra_content"] = extra.clone();
                }
            }
            // Of calls made together only the first has one.
            if entry == "google"
                && model.starts_with("gemini")
                && let Some(first) = calls.first_mut()
                && first["extra_content"]["google"]["thought_signature"].is_null()
            {
                first["extra_content"] = json!({"google": {"thought_signature": STAND_IN}});
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Value {
        json!({"messages": [
            {"role": "user", "content": "hi"},
            {"role": "assistant", "tool_calls": [{"id": "a"}, {"id": "b"}]},
            {"role": "tool", "tool_call_id": "a", "content": "x"},
        ]})
    }

    #[test]
    fn a_signature_goes_back_to_the_provider_it_came_from() {
        let s = Signatures::default();
        let extra = json!({"google": {"thought_signature": "sig"}});
        for part in ["delta", "message"] {
            s.keep(
                "google",
                &json!({"choices": [{part: {"tool_calls": [{"id": "a", "extra_content": extra}]}}]}),
            );
        }
        let mut chat = request();
        s.restore("google", "gemini-3.6-flash", &mut chat);
        let calls = &chat["messages"][1]["tool_calls"];
        assert_eq!(calls[0]["extra_content"], extra);
        assert!(calls[1]["extra_content"].is_null());
        let mut other = request();
        s.restore("groq", "m", &mut other);
        assert_eq!(other, request());
    }

    #[test]
    fn a_gemini_call_without_one_gets_the_stand_in() {
        let s = Signatures::default();
        let mut chat = request();
        s.restore("google", "gemini-3.6-flash", &mut chat);
        let calls = &chat["messages"][1]["tool_calls"];
        assert_eq!(
            calls[0]["extra_content"]["google"]["thought_signature"],
            STAND_IN
        );
        assert!(calls[1]["extra_content"].is_null());
        let mut gemma = request();
        s.restore("google", "gemma-4-31b-it", &mut gemma);
        assert_eq!(gemma, request());
        let mut empty = json!({});
        s.restore("google", "gemini-3.6-flash", &mut empty);
    }

    #[test]
    fn the_oldest_is_forgotten_first() {
        let s = Signatures::default();
        for i in 0..=MAX_KEPT {
            s.keep("g", &json!({"choices": [{"delta": {"tool_calls": [{"id": i.to_string(), "extra_content": {}}]}}]}));
        }
        let kept = s.0.lock().unwrap();
        assert_eq!(kept.by_call.len(), MAX_KEPT);
        assert!(!kept.by_call.contains_key(&("g".into(), "0".into())));
    }
}
