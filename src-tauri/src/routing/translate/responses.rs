//! OpenAI Responses (Codex) to and from Chat Completions (T-193).

use serde_json::{Map, Value, json};
use std::collections::HashSet;

use super::common::{
    ToolSlotMeta, UsageInfo, extract_chat_text, extract_error_message, extract_usage, format_sse,
    next_id, normalize_args_string, parse_tool_delta, resolve_tool_slot,
};

/// Turns a request into a Chat Completions body for `model` (the provider's own model name).
/// Err is a sentence for the client's 400 answer.
pub fn request_to_chat(body: &Value, model: &str) -> Result<Value, String> {
    let Some(obj) = body.as_object() else {
        return Err("Request body must be a JSON object.".into());
    };
    let Some(raw_input) = obj.get("input") else {
        return Err("Request must include input.".into());
    };

    let mut out_messages: Vec<Value> = Vec::new();

    if let Some(instructions) = obj
        .get("instructions")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        out_messages.push(json!({
            "role": "system",
            "content": instructions,
        }));
    }

    match raw_input {
        Value::String(s) => {
            out_messages.push(json!({
                "role": "user",
                "content": s,
            }));
        }
        Value::Array(items) => {
            translate_input_items(items, &mut out_messages);
        }
        _ => {
            return Err("Request input must be a string or an array of items.".into());
        }
    }

    let mut out = Map::new();
    out.insert("model".into(), Value::String(model.to_string()));
    out.insert("messages".into(), Value::Array(out_messages));

    if let Some(v) = obj.get("max_output_tokens").filter(|v| v.is_number()) {
        out.insert("max_tokens".into(), v.clone());
    }
    if let Some(v) = obj.get("temperature").filter(|v| v.is_number()) {
        out.insert("temperature".into(), v.clone());
    }
    if let Some(v) = obj.get("top_p").filter(|v| v.is_number()) {
        out.insert("top_p".into(), v.clone());
    }
    if let Some(v) = obj.get("parallel_tool_calls").and_then(Value::as_bool) {
        out.insert("parallel_tool_calls".into(), Value::Bool(v));
    }
    if let Some(rf) = obj
        .get("text")
        .and_then(|t| t.get("format"))
        .and_then(translate_text_format)
    {
        out.insert("response_format".into(), rf);
    }
    if let Some(stream) = obj.get("stream").and_then(Value::as_bool) {
        out.insert("stream".into(), Value::Bool(stream));
        if stream {
            out.insert("stream_options".into(), json!({ "include_usage": true }));
        }
    }

    let had_tools_field = obj.get("tools").and_then(Value::as_array).is_some();
    let translated_tools = translate_tools(obj.get("tools"));
    let all_tools_dropped = had_tools_field && translated_tools.is_empty();
    if !translated_tools.is_empty() {
        out.insert("tools".into(), Value::Array(translated_tools));
    }

    if !all_tools_dropped && let Some(tc) = obj.get("tool_choice").and_then(translate_tool_choice) {
        out.insert("tool_choice".into(), tc);
    }

    Ok(Value::Object(out))
}

/// Collects the names of all `type: "custom"` tools declared in a Responses request body.
/// Called by `response_for_request` and `StreamTranslator::for_request` to map calls back.
fn custom_tool_names(body: &Value) -> HashSet<String> {
    let mut names = HashSet::new();
    let Some(tools) = body.get("tools").and_then(Value::as_array) else {
        return names;
    };
    for tool in tools {
        if tool.get("type").and_then(Value::as_str) == Some("custom")
            && let Some(name) = tool
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        {
            names.insert(name.to_string());
        }
    }
    names
}

/// Converts Responses `input` items into Chat Completions messages, merging adjacent assistant
/// tool calls and keeping tool outputs contiguous before flushing any images moved from outputs.
fn translate_input_items(items: &[Value], out: &mut Vec<Value>) {
    let mut pending_tool_images: Vec<Value> = Vec::new();

    for item in items {
        let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
        let is_tool_output = matches!(
            item_type,
            "function_call_output" | "custom_tool_call_output"
        );
        if !is_tool_output && !pending_tool_images.is_empty() {
            let imgs = std::mem::take(&mut pending_tool_images);
            out.push(json!({ "role": "user", "content": imgs }));
        }

        match item_type {
            "reasoning" => {
                // Provider reasoning items are dropped on the wire to Chat Completions.
            }
            "message" => {
                if let Some(msg) = translate_message_item(item) {
                    out.push(msg);
                }
            }
            "function_call" => {
                let call = translate_function_call_item(item);
                append_assistant_tool_call(out, call);
            }
            "custom_tool_call" => {
                let call = translate_custom_tool_call_item(item);
                append_assistant_tool_call(out, call);
            }
            "function_call_output" | "custom_tool_call_output" => {
                let msg = translate_tool_output_item(item, &mut pending_tool_images);
                out.push(msg);
            }
            "" if item.get("role").and_then(Value::as_str).is_some() => {
                if let Some(msg) = translate_message_item(item) {
                    out.push(msg);
                }
            }
            _ => {
                // Ignore unknown or built-in items safely.
            }
        }
    }

    if !pending_tool_images.is_empty() {
        out.push(json!({ "role": "user", "content": pending_tool_images }));
    }
}

/// Translates a Responses `message` item (`input_text`, `output_text`, `input_image`) into a
/// Chat Completions message. Maps `"developer"` to `"system"` for wide provider support.
fn translate_message_item(item: &Value) -> Option<Value> {
    let raw_role = item.get("role").and_then(Value::as_str)?;
    let role = match raw_role {
        "developer" | "system" => "system",
        "assistant" => "assistant",
        "user" => "user",
        _ => return None,
    };

    let Some(content) = item.get("content") else {
        return Some(json!({ "role": role, "content": "" }));
    };
    if let Some(s) = content.as_str() {
        return Some(json!({ "role": role, "content": s }));
    }
    let Some(parts) = content.as_array() else {
        return Some(json!({ "role": role, "content": "" }));
    };

    let mut out_parts: Vec<Value> = Vec::new();
    let mut has_image = false;

    for part in parts {
        let part_type = part.get("type").and_then(Value::as_str).unwrap_or("");
        match part_type {
            "input_text" | "output_text" | "text" => {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    out_parts.push(json!({ "type": "text", "text": text }));
                }
            }
            "refusal" => {
                if let Some(text) = part.get("refusal").and_then(Value::as_str) {
                    out_parts.push(json!({ "type": "text", "text": text }));
                }
            }
            "input_image" => {
                if let Some(img) = translate_input_image(part) {
                    has_image = true;
                    out_parts.push(img);
                }
            }
            _ => {}
        }
    }

    if !has_image {
        let joined: String = out_parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        Some(json!({ "role": role, "content": joined }))
    } else {
        Some(json!({ "role": role, "content": out_parts }))
    }
}

/// Converts a Responses `input_image` content part into a Chat Completions `image_url` part.
/// Supports both string `image_url` (Responses format) and nested `{ url, detail }` objects.
fn translate_input_image(part: &Value) -> Option<Value> {
    let mut image_url_obj = Map::new();
    match part.get("image_url") {
        Some(Value::String(url)) if !url.is_empty() => {
            image_url_obj.insert("url".into(), Value::String(url.clone()));
            if let Some(detail) = part
                .get("detail")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                image_url_obj.insert("detail".into(), Value::String(detail.to_string()));
            }
        }
        Some(Value::Object(obj)) => {
            let url = obj
                .get("url")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())?;
            image_url_obj.insert("url".into(), Value::String(url.to_string()));
            if let Some(detail) = obj
                .get("detail")
                .or_else(|| part.get("detail"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                image_url_obj.insert("detail".into(), Value::String(detail.to_string()));
            }
        }
        _ => return None,
    }
    Some(json!({
        "type": "image_url",
        "image_url": Value::Object(image_url_obj),
    }))
}

