//! Shared pure helpers for translating between Chat Completions and the agent CLI formats
//! (Anthropic Messages and OpenAI Responses) (T-193).

use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Generates a process-unique identifier with `prefix` without I/O.
/// Called by `messages` and `responses` when a provider omits message, item, or call IDs.
pub(crate) fn next_id(prefix: &str) -> String {
    let n = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{n}")
}

/// Formats one SSE frame as `event: <name>\ndata: <json>\n\n`.
/// Called by both stream translators to guarantee a uniform wire framing.
pub(crate) fn format_sse(event: &str, data: &Value) -> String {
    let payload = serde_json::to_string(data).unwrap_or_else(|_| "{}".to_string());
    format!("event: {event}\ndata: {payload}\n\n")
}

/// Normalized token usage extracted from a Chat Completions `usage` object.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct UsageInfo {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub cached_tokens: u64,
    pub cache_creation_tokens: u64,
    pub reasoning_tokens: u64,
}

/// Extracts token counts from a Chat Completions `usage` object, tolerating provider variants.
/// Called by both `messages` and `responses` for non-streaming and final streaming usage chunks.
pub(crate) fn extract_usage(usage: Option<&Value>) -> Option<UsageInfo> {
    let obj = usage?.as_object()?;
    let prompt_tokens = obj
        .get("prompt_tokens")
        .or_else(|| obj.get("input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let completion_tokens = obj
        .get("completion_tokens")
        .or_else(|| obj.get("output_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total_tokens = obj
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens));

    let cached_tokens = obj
        .get("prompt_tokens_details")
        .and_then(|d| d.get("cached_tokens"))
        .and_then(Value::as_u64)
        .or_else(|| obj.get("cache_read_input_tokens").and_then(Value::as_u64))
        .or_else(|| obj.get("prompt_cache_hit_tokens").and_then(Value::as_u64))
        .unwrap_or(0);

    let cache_creation_tokens = obj
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let reasoning_tokens = obj
        .get("completion_tokens_details")
        .and_then(|d| d.get("reasoning_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    Some(UsageInfo {
        prompt_tokens,
        completion_tokens,
        total_tokens,
        cached_tokens,
        cache_creation_tokens,
        reasoning_tokens,
    })
}

/// Reads non-empty `reasoning_content` or `reasoning` text from a Chat Completions message/delta.
/// Called by `messages` to emit thinking blocks and deltas without dropping whitespace tokens.
pub(crate) fn extract_reasoning(obj: &Value) -> Option<&str> {
    for key in ["reasoning_content", "reasoning"] {
        if let Some(s) = obj.get(key).and_then(Value::as_str)
            && !s.is_empty()
        {
            return Some(s);
        }
    }
    None
}

/// Extracts plain text from a Chat Completions message `content` field (string or part array).
/// Called by non-streaming response translators to handle providers returning structured parts.
pub(crate) fn extract_chat_text(content: Option<&Value>) -> String {
    let Some(val) = content else {
        return String::new();
    };
    if let Some(s) = val.as_str() {
        return s.to_string();
    }
    if let Some(parts) = val.as_array() {
        let mut out = String::new();
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                out.push_str(text);
            }
        }
        return out;
    }
    String::new()
}

/// Converts a tool call's arguments value into a non-empty JSON string (defaulting to `"{}"`).
/// Called when translating requests and non-streaming responses to keep arguments valid JSON text.
pub(crate) fn normalize_args_string(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => {
            if s.trim().is_empty() {
                "{}".to_string()
            } else {
                s.clone()
            }
        }
        Some(Value::Null) | None => "{}".to_string(),
        Some(other) => serde_json::to_string(other).unwrap_or_else(|_| "{}".to_string()),
    }
}

/// Parses a Chat Completions tool call's arguments into a JSON object for Anthropic `tool_use`.
/// Falls back to an empty object on empty, malformed, or non-object provider arguments.
pub(crate) fn parse_args_object(val: Option<&Value>) -> Value {
    match val {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(Value::String(s)) => {
            if s.trim().is_empty() {
                json!({})
            } else {
                match serde_json::from_str::<Value>(s) {
                    Ok(Value::Object(map)) => Value::Object(map),
                    _ => json!({}),
                }
            }
        }
        _ => json!({}),
    }
}

/// Extracts an upstream error message from a Chat Completions chunk when `error` is present.
/// Called by both stream translators so inline provider errors map cleanly to `fail()`.
pub(crate) fn extract_error_message(chunk: &Value) -> Option<String> {
    let err = chunk.get("error")?;
    if err.is_null() {
        return None;
    }
    if let Some(s) = err.as_str() {
        return Some(s.to_string());
    }
    if let Some(msg) = err.get("message").and_then(Value::as_str) {
        return Some(msg.to_string());
    }
    Some(serde_json::to_string(err).unwrap_or_else(|_| "Provider stream error".to_string()))
}

/// Parsed fields of one incoming `delta.tool_calls` element from a Chat Completions chunk.
pub(crate) struct IncomingToolDelta<'a> {
    pub index: Option<usize>,
    pub id: Option<&'a str>,
    pub name: Option<&'a str>,
    pub arguments: Option<Cow<'a, str>>,
}

/// Extracts `index`, `id`, `function.name`, and `function.arguments` from a streaming tool delta.
/// Handles missing fields and object-typed arguments safely without panicking.
pub(crate) fn parse_tool_delta(tc: &Value) -> IncomingToolDelta<'_> {
    let index = tc
        .get("index")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    let id = tc
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let func = tc.get("function");
    let name = func
        .and_then(|f| f.get("name"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let arguments = func.and_then(|f| f.get("arguments")).and_then(|v| match v {
        Value::String(s) => Some(Cow::Borrowed(s.as_str())),
        Value::Null => None,
        other => serde_json::to_string(other).ok().map(Cow::Owned),
    });
    IncomingToolDelta {
        index,
        id,
        name,
        arguments,
    }
}

/// Metadata tracked per open tool call slot so missing indices or IDs resolve to the right call.
pub(crate) trait ToolSlotMeta {
    fn provider_index(&self) -> Option<usize>;
    fn provider_id(&self) -> Option<&str>;
    fn has_name(&self) -> bool;
}

/// Resolves an incoming streaming tool delta to an existing slot index or `None` for a new slot.
/// Handles omitted `index`, omitted `id`, and providers that reuse `index: 0` with a new `id`.
pub(crate) fn resolve_tool_slot<T: ToolSlotMeta>(
    slots: &[T],
    delta: &IncomingToolDelta<'_>,
) -> Option<usize> {
    // 1. Exact ID match always wins when the provider sends a known call ID.
    if let Some(id) = delta.id
        && let Some(pos) = slots.iter().position(|s| s.provider_id() == Some(id))
    {
        return Some(pos);
    }

    // 2. Match by provider index unless a distinct non-empty ID signals a new call reusing index 0.
    if let Some(idx) = delta.index {
        if let Some(pos) = slots.iter().rposition(|s| s.provider_index() == Some(idx)) {
            let existing_id = slots.get(pos).and_then(ToolSlotMeta::provider_id);
            let id_conflict = match (delta.id, existing_id) {
                (Some(new_id), Some(existing_id)) => new_id != existing_id,
                _ => false,
            };
            if !id_conflict {
                return Some(pos);
            }
        }
        return None;
    }

    // 3. No index: a new ID or a new name after the latest slot already has a name starts a new call.
    if delta.id.is_some() {
        return None;
    }
    if let Some(last) = slots.last() {
        if delta.name.is_some() && last.has_name() {
            return None;
        }
        return Some(slots.len() - 1);
    }
    None
}