/// Converts a Responses `function_call` input item into a Chat Completions `tool_calls` entry.
fn translate_function_call_item(item: &Value) -> Value {
    let call_id = item
        .get("call_id")
        .or_else(|| item.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| next_id("call"));
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let arguments = normalize_args_string(item.get("arguments"));
    json!({
        "id": call_id,
        "type": "function",
        "function": {
            "name": name,
            "arguments": arguments,
        }
    })
}

/// Converts a Responses `custom_tool_call` input item into a Chat Completions `tool_calls` entry
/// by wrapping its freeform string `input` as JSON `{"input": "..."}`.
fn translate_custom_tool_call_item(item: &Value) -> Value {
    let call_id = item
        .get("call_id")
        .or_else(|| item.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| next_id("call"));
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let raw_input = match item.get("input") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
    };
    let arguments =
        serde_json::to_string(&json!({ "input": raw_input })).unwrap_or_else(|_| "{}".to_string());
    json!({
        "id": call_id,
        "type": "function",
        "function": {
            "name": name,
            "arguments": arguments,
        }
    })
}

/// Appends a tool call to the immediately preceding assistant message if one exists, or starts a
/// new assistant message so multi-call turns stay valid Chat Completions history.
fn append_assistant_tool_call(out: &mut Vec<Value>, call: Value) {
    if let Some(last) = out.last_mut()
        && last.get("role").and_then(Value::as_str) == Some("assistant")
        && let Some(obj) = last.as_object_mut()
    {
        if let Some(arr) = obj.get_mut("tool_calls").and_then(Value::as_array_mut) {
            arr.push(call);
        } else {
            obj.insert("tool_calls".into(), Value::Array(vec![call]));
        }
        return;
    }
    out.push(json!({
        "role": "assistant",
        "content": Value::Null,
        "tool_calls": [call],
    }));
}

/// Converts a Responses `function_call_output` or `custom_tool_call_output` item into a
/// `role: "tool"` message, collecting any embedded `input_image` parts into `pending_images`.
fn translate_tool_output_item(item: &Value, pending_images: &mut Vec<Value>) -> Value {
    let call_id = item
        .get("call_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut text_parts: Vec<String> = Vec::new();
    let mut found_image = false;

    match item.get("output") {
        Some(Value::String(s)) => text_parts.push(s.clone()),
        Some(Value::Array(parts)) => {
            for part in parts {
                let ptype = part.get("type").and_then(Value::as_str).unwrap_or("");
                match ptype {
                    "input_text" | "output_text" | "text" => {
                        if let Some(t) = part.get("text").and_then(Value::as_str) {
                            text_parts.push(t.to_string());
                        }
                    }
                    "input_image" => {
                        if let Some(img) = translate_input_image(part) {
                            found_image = true;
                            pending_images.push(img);
                        }
                    }
                    _ => {}
                }
            }
        }
        Some(Value::Null) | None => {}
        Some(other) => {
            if let Ok(s) = serde_json::to_string(other) {
                text_parts.push(s);
            }
        }
    }

    let mut content = text_parts.join("\n");
    if content.is_empty() && found_image {
        content = "[Image attached in following user message]".to_string();
    }

    json!({
        "role": "tool",
        "tool_call_id": call_id,
        "content": content,
    })
}

/// Translates Responses `tools`: keeps `function` tools, wraps `custom` freeform tools as a
/// function with one string `input` field, and drops all other built-in tools.
fn translate_tools(tools: Option<&Value>) -> Vec<Value> {
    let Some(arr) = tools.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for tool in arr {
        let kind = tool.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "function" => {
                // Responses uses flat fields; also accept nested `function` defensively.
                let src = tool
                    .get("function")
                    .filter(|v| v.is_object())
                    .unwrap_or(tool);
                let Some(name) = src
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let mut func = Map::new();
                func.insert("name".into(), Value::String(name.to_string()));
                if let Some(desc) = src.get("description").and_then(Value::as_str) {
                    func.insert("description".into(), Value::String(desc.to_string()));
                }
                let params = src
                    .get("parameters")
                    .filter(|v| v.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
                func.insert("parameters".into(), params);
                if let Some(strict) = src.get("strict").and_then(Value::as_bool) {
                    func.insert("strict".into(), Value::Bool(strict));
                }
                out.push(json!({
                    "type": "function",
                    "function": Value::Object(func),
                }));
            }
            "custom" => {
                let Some(name) = tool
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let mut func = Map::new();
                func.insert("name".into(), Value::String(name.to_string()));
                if let Some(desc) = tool.get("description").and_then(Value::as_str) {
                    func.insert("description".into(), Value::String(desc.to_string()));
                }
                func.insert(
                    "parameters".into(),
                    json!({
                        "type": "object",
                        "properties": {
                            "input": {
                                "type": "string",
                                "description": "The raw input for the tool."
                            }
                        },
                        "required": ["input"],
                        "additionalProperties": false
                    }),
                );
                out.push(json!({
                    "type": "function",
                    "function": Value::Object(func),
                }));
            }
            _ => {
                // Drop built-in tools (web_search, file_search, code_interpreter, mcp, etc.).
            }
        }
    }
    out
}

/// Translates Responses `tool_choice` into Chat Completions `tool_choice`.
/// Maps both `function` and `custom` named choices to Chat Completions function choices.
fn translate_tool_choice(tc: &Value) -> Option<Value> {
    if let Some(s) = tc.as_str() {
        return match s {
            "auto" | "none" | "required" => Some(Value::String(s.to_string())),
            _ => None,
        };
    }
    let obj = tc.as_object()?;
    let kind = obj.get("type").and_then(Value::as_str)?;
    match kind {
        "function" | "custom" => {
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())?;
            Some(json!({
                "type": "function",
                "function": { "name": name }
            }))
        }
        "allowed_tools" => {
            let mode = obj
                .get("mode")
                .and_then(Value::as_str)
                .filter(|m| matches!(*m, "auto" | "none" | "required"))
                .unwrap_or("auto");
            Some(Value::String(mode.to_string()))
        }
        _ => None,
    }
}

/// Translates Responses `text.format` into Chat Completions `response_format`, nesting
/// `json_schema` metadata under `json_schema: { name, schema, ... }` as Chat Completions expects.
fn translate_text_format(fmt: &Value) -> Option<Value> {
    let obj = fmt.as_object()?;
    let kind = obj.get("type").and_then(Value::as_str)?;
    match kind {
        "text" => Some(json!({ "type": "text" })),
        "json_object" => Some(json!({ "type": "json_object" })),
        "json_schema" => {
            let mut inner = Map::new();
            if let Some(name) = obj.get("name").and_then(Value::as_str) {
                inner.insert("name".into(), Value::String(name.to_string()));
            }
            if let Some(desc) = obj.get("description").and_then(Value::as_str) {
                inner.insert("description".into(), Value::String(desc.to_string()));
            }
            if let Some(schema) = obj.get("schema") {
                inner.insert("schema".into(), schema.clone());
            }
            if let Some(strict) = obj.get("strict").and_then(Value::as_bool) {
                inner.insert("strict".into(), Value::Bool(strict));
            }
            Some(json!({
                "type": "json_schema",
                "json_schema": Value::Object(inner),
            }))
        }
        _ => None,
    }
}

/// Extracts the freeform string `input` from a Chat Completions tool call's JSON arguments for a
/// custom tool, falling back to the raw string if the provider did not wrap it in `{"input":...}`.
fn extract_custom_tool_input(raw_args: &str) -> String {
    if raw_args.trim().is_empty() {
        return String::new();
    }
    match serde_json::from_str::<Value>(raw_args) {
        Ok(Value::Object(map)) => match map.get("input") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) => String::new(),
            Some(other) => serde_json::to_string(other).unwrap_or_default(),
            None if map.is_empty() => String::new(),
            None => raw_args.to_string(),
        },
        Ok(Value::String(s)) => s,
        _ => raw_args.to_string(),
    }
}

/// Formats normalized `UsageInfo` into an OpenAI Responses `usage` object.
fn responses_usage(usage: UsageInfo) -> Value {
    json!({
        "input_tokens": usage.prompt_tokens,
        "input_tokens_details": {
            "cached_tokens": usage.cached_tokens,
        },
        "output_tokens": usage.completion_tokens,
        "output_tokens_details": {
            "reasoning_tokens": usage.reasoning_tokens,
        },
        "total_tokens": usage.total_tokens,
    })
}

/// Fields needed to assemble a Responses `response` JSON envelope.
struct ResponseEnvelope<'a> {
    id: &'a str,
    created_at: u64,
    model: &'a str,
    status: &'a str,
    error: Value,
    incomplete_details: Value,
    output: Vec<Value>,
    usage: Option<UsageInfo>,
}

/// Builds a Responses `response` envelope shared by non-streaming and streaming terminal events.
fn build_response_object(env: ResponseEnvelope<'_>) -> Value {
    let usage_val = env.usage.map(responses_usage).unwrap_or(Value::Null);
    json!({
        "id": env.id,
        "object": "response",
        "created_at": env.created_at,
        "status": env.status,
        "error": env.error,
        "incomplete_details": env.incomplete_details,
        "model": env.model,
        "output": env.output,
        "usage": usage_val,
    })
}

/// Turns a finished Chat Completions answer into this format; `model` is the name the client used.
pub fn response_from_chat(chat: &Value, model: &str) -> Value {
    response_for_request(chat, model, &Value::Null)
}

/// Turns a finished Chat Completions answer into a Responses object, using `body` to detect
/// `type: "custom"` tools so their calls become `custom_tool_call` output items.
pub fn response_for_request(chat: &Value, model: &str, body: &Value) -> Value {
    let custom_tools = custom_tool_names(body);

    let id = chat
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.starts_with("resp_") {
                s.to_string()
            } else {
                format!("resp_{s}")
            }
        })
        .unwrap_or_else(|| next_id("resp"));
    let created_at = chat.get("created").and_then(Value::as_u64).unwrap_or(0);

    let choice = chat
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first());
    let message = choice.and_then(|c| c.get("message"));
    let finish_reason = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(Value::as_str);

    let mut output: Vec<Value> = Vec::new();
    let mut output_text = String::new();

    if let Some(msg) = message {
        let text = extract_chat_text(msg.get("content"));
        if !text.is_empty() {
            output_text = text.clone();
            output.push(json!({
                "id": next_id("msg"),
                "type": "message",
                "status": "completed",
                "role": "assistant",
                "content": [{
                    "type": "output_text",
                    "text": text,
                    "annotations": [],
                }],
            }));
        }

        if let Some(tool_calls) = msg.get("tool_calls").and_then(Value::as_array) {
            for tc in tool_calls {
                let call_id = tc
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| next_id("call"));
                let func = tc.get("function");
                let name = func
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let args_raw = normalize_args_string(func.and_then(|f| f.get("arguments")));

                if custom_tools.contains(name) {
                    let input_str = extract_custom_tool_input(&args_raw);
                    output.push(json!({
                        "id": next_id("ctc"),
                        "type": "custom_tool_call",
                        "status": "completed",
                        "call_id": call_id,
                        "name": name,
                        "input": input_str,
                    }));
                } else {
                    output.push(json!({
                        "id": next_id("fc"),
                        "type": "function_call",
                        "status": "completed",
                        "call_id": call_id,
                        "name": name,
                        "arguments": args_raw,
                    }));
                }
            }
        }
    }

    let (status, incomplete_details) = match finish_reason {
        Some("length") => ("incomplete", json!({ "reason": "max_output_tokens" })),
        Some("content_filter") => ("incomplete", json!({ "reason": "content_filter" })),
        _ => ("completed", Value::Null),
    };
    let usage = extract_usage(chat.get("usage")).unwrap_or_default();

    let mut resp = build_response_object(ResponseEnvelope {
        id: &id,
        created_at,
        model,
        status,
        error: Value::Null,
        incomplete_details,
        output,
        usage: Some(usage),
    });
    if let Some(map) = resp.as_object_mut() {
        map.insert("output_text".into(), Value::String(output_text));
    }
    resp
}

/// Escape decoder sub-state for streaming a JSON string value character by character.
#[derive(Debug, Clone, Copy)]
enum EscapeState {
    None,
    Backslash,
    Unicode([u8; 4], usize),
    HighSurrogate(u16),
    HighSurrogateBackslash(u16),
    HighSurrogateU(u16),
    HighSurrogateLow(u16, [u8; 4], usize),
}

/// Incremental parser mode for extracting `"input"` from a streamed JSON object `{"input":"..."}`.
enum ExtractorMode {
    Prefix(String),
    InString(EscapeState),
    Done,
    Fallback,
}

/// Streams the unescaped `"input"` string from a custom tool's JSON function arguments as chunks
/// arrive, falling back to full-buffer parsing if keys are reordered or the model sent raw text.
struct CustomInputExtractor {
    mode: ExtractorMode,
    raw_args: String,
    decoded: String,
}

impl CustomInputExtractor {
    fn new() -> Self {
        Self {
            mode: ExtractorMode::Prefix(String::new()),
            raw_args: String::new(),
            decoded: String::new(),
        }
    }

    /// Feeds one raw argument chunk and returns any newly decoded `custom_tool_call_input` delta.
    fn push(&mut self, chunk: &str) -> String {
        if chunk.is_empty() {
            return String::new();
        }
        self.raw_args.push_str(chunk);

        let mut delta = String::new();
        match &mut self.mode {
            ExtractorMode::Prefix(buf) => {
                buf.push_str(chunk);
                match match_input_prefix(buf) {
                    PrefixMatch::NeedMore => {}
                    PrefixMatch::Mismatch => {
                        self.mode = ExtractorMode::Fallback;
                    }
                    PrefixMatch::Matched(rest_offset) => {
                        let rest = buf.get(rest_offset..).unwrap_or("").to_string();
                        self.mode = ExtractorMode::InString(EscapeState::None);
                        self.feed_string_chars(&rest, &mut delta);
                    }
                }
            }
            ExtractorMode::InString(_) => {
                self.feed_string_chars(chunk, &mut delta);
            }
            ExtractorMode::Done | ExtractorMode::Fallback => {}
        }
        delta
    }

    /// Finalizes extraction at stream end, returning `(final_delta, full_input_string)`.
    fn finish(&mut self) -> (String, String) {
        match self.mode {
            ExtractorMode::InString(EscapeState::HighSurrogate(_))
            | ExtractorMode::InString(EscapeState::HighSurrogateBackslash(_))
            | ExtractorMode::InString(EscapeState::HighSurrogateU(_))
            | ExtractorMode::InString(EscapeState::HighSurrogateLow(_, _, _)) => {
                self.decoded.push('\u{FFFD}');
                self.mode = ExtractorMode::Done;
                ("\u{FFFD}".to_string(), self.decoded.clone())
            }
            ExtractorMode::InString(_) | ExtractorMode::Done => {
                self.mode = ExtractorMode::Done;
                (String::new(), self.decoded.clone())
            }
            ExtractorMode::Prefix(_) | ExtractorMode::Fallback => {
                let extracted = extract_custom_tool_input(&self.raw_args);
                self.decoded = extracted.clone();
                self.mode = ExtractorMode::Done;
                (extracted.clone(), extracted)
            }
        }
    }

    /// Decodes JSON string characters from `text` until the closing unescaped quote.
    fn feed_string_chars(&mut self, text: &str, out: &mut String) {
        let ExtractorMode::InString(mut state) = self.mode else {
            return;
        };

        for ch in text.chars() {
            match state {
                EscapeState::None => match ch {
                    '"' => {
                        self.mode = ExtractorMode::Done;
                        return;
                    }
                    '\\' => state = EscapeState::Backslash,
                    c => {
                        out.push(c);
                        self.decoded.push(c);
                    }
                },
                EscapeState::Backslash => {
                    if ch == 'u' {
                        state = EscapeState::Unicode([0; 4], 0);
                    } else {
                        Self::emit_char(decode_simple_escape(ch), out, &mut self.decoded);
                        state = EscapeState::None;
                    }
                }
                EscapeState::Unicode(mut buf, mut len) => {
                    if ch.is_ascii_hexdigit() && len < 4 {
                        buf[len] = ch as u8;
                        len += 1;
                        if len == 4 {
                            let code = parse_hex4(&buf);
                            if (0xD800..=0xDBFF).contains(&code) {
                                state = EscapeState::HighSurrogate(code);
                            } else {
                                let c = char::from_u32(u32::from(code)).unwrap_or('\u{FFFD}');
                                Self::emit_char(c, out, &mut self.decoded);
                                state = EscapeState::None;
                            }
                        } else {
                            state = EscapeState::Unicode(buf, len);
                        }
                    } else {
                        Self::emit_char('\u{FFFD}', out, &mut self.decoded);
                        state = EscapeState::None;
                        if ch == '"' {
                            self.mode = ExtractorMode::Done;
                            return;
                        }
                    }
                }
                EscapeState::HighSurrogate(hi) => {
                    if ch == '\\' {
                        state = EscapeState::HighSurrogateBackslash(hi);
                    } else {
                        Self::emit_char('\u{FFFD}', out, &mut self.decoded);
                        if ch == '"' {
                            self.mode = ExtractorMode::Done;
                            return;
                        }
                        Self::emit_char(ch, out, &mut self.decoded);
                        state = EscapeState::None;
                    }
                }
                EscapeState::HighSurrogateBackslash(hi) => {
                    if ch == 'u' {
                        state = EscapeState::HighSurrogateU(hi);
                    } else {
                        Self::emit_char('\u{FFFD}', out, &mut self.decoded);
                        Self::emit_char(decode_simple_escape(ch), out, &mut self.decoded);
                        state = EscapeState::None;
                    }
                }
                EscapeState::HighSurrogateU(hi) => {
                    if ch.is_ascii_hexdigit() {
                        let mut buf = [0u8; 4];
                        buf[0] = ch as u8;
                        state = EscapeState::HighSurrogateLow(hi, buf, 1);
                    } else {
                        Self::emit_char('\u{FFFD}', out, &mut self.decoded);
                        state = EscapeState::None;
                        if ch == '"' {
                            self.mode = ExtractorMode::Done;
                            return;
                        }
                    }
                }
                EscapeState::HighSurrogateLow(hi, mut buf, mut len) => {
                    if ch.is_ascii_hexdigit() && len < 4 {
                        buf[len] = ch as u8;
                        len += 1;
                        if len == 4 {
                            let lo = parse_hex4(&buf);
                            if (0xDC00..=0xDFFF).contains(&lo) {
                                let cp = 0x10000
                                    + ((u32::from(hi - 0xD800) << 10) | u32::from(lo - 0xDC00));
                                let c = char::from_u32(cp).unwrap_or('\u{FFFD}');
                                Self::emit_char(c, out, &mut self.decoded);
                            } else {
                                Self::emit_char('\u{FFFD}', out, &mut self.decoded);
                                let c = char::from_u32(u32::from(lo)).unwrap_or('\u{FFFD}');
                                Self::emit_char(c, out, &mut self.decoded);
                            }
                            state = EscapeState::None;
                        } else {
                            state = EscapeState::HighSurrogateLow(hi, buf, len);
                        }
                    } else {
                        Self::emit_char('\u{FFFD}', out, &mut self.decoded);
                        state = EscapeState::None;
                        if ch == '"' {
                            self.mode = ExtractorMode::Done;
                            return;
                        }
                    }
                }
            }
        }

        self.mode = ExtractorMode::InString(state);
    }

    fn emit_char(c: char, out: &mut String, decoded: &mut String) {
        out.push(c);
        decoded.push(c);
    }
}

/// Maps a single-character JSON escape following `\` to its decoded character.
fn decode_simple_escape(ch: char) -> char {
    match ch {
        '"' => '"',
        '\\' => '\\',
        '/' => '/',
        'b' => '\u{0008}',
        'f' => '\u{000C}',
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        other => other,
    }
}

/// Parses 4 ASCII hex bytes into a `u16` without panicking.
fn parse_hex4(bytes: &[u8; 4]) -> u16 {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| u16::from_str_radix(s, 16).ok())
        .unwrap_or(0xFFFD)
}

enum PrefixMatch {
    NeedMore,
    Mismatch,
    Matched(usize),
}

/// Checks whether `buf` begins with `{"input":"` (allowing JSON whitespace between tokens) and
/// returns the byte offset immediately after the opening quote of the `"input"` value.
fn match_input_prefix(buf: &str) -> PrefixMatch {
    let bytes = buf.as_bytes();
    let mut i = 0;

    let skip_ws = |idx: &mut usize| {
        while let Some(&b) = bytes.get(*idx) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                *idx += 1;
            } else {
                break;
            }
        }
    };

    skip_ws(&mut i);
    match bytes.get(i) {
        None => return PrefixMatch::NeedMore,
        Some(b'{') => i += 1,
        Some(_) => return PrefixMatch::Mismatch,
    }

    skip_ws(&mut i);
    const KEY: &[u8] = b"\"input\"";
    let rest = bytes.get(i..).unwrap_or(&[]);
    if rest.len() < KEY.len() {
        return if KEY.starts_with(rest) {
            PrefixMatch::NeedMore
        } else {
            PrefixMatch::Mismatch
        };
    }
    if !rest.starts_with(KEY) {
        return PrefixMatch::Mismatch;
    }
    i += KEY.len();

    skip_ws(&mut i);
    match bytes.get(i) {
        None => return PrefixMatch::NeedMore,
        Some(b':') => i += 1,
        Some(_) => return PrefixMatch::Mismatch,
    }

    skip_ws(&mut i);
    match bytes.get(i) {
        None => PrefixMatch::NeedMore,
        Some(b'"') => PrefixMatch::Matched(i + 1),
        Some(_) => PrefixMatch::Mismatch,
    }
}

/// Active assistant text message item currently open in a Responses SSE stream.
struct ActiveMessageItem {
    output_index: usize,
    item_id: String,
    text: String,
}

/// Per-tool-call streaming state kept until `finish()` closes all open tool items.
struct ToolItemState {
    provider_index: Option<usize>,
    provider_id: Option<String>,
    call_id: String,
    item_id: String,
    name: String,
    is_custom: bool,
    output_index: Option<usize>,
    buffered_args: String,
    raw_args: String,
    custom_extractor: Option<CustomInputExtractor>,
    stopped: bool,
}

impl ToolSlotMeta for ToolItemState {
    fn provider_index(&self) -> Option<usize> {
        self.provider_index
    }

    fn provider_id(&self) -> Option<&str> {
        self.provider_id.as_deref()
    }

    fn has_name(&self) -> bool {
        !self.name.is_empty()
    }
}

/// Turns Chat Completions stream chunks into this format's SSE frames, each a complete
/// `event: ...\ndata: ...\n\n` text.
pub struct StreamTranslator {
    model: String,
    response_id: String,
    created_at: u64,
    custom_tools: HashSet<String>,
    sequence_number: u64,
    created_sent: bool,
    finished: bool,
    next_output_index: usize,
    active_message: Option<ActiveMessageItem>,
    tool_items: Vec<ToolItemState>,
    completed_items: Vec<(usize, Value)>,
    usage: UsageInfo,
}

impl StreamTranslator {
    /// Creates a new stream translator with no custom tool names.
    pub fn new(model: &str) -> Self {
        Self::with_custom_tools(model, HashSet::new())
    }

    /// Creates a stream translator aware of `type: "custom"` tools declared in the request `body`
    /// so provider calls to those tools emit `custom_tool_call` items and input deltas.
    pub fn for_request(model: &str, body: &Value) -> Self {
        Self::with_custom_tools(model, custom_tool_names(body))
    }

    fn with_custom_tools(model: &str, custom_tools: HashSet<String>) -> Self {
        Self {
            model: model.to_string(),
            response_id: next_id("resp"),
            created_at: 0,
            custom_tools,
            sequence_number: 0,
            created_sent: false,
            finished: false,
            next_output_index: 0,
            active_message: None,
            tool_items: Vec::new(),
            completed_items: Vec::new(),
            usage: UsageInfo::default(),
        }
    }

    /// Emits one SSE event with the next monotonically increasing `sequence_number`.
    fn push_event(&mut self, out: &mut Vec<String>, event: &str, mut data: Value) {
        let seq = self.sequence_number;
        self.sequence_number += 1;
        if let Some(map) = data.as_object_mut() {
            map.insert("type".into(), Value::String(event.to_string()));
            map.insert("sequence_number".into(), json!(seq));
        }
        out.push(format_sse(event, &data));
    }

    /// Emits `response.created` once before any output item or terminal event.
    fn ensure_created(&mut self, out: &mut Vec<String>) {
        if self.created_sent {
            return;
        }
        self.created_sent = true;
        let response = build_response_object(ResponseEnvelope {
            id: &self.response_id,
            created_at: self.created_at,
            model: &self.model,
            status: "in_progress",
            error: Value::Null,
            incomplete_details: Value::Null,
            output: Vec::new(),
            usage: None,
        });
        self.push_event(out, "response.created", json!({ "response": response }));
    }

    /// Closes an open assistant text message item (`output_text.done`, `content_part.done`,
    /// `output_item.done`) and records the completed item for `response.completed`.
    fn close_active_message(&mut self, out: &mut Vec<String>) {
        let Some(msg) = self.active_message.take() else {
            return;
        };
        let part = json!({
            "type": "output_text",
            "text": msg.text,
            "annotations": [],
        });
        let item = json!({
            "id": msg.item_id,
            "type": "message",
            "status": "completed",
            "role": "assistant",
            "content": [part.clone()],
        });

        self.push_event(
            out,
            "response.output_text.done",
            json!({
                "item_id": msg.item_id,
                "output_index": msg.output_index,
                "content_index": 0,
                "text": msg.text,
            }),
        );
        self.push_event(
            out,
            "response.content_part.done",
            json!({
                "item_id": msg.item_id,
                "output_index": msg.output_index,
                "content_index": 0,
                "part": part,
            }),
        );
        self.push_event(
            out,
            "response.output_item.done",
            json!({
                "output_index": msg.output_index,
                "item": item.clone(),
            }),
        );
        self.completed_items.push((msg.output_index, item));
    }

    /// Opens a `function_call` or `custom_tool_call` output item once its tool name is known
    /// (or forced at finish) and flushes any buffered argument deltas.
    fn start_tool_item(&mut self, slot: usize, out: &mut Vec<String>) {
        if self.tool_items[slot].output_index.is_some() {
            return;
        }
        let out_idx = self.next_output_index;
        self.next_output_index += 1;

        let is_custom = self.custom_tools.contains(&self.tool_items[slot].name);
        let item_id = next_id(if is_custom { "ctc" } else { "fc" });
        let (call_id, name, buffered) = {
            let tc = &mut self.tool_items[slot];
            tc.is_custom = is_custom;
            tc.item_id = item_id.clone();
            tc.output_index = Some(out_idx);
            if is_custom {
                tc.custom_extractor = Some(CustomInputExtractor::new());
            }
            (
                tc.call_id.clone(),
                tc.name.clone(),
                std::mem::take(&mut tc.buffered_args),
            )
        };

        let added_item = if is_custom {
            json!({
                "id": item_id,
                "type": "custom_tool_call",
                "status": "in_progress",
                "call_id": call_id,
                "name": name,
                "input": "",
            })
        } else {
            json!({
                "id": item_id,
                "type": "function_call",
                "status": "in_progress",
                "call_id": call_id,
                "name": name,
                "arguments": "",
            })
        };

        self.push_event(
            out,
            "response.output_item.added",
            json!({
                "output_index": out_idx,
                "item": added_item,
            }),
        );

        if !buffered.is_empty() {
            self.emit_tool_args_delta(slot, &buffered, out);
        }
    }

    /// Processes a raw argument chunk for an already-started tool item, emitting either
    /// `function_call_arguments.delta` or decoded `custom_tool_call_input.delta`.
    fn emit_tool_args_delta(&mut self, slot: usize, args: &str, out: &mut Vec<String>) {
        if args.is_empty() {
            return;
        }
        let (out_idx, item_id, is_custom) = {
            let tc = &mut self.tool_items[slot];
            tc.raw_args.push_str(args);
            let Some(out_idx) = tc.output_index else {
                return;
            };
            (out_idx, tc.item_id.clone(), tc.is_custom)
        };

        if is_custom {
            let decoded_delta = self.tool_items[slot]
                .custom_extractor
                .as_mut()
                .map(|ex| ex.push(args))
                .unwrap_or_default();
            if !decoded_delta.is_empty() {
                self.push_event(
                    out,
                    "response.custom_tool_call_input.delta",
                    json!({
                        "item_id": item_id,
                        "output_index": out_idx,
                        "delta": decoded_delta,
                    }),
                );
            }
        } else {
            self.push_event(
                out,
                "response.function_call_arguments.delta",
                json!({
                    "item_id": item_id,
                    "output_index": out_idx,
                    "delta": args,
                }),
            );
        }
    }

    /// Closes all open tool items in slot order, emitting final deltas, `.done` events, and
    /// `output_item.done`, and records each completed item for `response.completed`.
    fn close_open_tool_items(&mut self, out: &mut Vec<String>) {
        for slot in 0..self.tool_items.len() {
            if self.tool_items[slot].stopped {
                continue;
            }
            if self.tool_items[slot].output_index.is_none() {
                self.start_tool_item(slot, out);
            }

            let Some(out_idx) = self.tool_items[slot].output_index else {
                continue;
            };
            let item_id = self.tool_items[slot].item_id.clone();
            let call_id = self.tool_items[slot].call_id.clone();
            let name = self.tool_items[slot].name.clone();
            let is_custom = self.tool_items[slot].is_custom;
            self.tool_items[slot].stopped = true;

            if is_custom {
                let (tail_delta, full_input) = self.tool_items[slot]
                    .custom_extractor
                    .as_mut()
                    .map(CustomInputExtractor::finish)
                    .unwrap_or_default();
                if !tail_delta.is_empty() {
                    self.push_event(
                        out,
                        "response.custom_tool_call_input.delta",
                        json!({
                            "item_id": item_id,
                            "output_index": out_idx,
                            "delta": tail_delta,
                        }),
                    );
                }
                self.push_event(
                    out,
                    "response.custom_tool_call_input.done",
                    json!({
                        "item_id": item_id,
                        "output_index": out_idx,
                        "input": full_input,
                    }),
                );
                let item = json!({
                    "id": item_id,
                    "type": "custom_tool_call",
                    "status": "completed",
                    "call_id": call_id,
                    "name": name,
                    "input": full_input,
                });
                self.push_event(
                    out,
                    "response.output_item.done",
                    json!({
                        "output_index": out_idx,
                        "item": item.clone(),
                    }),
                );
                self.completed_items.push((out_idx, item));
            } else {
                let final_args = if self.tool_items[slot].raw_args.trim().is_empty() {
                    self.push_event(
                        out,
                        "response.function_call_arguments.delta",
                        json!({
                            "item_id": item_id,
                            "output_index": out_idx,
                            "delta": "{}",
                        }),
                    );
                    "{}".to_string()
                } else {
                    self.tool_items[slot].raw_args.clone()
                };
                self.push_event(
                    out,
                    "response.function_call_arguments.done",
                    json!({
                        "item_id": item_id,
                        "output_index": out_idx,
                        "name": name,
                        "arguments": final_args,
                    }),
                );
                let item = json!({
                    "id": item_id,
                    "type": "function_call",
                    "status": "completed",
                    "call_id": call_id,
                    "name": name,
                    "arguments": final_args,
                });
                self.push_event(
                    out,
                    "response.output_item.done",
                    json!({
                        "output_index": out_idx,
                        "item": item.clone(),
                    }),
                );
                self.completed_items.push((out_idx, item));
            }
        }
    }

    /// One parsed `data:` chunk from the provider.
    pub fn feed(&mut self, chunk: &Value) -> Vec<String> {
        if self.finished || !chunk.is_object() {
            return Vec::new();
        }
        if let Some(err_msg) = extract_error_message(chunk) {
            return self.fail(&err_msg);
        }

        if !self.created_sent {
            if let Some(id) = chunk
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                self.response_id = if id.starts_with("resp_") {
                    id.to_string()
                } else {
                    format!("resp_{id}")
                };
            }
            if let Some(created) = chunk.get("created").and_then(Value::as_u64) {
                self.created_at = created;
            }
        }

        if let Some(usage) = extract_usage(chunk.get("usage")) {
            self.usage = usage;
        }

        let Some(choice) = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        else {
            return Vec::new();
        };

        let mut out = Vec::new();
        let Some(delta) = choice.get("delta") else {
            return out;
        };

        if delta.get("role").and_then(Value::as_str).is_some() {
            self.ensure_created(&mut out);
        }

        if let Some(text) = delta
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            self.ensure_created(&mut out);
            if self.active_message.is_none() {
                let out_idx = self.next_output_index;
                self.next_output_index += 1;
                let item_id = next_id("msg");
                self.push_event(
                    &mut out,
                    "response.output_item.added",
                    json!({
                        "output_index": out_idx,
                        "item": {
                            "id": item_id,
                            "type": "message",
                            "status": "in_progress",
                            "role": "assistant",
                            "content": [],
                        }
                    }),
                );
                self.push_event(
                    &mut out,
                    "response.content_part.added",
                    json!({
                        "item_id": item_id,
                        "output_index": out_idx,
                        "content_index": 0,
                        "part": {
                            "type": "output_text",
                            "text": "",
                            "annotations": [],
                        }
                    }),
                );
                self.active_message = Some(ActiveMessageItem {
                    output_index: out_idx,
                    item_id,
                    text: String::new(),
                });
            }

            if let Some(msg) = &mut self.active_message {
                msg.text.push_str(text);
                let item_id = msg.item_id.clone();
                let out_idx = msg.output_index;
                self.push_event(
                    &mut out,
                    "response.output_text.delta",
                    json!({
                        "item_id": item_id,
                        "output_index": out_idx,
                        "content_index": 0,
                        "delta": text,
                    }),
                );
            }
        }

        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc_val in tool_calls {
                let parsed = parse_tool_delta(tc_val);
                if parsed.id.is_none() && parsed.name.is_none() && parsed.arguments.is_none() {
                    continue;
                }
                self.ensure_created(&mut out);
                self.close_active_message(&mut out);

                let slot = match resolve_tool_slot(&self.tool_items, &parsed) {
                    Some(existing) => {
                        let tc = &mut self.tool_items[existing];
                        if tc.provider_id.is_none()
                            && let Some(id) = parsed.id
                        {
                            tc.provider_id = Some(id.to_string());
                            if tc.output_index.is_none() {
                                tc.call_id = id.to_string();
                            }
                        }
                        if let Some(name) = parsed.name {
                            if tc.name.is_empty() {
                                tc.name = name.to_string();
                            } else if tc.output_index.is_none() {
                                tc.name.push_str(name);
                            }
                        }
                        existing
                    }
                    None => {
                        let call_id = parsed
                            .id
                            .map(ToString::to_string)
                            .unwrap_or_else(|| next_id("call"));
                        self.tool_items.push(ToolItemState {
                            provider_index: parsed.index,
                            provider_id: parsed.id.map(ToString::to_string),
                            call_id,
                            item_id: String::new(),
                            name: parsed.name.unwrap_or("").to_string(),
                            is_custom: false,
                            output_index: None,
                            buffered_args: String::new(),
                            raw_args: String::new(),
                            custom_extractor: None,
                            stopped: false,
                        });
                        self.tool_items.len() - 1
                    }
                };

                if !self.tool_items[slot].name.is_empty() {
                    self.start_tool_item(slot, &mut out);
                }

                if let Some(args) = parsed.arguments.as_deref()
                    && !args.is_empty()
                {
                    if self.tool_items[slot].output_index.is_some() {
                        self.emit_tool_args_delta(slot, args, &mut out);
                    } else {
                        self.tool_items[slot].buffered_args.push_str(args);
                    }
                }
            }
        }

        out
    }

    /// The provider's stream ended (`[DONE]` or closed): close open blocks and send the last events.
    pub fn finish(&mut self) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        self.finished = true;

        let mut out = Vec::new();
        self.ensure_created(&mut out);
        self.close_active_message(&mut out);
        self.close_open_tool_items(&mut out);

        self.completed_items.sort_by_key(|(idx, _)| *idx);
        let output: Vec<Value> = self
            .completed_items
            .iter()
            .map(|(_, item)| item.clone())
            .collect();

        let response = build_response_object(ResponseEnvelope {
            id: &self.response_id,
            created_at: self.created_at,
            model: &self.model,
            status: "completed",
            error: Value::Null,
            incomplete_details: Value::Null,
            output,
            usage: Some(self.usage),
        });
        self.push_event(
            &mut out,
            "response.completed",
            json!({ "response": response }),
        );
        out
    }

    /// The provider failed in mid-stream: this format's error event.
    pub fn fail(&mut self, message: &str) -> Vec<String> {
        self.finished = true;
        let mut out = Vec::new();
        self.completed_items.sort_by_key(|(idx, _)| *idx);
        let output: Vec<Value> = self
            .completed_items
            .iter()
            .map(|(_, item)| item.clone())
            .collect();
        let response = build_response_object(ResponseEnvelope {
            id: &self.response_id,
            created_at: self.created_at,
            model: &self.model,
            status: "failed",
            error: json!({
                "code": "server_error",
                "message": message,
            }),
            incomplete_details: Value::Null,
            output,
            usage: None,
        });
        self.push_event(&mut out, "response.failed", json!({ "response": response }));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse_sse(frames: &[String]) -> Vec<(String, Value)> {
        frames
            .iter()
            .map(|frame| {
                let mut event = String::new();
                let mut data = String::new();
                for line in frame.lines() {
                    if let Some(e) = line.strip_prefix("event: ") {
                        event = e.to_string();
                    } else if let Some(d) = line.strip_prefix("data: ") {
                        data = d.to_string();
                    }
                }
                assert!(
                    frame.ends_with("\n\n"),
                    "SSE frame must end with blank line: {frame:?}"
                );
                let parsed: Value = serde_json::from_str(&data).expect("valid JSON in SSE data");
                (event, parsed)
            })
            .collect()
    }

    #[test]
    fn request_string_input_instructions_and_text_format() {
        let req = json!({
            "model": "gpt-5-codex",
            "instructions": "You are Codex.",
            "input": "Fix the bug",
            "max_output_tokens": 2048,
            "parallel_tool_calls": false,
            "text": {
                "format": {
                    "type": "json_schema",
                    "name": "Result",
                    "schema": { "type": "object", "properties": { "ok": { "type": "boolean" } } },
                    "strict": true
                }
            },
            "stream": true,
            "store": false,
            "reasoning": { "effort": "high" }
        });

        let chat = request_to_chat(&req, "qwen3-coder").expect("valid request");
        assert_eq!(chat["model"], "qwen3-coder");
        assert_eq!(chat["max_tokens"], 2048);
        assert_eq!(chat["parallel_tool_calls"], false);
        assert_eq!(chat["stream"], true);
        assert_eq!(chat["stream_options"]["include_usage"], true);
        assert_eq!(
            chat["response_format"],
            json!({
                "type": "json_schema",
                "json_schema": {
                    "name": "Result",
                    "schema": { "type": "object", "properties": { "ok": { "type": "boolean" } } },
                    "strict": true
                }
            })
        );
        let msgs = chat["messages"].as_array().expect("messages");
        assert_eq!(msgs.len(), 2);
        assert_eq!(
            msgs[0],
            json!({ "role": "system", "content": "You are Codex." })
        );
        assert_eq!(msgs[1], json!({ "role": "user", "content": "Fix the bug" }));
    }

    #[test]
    fn request_items_tools_custom_tools_and_dropped_builtins() {
        let req = json!({
            "instructions": "Be brief.",
            "input": [
                {
                    "type": "message",
                    "role": "user",
                    "content": [
                        { "type": "input_text", "text": "Inspect this" },
                        { "type": "input_image", "image_url": "https://example.com/a.png", "detail": "high" }
                    ]
                },
                {
                    "type": "reasoning",
                    "id": "rs_1",
                    "summary": [{ "type": "summary_text", "text": "thinking..." }]
                },
                {
                    "type": "message",
                    "role": "assistant",
                    "content": [{ "type": "output_text", "text": "Checking files." }]
                },
                {
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "shell",
                    "arguments": "{\"cmd\":\"ls\"}"
                },
                {
                    "type": "custom_tool_call",
                    "call_id": "call_2",
                    "name": "apply_patch",
                    "input": "*** Begin Patch\n*** End Patch"
                },
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "src/\nCargo.toml"
                },
                {
                    "type": "custom_tool_call_output",
                    "call_id": "call_2",
                    "output": "Patched OK"
                }
            ],
            "tools": [
                {
                    "type": "function",
                    "name": "shell",
                    "description": "Run shell",
                    "parameters": { "type": "object", "properties": { "cmd": { "type": "string" } } }
                },
                {
                    "type": "custom",
                    "name": "apply_patch",
                    "description": "Apply a patch"
                },
                {
                    "type": "web_search_preview"
                },
                {
                    "type": "file_search"
                }
            ],
            "tool_choice": { "type": "custom", "name": "apply_patch" }
        });

        let chat = request_to_chat(&req, "deepseek-v3").expect("valid request");
        let msgs = chat["messages"].as_array().expect("messages");
        assert_eq!(msgs.len(), 5);
        assert_eq!(msgs[0], json!({ "role": "system", "content": "Be brief." }));
        assert_eq!(
            msgs[1],
            json!({
                "role": "user",
                "content": [
                    { "type": "text", "text": "Inspect this" },
                    { "type": "image_url", "image_url": { "url": "https://example.com/a.png", "detail": "high" } }
                ]
            })
        );

        // Assistant message merged with both function_call and custom_tool_call; reasoning dropped.
        assert_eq!(msgs[2]["role"], "assistant");
        assert_eq!(msgs[2]["content"], "Checking files.");
        let tcs = msgs[2]["tool_calls"].as_array().expect("tool_calls");
        assert_eq!(tcs.len(), 2);
        assert_eq!(tcs[0]["id"], "call_1");
        assert_eq!(tcs[0]["function"]["name"], "shell");
        assert_eq!(tcs[0]["function"]["arguments"], "{\"cmd\":\"ls\"}");
        assert_eq!(tcs[1]["id"], "call_2");
        assert_eq!(tcs[1]["function"]["name"], "apply_patch");
        assert_eq!(
            tcs[1]["function"]["arguments"],
            "{\"input\":\"*** Begin Patch\\n*** End Patch\"}"
        );

        assert_eq!(
            msgs[3],
            json!({ "role": "tool", "tool_call_id": "call_1", "content": "src/\nCargo.toml" })
        );
        assert_eq!(
            msgs[4],
            json!({ "role": "tool", "tool_call_id": "call_2", "content": "Patched OK" })
        );

        // Function + custom tool present; built-in tools dropped.
        let tools = chat["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0]["function"]["name"], "shell");
        assert_eq!(tools[1]["function"]["name"], "apply_patch");
        assert_eq!(
            tools[1]["function"]["parameters"]["properties"]["input"]["type"],
            "string"
        );
        assert_eq!(
            tools[1]["function"]["parameters"]["required"],
            json!(["input"])
        );
        assert_eq!(
            chat["tool_choice"],
            json!({ "type": "function", "function": { "name": "apply_patch" } })
        );
    }

    #[test]
    fn response_for_request_turns_custom_tool_back_into_custom_tool_call() {
        let req = json!({
            "input": "edit file",
            "tools": [
                { "type": "function", "name": "shell", "parameters": { "type": "object" } },
                { "type": "custom", "name": "apply_patch", "description": "Patch files" }
            ]
        });
        let chat = json!({
            "id": "chatcmpl-99",
            "created": 1700000000,
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": "Applying changes.",
                    "tool_calls": [
                        {
                            "id": "call_fn",
                            "type": "function",
                            "function": { "name": "shell", "arguments": "{\"cmd\":\"pwd\"}" }
                        },
                        {
                            "id": "call_custom",
                            "type": "function",
                            "function": {
                                "name": "apply_patch",
                                "arguments": "{\"input\":\"*** Begin Patch\\n+hi\\n*** End Patch\"}"
                            }
                        }
                    ]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {
                "prompt_tokens": 120,
                "completion_tokens": 45,
                "total_tokens": 165,
                "prompt_tokens_details": { "cached_tokens": 30 },
                "completion_tokens_details": { "reasoning_tokens": 10 }
            }
        });

        let resp = response_for_request(&chat, "gpt-5-codex", &req);
        assert_eq!(resp["id"], "resp_chatcmpl-99");
        assert_eq!(resp["status"], "completed");
        assert_eq!(resp["model"], "gpt-5-codex");
        assert_eq!(resp["output_text"], "Applying changes.");
        assert_eq!(resp["usage"]["input_tokens"], 120);
        assert_eq!(resp["usage"]["input_tokens_details"]["cached_tokens"], 30);
        assert_eq!(resp["usage"]["output_tokens"], 45);
        assert_eq!(
            resp["usage"]["output_tokens_details"]["reasoning_tokens"],
            10
        );
        assert_eq!(resp["usage"]["total_tokens"], 165);

        let output = resp["output"].as_array().expect("output array");
        assert_eq!(output.len(), 3);
        assert_eq!(output[0]["type"], "message");
        assert_eq!(output[0]["content"][0]["text"], "Applying changes.");
        assert_eq!(output[1]["type"], "function_call");
        assert_eq!(output[1]["call_id"], "call_fn");
        assert_eq!(output[1]["name"], "shell");
        assert_eq!(output[1]["arguments"], "{\"cmd\":\"pwd\"}");
        assert_eq!(output[2]["type"], "custom_tool_call");
        assert_eq!(output[2]["call_id"], "call_custom");
        assert_eq!(output[2]["name"], "apply_patch");
        assert_eq!(output[2]["input"], "*** Begin Patch\n+hi\n*** End Patch");

        // Stub response_from_chat without request treats all tool calls as function_call.
        let plain = response_from_chat(&chat, "gpt-5-codex");
        assert_eq!(plain["output"][2]["type"], "function_call");
    }

    #[test]
    fn stream_full_sequence_text_function_call_custom_tool_and_usage() {
        let req = json!({
            "input": "do both",
            "tools": [
                { "type": "function", "name": "shell", "parameters": { "type": "object" } },
                { "type": "custom", "name": "apply_patch" }
            ]
        });
        let mut tr = StreamTranslator::for_request("gpt-5-codex", &req);
        let mut frames = Vec::new();

        frames.extend(tr.feed(&json!({
            "id": "cmpl_7",
            "created": 1700000001,
            "choices": [{ "index": 0, "delta": { "role": "assistant", "content": "Working" } }]
        })));
        frames.extend(tr.feed(&json!({
            "choices": [{ "index": 0, "delta": { "content": "..." } }]
        })));
        // Function call streamed in pieces.
        frames.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_1",
                        "function": { "name": "shell", "arguments": "{\"cmd\":" }
                    }]
                }
            }]
        })));
        frames.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "function": { "arguments": "\"ls\"}" }
                    }]
                }
            }]
        })));
        // Custom tool call streamed with JSON escapes split across chunks.
        frames.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 1,
                        "id": "call_2",
                        "function": { "name": "apply_patch", "arguments": "{\"in" }
                    }]
                }
            }]
        })));
        frames.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 1,
                        "function": { "arguments": "put\": \"line1\\n" }
                    }]
                }
            }]
        })));
        frames.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 1,
                        "function": { "arguments": "line2 \\uD83D\\uDE00\"}" }
                    }]
                }
            }]
        })));
        // Final chunk with empty choices and usage.
        frames.extend(tr.feed(&json!({
            "choices": [],
            "usage": {
                "prompt_tokens": 50,
                "completion_tokens": 25,
                "total_tokens": 75,
                "prompt_tokens_details": { "cached_tokens": 10 }
            }
        })));
        frames.extend(tr.finish());
        assert!(tr.finish().is_empty());

        let events = parse_sse(&frames);
        // Sequence numbers must be strictly 0..N.
        for (expected_seq, (_, data)) in events.iter().enumerate() {
            assert_eq!(data["sequence_number"], expected_seq as u64);
        }

        let names: Vec<&str> = events.iter().map(|(e, _)| e.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "response.created",
                "response.output_item.added",
                "response.content_part.added",
                "response.output_text.delta",
                "response.output_text.delta",
                "response.output_text.done",
                "response.content_part.done",
                "response.output_item.done",
                "response.output_item.added",
                "response.function_call_arguments.delta",
                "response.function_call_arguments.delta",
                "response.output_item.added",
                "response.custom_tool_call_input.delta",
                "response.custom_tool_call_input.delta",
                "response.function_call_arguments.done",
                "response.output_item.done",
                "response.custom_tool_call_input.done",
                "response.output_item.done",
                "response.completed",
            ]
        );

        assert_eq!(events[12].1["delta"], "line1\n");
        assert_eq!(events[13].1["delta"], "line2 \u{1F600}");
        assert_eq!(events[16].1["input"], "line1\nline2 \u{1F600}");

        let completed = &events[18].1["response"];
        assert_eq!(completed["status"], "completed");
        assert_eq!(completed["usage"]["input_tokens"], 50);
        assert_eq!(
            completed["usage"]["input_tokens_details"]["cached_tokens"],
            10
        );
        assert_eq!(completed["usage"]["output_tokens"], 25);
        let out = completed["output"].as_array().expect("completed output");
        assert_eq!(out.len(), 3);
        assert_eq!(out[0]["type"], "message");
        assert_eq!(out[0]["content"][0]["text"], "Working...");
        assert_eq!(out[1]["type"], "function_call");
        assert_eq!(out[1]["arguments"], "{\"cmd\":\"ls\"}");
        assert_eq!(out[2]["type"], "custom_tool_call");
        assert_eq!(out[2]["input"], "line1\nline2 \u{1F600}");
    }

    #[test]
    fn stream_custom_tool_fallback_on_reordered_keys_and_empty_function_args() {
        let req = json!({
            "input": "x",
            "tools": [
                { "type": "custom", "name": "apply_patch" },
                { "type": "function", "name": "noop", "parameters": { "type": "object" } }
            ]
        });
        let mut tr = StreamTranslator::for_request("gpt-5-codex", &req);
        let mut frames = Vec::new();
        frames.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [
                        { "function": { "name": "apply_patch", "arguments": "{\"meta\":1,\"input\":\"patch\"}" } },
                        { "function": { "name": "noop", "arguments": "" } }
                    ]
                }
            }]
        })));
        frames.extend(tr.finish());

        let events = parse_sse(&frames);
        let completed = &events.last().expect("completed").1["response"];
        assert_eq!(completed["output"][0]["type"], "custom_tool_call");
        assert_eq!(completed["output"][0]["input"], "patch");
        assert_eq!(completed["output"][1]["type"], "function_call");
        assert_eq!(completed["output"][1]["arguments"], "{}");
    }

    #[test]
    fn stream_empty_finish_fail_and_odd_inputs_never_panic() {
        let mut empty = StreamTranslator::new("gpt-5-codex");
        let events = parse_sse(&empty.finish());
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].0, "response.created");
        assert_eq!(events[0].1["sequence_number"], 0);
        assert_eq!(events[1].0, "response.completed");
        assert_eq!(events[1].1["sequence_number"], 1);
        assert_eq!(events[1].1["response"]["output"], json!([]));
        assert!(empty.finish().is_empty());

        let mut odd = StreamTranslator::new("gpt-5-codex");
        assert!(odd.feed(&Value::Null).is_empty());
        assert!(odd.feed(&json!(42)).is_empty());
        assert!(odd.feed(&json!({ "choices": ["bad"] })).is_empty());
        let failed = parse_sse(&odd.fail("connection reset"));
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, "response.failed");
        assert_eq!(failed[0].1["sequence_number"], 0);
        assert_eq!(failed[0].1["response"]["status"], "failed");
        assert_eq!(
            failed[0].1["response"]["error"]["message"],
            "connection reset"
        );
        assert!(odd.finish().is_empty());
    }

    #[test]
    fn request_tool_output_images_and_text_format_variants_and_validation() {
        let req = json!({
            "input": [
                { "type": "function_call", "call_id": "c1", "name": "snap", "arguments": "{}" },
                {
                    "type": "function_call_output",
                    "call_id": "c1",
                    "output": [
                        { "type": "input_text", "text": "Captured" },
                        { "type": "input_image", "image_url": "data:image/png;base64,AAAA" }
                    ]
                }
            ],
            "text": { "format": { "type": "json_object" } },
            "tool_choice": "required"
        });

        let chat = request_to_chat(&req, "m").expect("valid");
        assert_eq!(chat["response_format"], json!({ "type": "json_object" }));
        assert_eq!(chat["tool_choice"], "required");
        let msgs = chat["messages"].as_array().expect("messages");
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0]["role"], "assistant");
        assert_eq!(
            msgs[1],
            json!({ "role": "tool", "tool_call_id": "c1", "content": "Captured" })
        );
        assert_eq!(msgs[2]["role"], "user");
        assert_eq!(
            msgs[2]["content"][0],
            json!({ "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } })
        );

        assert!(request_to_chat(&json!(null), "m").is_err());
        assert!(request_to_chat(&json!({}), "m").is_err());
        assert!(request_to_chat(&json!({ "input": 123 }), "m").is_err());
    }

    #[test]
    fn response_incomplete_statuses_and_stream_midstream_fail_sequence() {
        let truncated = json!({
            "choices": [{
                "message": { "role": "assistant", "content": "cut off" },
                "finish_reason": "length"
            }]
        });
        let r_len = response_from_chat(&truncated, "gpt-5-codex");
        assert_eq!(r_len["status"], "incomplete");
        assert_eq!(r_len["incomplete_details"]["reason"], "max_output_tokens");

        let filtered = json!({
            "choices": [{
                "message": { "role": "assistant", "content": "" },
                "finish_reason": "content_filter"
            }]
        });
        let r_flt = response_from_chat(&filtered, "gpt-5-codex");
        assert_eq!(r_flt["status"], "incomplete");
        assert_eq!(r_flt["incomplete_details"]["reason"], "content_filter");

        // Mid-stream reasoning is ignored (not leaked into output_text) and fail() continues sequence_number.
        let mut tr = StreamTranslator::new("gpt-5-codex");
        let mut frames = Vec::new();
        frames.extend(tr.feed(&json!({
            "choices": [{ "index": 0, "delta": { "role": "assistant", "reasoning_content": "hidden" } }]
        })));
        frames.extend(tr.feed(&json!({
            "choices": [{ "index": 0, "delta": { "content": "Visible" } }]
        })));
        frames.extend(tr.fail("upstream 502"));
        let events = parse_sse(&frames);
        for (i, (_, d)) in events.iter().enumerate() {
            assert_eq!(d["sequence_number"], i as u64);
        }
        assert_eq!(events[0].0, "response.created");
        assert_eq!(events[3].0, "response.output_text.delta");
        assert_eq!(events[3].1["delta"], "Visible");
        assert_eq!(events[4].0, "response.failed");
        assert_eq!(events[4].1["response"]["error"]["message"], "upstream 502");
    }
}
