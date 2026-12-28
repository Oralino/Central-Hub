//! Anthropic Messages (Claude Code) to and from Chat Completions (T-193).

use serde_json::{Map, Value, json};

use super::common::{
    ToolSlotMeta, UsageInfo, extract_chat_text, extract_error_message, extract_reasoning,
    extract_usage, format_sse, next_id, normalize_args_string, parse_args_object, parse_tool_delta,
    resolve_tool_slot,
};

const BILLING_HEADER_PREFIX: &str = "x-anthropic-billing-header:";

/// Turns a request into a Chat Completions body for `model` (the provider's own model name).
/// Err is a sentence for the client's 400 answer.
pub fn request_to_chat(body: &Value, model: &str) -> Result<Value, String> {
    let Some(obj) = body.as_object() else {
        return Err("Request body must be a JSON object.".into());
    };
    let Some(raw_messages) = obj.get("messages").and_then(Value::as_array) else {
        return Err("Request must include a messages array.".into());
    };

    let mut out_messages = Vec::new();

    if let Some(sys_text) = extract_system_text(obj.get("system")) {
        out_messages.push(json!({
            "role": "system",
            "content": sys_text,
        }));
    }

    for msg in raw_messages {
        translate_request_message(msg, &mut out_messages)?;
    }

    let mut out = Map::new();
    out.insert("model".into(), Value::String(model.to_string()));
    out.insert("messages".into(), Value::Array(out_messages));

    if let Some(v) = obj.get("max_tokens").filter(|v| v.is_number()) {
        out.insert("max_tokens".into(), v.clone());
    }
    if let Some(v) = obj.get("temperature").filter(|v| v.is_number()) {
        out.insert("temperature".into(), v.clone());
    }
    if let Some(v) = obj.get("top_p").filter(|v| v.is_number()) {
        out.insert("top_p".into(), v.clone());
    }
    if let Some(stops) = obj.get("stop_sequences").and_then(Value::as_array) {
        let stop_strings: Vec<Value> = stops
            .iter()
            .filter_map(Value::as_str)
            .map(|s| Value::String(s.to_string()))
            .collect();
        if !stop_strings.is_empty() {
            out.insert("stop".into(), Value::Array(stop_strings));
        }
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

    if !all_tools_dropped && let Some(tc) = obj.get("tool_choice") {
        apply_tool_choice(tc, &mut out);
    }

    Ok(Value::Object(out))
}

/// Joins an Anthropic `system` field (string or text blocks) into one string, dropping any
/// Claude Code billing header block. Called by `request_to_chat` and for inline system messages.
fn extract_system_text(val: Option<&Value>) -> Option<String> {
    let val = val?;
    if let Some(s) = val.as_str() {
        if s.trim_start().starts_with(BILLING_HEADER_PREFIX) || s.is_empty() {
            return None;
        }
        return Some(s.to_string());
    }
    let blocks = val.as_array()?;
    let mut parts = Vec::new();
    for block in blocks {
        let text = if let Some(s) = block.as_str() {
            Some(s)
        } else if block
            .get("type")
            .and_then(Value::as_str)
            .is_none_or(|t| t == "text")
        {
            block.get("text").and_then(Value::as_str)
        } else {
            None
        };
        if let Some(t) = text {
            if t.trim_start().starts_with(BILLING_HEADER_PREFIX) || t.is_empty() {
                continue;
            }
            parts.push(t);
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

/// Converts a single Anthropic message object into one or more Chat Completions messages.
/// Splits user `tool_result` blocks into leading `role: "tool"` messages before any user content.
fn translate_request_message(msg: &Value, out: &mut Vec<Value>) -> Result<(), String> {
    let Some(role) = msg.get("role").and_then(Value::as_str) else {
        return Err("Each message must include a role.".into());
    };
    let content = msg.get("content");

    match role {
        "system" => {
            if let Some(text) = extract_system_text(content) {
                out.push(json!({ "role": "system", "content": text }));
            }
        }
        "assistant" => translate_assistant_message(content, out),
        "user" => translate_user_message(content, out),
        _ => {
            // Ignore unknown roles gracefully instead of failing on forward-compatible inputs.
        }
    }
    Ok(())
}

/// Converts an Anthropic assistant message into a Chat Completions assistant message.
/// Drops `thinking` and `redacted_thinking` blocks and maps `tool_use` blocks to `tool_calls`.
fn translate_assistant_message(content: Option<&Value>, out: &mut Vec<Value>) {
    let Some(content) = content else {
        out.push(json!({ "role": "assistant", "content": "" }));
        return;
    };
    if let Some(s) = content.as_str() {
        out.push(json!({ "role": "assistant", "content": s }));
        return;
    }
    let Some(blocks) = content.as_array() else {
        out.push(json!({ "role": "assistant", "content": "" }));
        return;
    };

    let mut text_parts: Vec<&str> = Vec::new();
    let mut tool_calls: Vec<Value> = Vec::new();

    for block in blocks {
        let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
        match block_type {
            "text" => {
                if let Some(t) = block.get("text").and_then(Value::as_str)
                    && !t.is_empty()
                {
                    text_parts.push(t);
                }
            }
            "tool_use" => {
                let id = block
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| next_id("call"));
                let name = block
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let arguments = normalize_args_string(block.get("input"));
                tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": {
                        "name": name,
                        "arguments": arguments,
                    }
                }));
            }
            "thinking" | "redacted_thinking" => {
                // Provider thinking blocks are never resent to Chat Completions endpoints.
            }
            _ => {}
        }
    }

    let mut msg_obj = Map::new();
    msg_obj.insert("role".into(), Value::String("assistant".into()));
    if text_parts.is_empty() {
        if tool_calls.is_empty() {
            msg_obj.insert("content".into(), Value::String(String::new()));
        } else {
            msg_obj.insert("content".into(), Value::Null);
        }
    } else {
        msg_obj.insert("content".into(), Value::String(text_parts.join("\n")));
    }
    if !tool_calls.is_empty() {
        msg_obj.insert("tool_calls".into(), Value::Array(tool_calls));
    }
    out.push(Value::Object(msg_obj));
}

/// Converts an Anthropic user message into `role: "tool"` messages followed by a `role: "user"`
/// message when user text, user images, or images extracted from `tool_result` blocks exist.
fn translate_user_message(content: Option<&Value>, out: &mut Vec<Value>) {
    let Some(content) = content else {
        out.push(json!({ "role": "user", "content": "" }));
        return;
    };
    if let Some(s) = content.as_str() {
        out.push(json!({ "role": "user", "content": s }));
        return;
    }
    let Some(blocks) = content.as_array() else {
        out.push(json!({ "role": "user", "content": "" }));
        return;
    };

    let mut tool_messages: Vec<Value> = Vec::new();
    let mut moved_images: Vec<Value> = Vec::new();
    let mut user_parts: Vec<Value> = Vec::new();
    let mut has_user_image = false;

    for block in blocks {
        let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
        match block_type {
            "tool_result" => {
                let tool_msg = translate_tool_result(block, &mut moved_images);
                tool_messages.push(tool_msg);
            }
            "text" => {
                if let Some(t) = block.get("text").and_then(Value::as_str) {
                    user_parts.push(json!({ "type": "text", "text": t }));
                }
            }
            "image" => {
                if let Some(img) = translate_anthropic_image(block) {
                    has_user_image = true;
                    user_parts.push(img);
                }
            }
            "thinking" | "redacted_thinking" => {}
            _ => {}
        }
    }

    let had_tools = !tool_messages.is_empty();
    out.extend(tool_messages);

    // Combine images extracted from tool_results with user blocks in a single following user turn.
    let mut combined_parts = Vec::with_capacity(moved_images.len() + user_parts.len());
    let has_any_image = has_user_image || !moved_images.is_empty();
    combined_parts.extend(moved_images);
    combined_parts.extend(user_parts);

    if combined_parts.is_empty() {
        if !had_tools {
            out.push(json!({ "role": "user", "content": "" }));
        }
        return;
    }

    if !has_any_image {
        let joined: String = combined_parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        out.push(json!({ "role": "user", "content": joined }));
    } else {
        out.push(json!({ "role": "user", "content": combined_parts }));
    }
}

/// Converts one Anthropic `tool_result` block into a Chat Completions `role: "tool"` message.
/// Marks `is_error` in the text and moves embedded images into `moved_images` for the user turn.
fn translate_tool_result(block: &Value, moved_images: &mut Vec<Value>) -> Value {
    let tool_call_id = block
        .get("tool_use_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let is_error = block
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut text_parts: Vec<String> = Vec::new();
    let mut found_image = false;

    match block.get("content") {
        Some(Value::String(s)) => {
            text_parts.push(s.clone());
        }
        Some(Value::Array(items)) => {
            for item in items {
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                match item_type {
                    "text" => {
                        if let Some(t) = item.get("text").and_then(Value::as_str) {
                            text_parts.push(t.to_string());
                        }
                    }
                    "image" => {
                        if let Some(img) = translate_anthropic_image(item) {
                            found_image = true;
                            moved_images.push(img);
                        }
                    }
                    _ => {}
                }
            }
        }
        Some(Value::Null) | None => {}
        Some(other) => {
            if let Ok(serialized) = serde_json::to_string(other) {
                text_parts.push(serialized);
            }
        }
    }

    let mut text = text_parts.join("\n");
    if text.is_empty() && found_image {
        text = "[Image attached in following user message]".to_string();
    }
    if is_error {
        if text.is_empty() {
            text = "Error".to_string();
        } else {
            text = format!("Error: {text}");
        }
    }

    json!({
        "role": "tool",
        "tool_call_id": tool_call_id,
        "content": text,
    })
}

/// Converts an Anthropic `image` content block (base64 or url source) into an OpenAI `image_url`.
/// Called for both user message images and images extracted from `tool_result` blocks.
fn translate_anthropic_image(block: &Value) -> Option<Value> {
    let source = block.get("source")?.as_object()?;
    let source_type = source.get("type").and_then(Value::as_str)?;
    let url = match source_type {
        "base64" => {
            let data = source
                .get("data")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())?;
            let media_type = source
                .get("media_type")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("image/png");
            format!("data:{media_type};base64,{data}")
        }
        "url" => source
            .get("url")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())?
            .to_string(),
        _ => return None,
    };
    Some(json!({
        "type": "image_url",
        "image_url": { "url": url }
    }))
}

/// Translates Anthropic client tools (`input_schema` -> `parameters`) and drops server-side tools
/// (such as `web_search`) that have no `input_schema`.
fn translate_tools(tools: Option<&Value>) -> Vec<Value> {
    let Some(arr) = tools.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for tool in arr {
        let Some(name) = tool
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(schema) = tool.get("input_schema").filter(|v| v.is_object()) else {
            // Drop Anthropic server tools (web_search, bash, text_editor, etc.) without input_schema.
            continue;
        };
        let mut func = Map::new();
        func.insert("name".into(), Value::String(name.to_string()));
        if let Some(desc) = tool.get("description").and_then(Value::as_str) {
            func.insert("description".into(), Value::String(desc.to_string()));
        }
        func.insert("parameters".into(), schema.clone());
        out.push(json!({
            "type": "function",
            "function": Value::Object(func),
        }));
    }
    out
}

/// Translates Anthropic `tool_choice` (`auto`, `any`, `tool`, `none`) and `disable_parallel_tool_use`
/// into Chat Completions `tool_choice` and `parallel_tool_calls`.
fn apply_tool_choice(tc: &Value, out: &mut Map<String, Value>) {
    if let Some(s) = tc.as_str() {
        let mapped = match s {
            "any" | "required" => "required",
            "none" => "none",
            _ => "auto",
        };
        out.insert("tool_choice".into(), Value::String(mapped.into()));
        return;
    }

    let Some(obj) = tc.as_object() else {
        return;
    };
    if let Some(disable) = obj
        .get("disable_parallel_tool_use")
        .and_then(Value::as_bool)
    {
        out.insert("parallel_tool_calls".into(), Value::Bool(!disable));
    }

    let Some(kind) = obj.get("type").and_then(Value::as_str) else {
        return;
    };
    match kind {
        "auto" => {
            out.insert("tool_choice".into(), Value::String("auto".into()));
        }
        "any" => {
            out.insert("tool_choice".into(), Value::String("required".into()));
        }
        "none" => {
            out.insert("tool_choice".into(), Value::String("none".into()));
        }
        "tool" => {
            if let Some(name) = obj
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                out.insert(
                    "tool_choice".into(),
                    json!({
                        "type": "function",
                        "function": { "name": name }
                    }),
                );
            }
        }
        _ => {}
    }
}

/// Maps a Chat Completions `finish_reason` to an Anthropic `stop_reason`, forcing `"tool_use"`
/// when tool calls were emitted but the provider erroneously reported `"stop"` or omitted it.
fn map_stop_reason(finish_reason: Option<&str>, has_tool_calls: bool) -> &'static str {
    let mapped = match finish_reason {
        Some("length") => "max_tokens",
        Some("tool_calls") | Some("function_call") => "tool_use",
        Some("content_filter") => "refusal",
        Some("stop") | None | Some(_) => "end_turn",
    };
    if has_tool_calls && mapped == "end_turn" {
        "tool_use"
    } else {
        mapped
    }
}

/// Formats normalized `UsageInfo` as an Anthropic `usage` object where `input_tokens` excludes
/// cached input tokens per Anthropic's Messages API convention.
fn anthropic_usage(usage: UsageInfo) -> Value {
    let non_cached_input = usage.prompt_tokens.saturating_sub(usage.cached_tokens);
    let mut map = Map::new();
    map.insert("input_tokens".into(), json!(non_cached_input));
    map.insert("output_tokens".into(), json!(usage.completion_tokens));
    if usage.cached_tokens > 0 {
        map.insert("cache_read_input_tokens".into(), json!(usage.cached_tokens));
    }
    if usage.cache_creation_tokens > 0 {
        map.insert(
            "cache_creation_input_tokens".into(),
            json!(usage.cache_creation_tokens),
        );
    }
    Value::Object(map)
}

/// Turns a finished Chat Completions answer into this format; `model` is the name the client used.
pub fn response_from_chat(chat: &Value, model: &str) -> Value {
    let id = chat
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| next_id("msg"));

    let choice = chat
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first());
    let message = choice.and_then(|c| c.get("message"));
    let finish_reason = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(Value::as_str);

    let mut content: Vec<Value> = Vec::new();
    let mut has_tool_calls = false;

    if let Some(msg) = message {
        if let Some(reasoning) = extract_reasoning(msg) {
            content.push(json!({
                "type": "thinking",
                "thinking": reasoning,
                "signature": "",
            }));
        }

        let text = extract_chat_text(msg.get("content"));
        if !text.is_empty() {
            content.push(json!({
                "type": "text",
                "text": text,
            }));
        }

        if let Some(tool_calls) = msg.get("tool_calls").and_then(Value::as_array) {
            for tc in tool_calls {
                let tc_id = tc
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| next_id("toolu"));
                let func = tc.get("function");
                let name = func
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let input = parse_args_object(func.and_then(|f| f.get("arguments")));
                content.push(json!({
                    "type": "tool_use",
                    "id": tc_id,
                    "name": name,
                    "input": input,
                }));
                has_tool_calls = true;
            }
        }
    }

    let stop_reason = map_stop_reason(finish_reason, has_tool_calls);
    let usage = extract_usage(chat.get("usage")).unwrap_or_default();

    json!({
        "id": id,
        "type": "message",
        "role": "assistant",
        "model": model,
        "content": content,
        "stop_reason": stop_reason,
        "stop_sequence": Value::Null,
        "usage": anthropic_usage(usage),
    })
}

/// Active non-tool content block currently open in an Anthropic SSE stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTextBlock {
    Thinking(usize),
    Text(usize),
}

/// Per-tool-call streaming state kept until `finish()` closes all tool blocks.
struct ToolBlockState {
    provider_index: Option<usize>,
    provider_id: Option<String>,
    anthropic_id: String,
    name: String,
    block_index: Option<usize>,
    buffered_args: String,
    has_non_ws_args: bool,
    stopped: bool,
}

impl ToolSlotMeta for ToolBlockState {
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
    message_id: String,
    started: bool,
    finished: bool,
    next_block_index: usize,
    active_text: Option<ActiveTextBlock>,
    tool_blocks: Vec<ToolBlockState>,
    finish_reason: Option<String>,
    usage: UsageInfo,
}

impl StreamTranslator {
    /// Creates a new stream translator for the client's requested `model` name.
    pub fn new(model: &str) -> Self {
        Self {
            model: model.to_string(),
            message_id: next_id("msg"),
            started: false,
            finished: false,
            next_block_index: 0,
            active_text: None,
            tool_blocks: Vec::new(),
            finish_reason: None,
            usage: UsageInfo::default(),
        }
    }

    /// Emits `message_start` once, before any content block or terminal event.
    fn ensure_started(&mut self, out: &mut Vec<String>) {
        if self.started {
            return;
        }
        self.started = true;
        let mut start_usage = Map::new();
        let non_cached = self
            .usage
            .prompt_tokens
            .saturating_sub(self.usage.cached_tokens);
        start_usage.insert("input_tokens".into(), json!(non_cached));
        start_usage.insert("output_tokens".into(), json!(0));
        if self.usage.cached_tokens > 0 {
            start_usage.insert(
                "cache_read_input_tokens".into(),
                json!(self.usage.cached_tokens),
            );
        }
        if self.usage.cache_creation_tokens > 0 {
            start_usage.insert(
                "cache_creation_input_tokens".into(),
                json!(self.usage.cache_creation_tokens),
            );
        }

        out.push(format_sse(
            "message_start",
            &json!({
                "type": "message_start",
                "message": {
                    "id": self.message_id,
                    "type": "message",
                    "role": "assistant",
                    "model": self.model,
                    "content": [],
                    "stop_reason": Value::Null,
                    "stop_sequence": Value::Null,
                    "usage": Value::Object(start_usage),
                }
            }),
        ));
    }

    /// Closes any open thinking or text block so a different block type can start cleanly.
    fn close_active_text(&mut self, out: &mut Vec<String>) {
        if let Some(active) = self.active_text.take() {
            let idx = match active {
                ActiveTextBlock::Thinking(i) | ActiveTextBlock::Text(i) => i,
            };
            out.push(format_sse(
                "content_block_stop",
                &json!({
                    "type": "content_block_stop",
                    "index": idx,
                }),
            ));
        }
    }

    /// Starts a tool block once its name is known (or forced at finish) and flushes buffered args.
    fn start_tool_block(&mut self, slot: usize, out: &mut Vec<String>) {
        if self.tool_blocks[slot].block_index.is_some() {
            return;
        }
        let idx = self.next_block_index;
        self.next_block_index += 1;
        let tc = &mut self.tool_blocks[slot];
        tc.block_index = Some(idx);

        out.push(format_sse(
            "content_block_start",
            &json!({
                "type": "content_block_start",
                "index": idx,
                "content_block": {
                    "type": "tool_use",
                    "id": tc.anthropic_id,
                    "name": tc.name,
                    "input": {},
                }
            }),
        ));

        if !tc.buffered_args.is_empty() {
            let buffered = std::mem::take(&mut tc.buffered_args);
            if !buffered.trim().is_empty() {
                tc.has_non_ws_args = true;
            }
            out.push(format_sse(
                "content_block_delta",
                &json!({
                    "type": "content_block_delta",
                    "index": idx,
                    "delta": {
                        "type": "input_json_delta",
                        "partial_json": buffered,
                    }
                }),
            ));
        }
    }

    /// Closes all open tool blocks in index order, emitting `"{}"` for any call with empty args.
    fn close_open_tool_blocks(&mut self, out: &mut Vec<String>) {
        for slot in 0..self.tool_blocks.len() {
            if self.tool_blocks[slot].stopped {
                continue;
            }
            if self.tool_blocks[slot].block_index.is_none() {
                self.start_tool_block(slot, out);
            }
            let tc = &mut self.tool_blocks[slot];
            let Some(idx) = tc.block_index else {
                continue;
            };
            if !tc.has_non_ws_args {
                tc.has_non_ws_args = true;
                out.push(format_sse(
                    "content_block_delta",
                    &json!({
                        "type": "content_block_delta",
                        "index": idx,
                        "delta": {
                            "type": "input_json_delta",
                            "partial_json": "{}",
                        }
                    }),
                ));
            }
            tc.stopped = true;
            out.push(format_sse(
                "content_block_stop",
                &json!({
                    "type": "content_block_stop",
                    "index": idx,
                }),
            ));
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

        if !self.started
            && let Some(id) = chunk
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        {
            self.message_id = id.to_string();
        }
        if let Some(usage) = extract_usage(chunk.get("usage")) {
            self.usage = usage;
        }

        let Some(choice) = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        else {
            // Usage-only final chunk with empty `choices`: stored above for `finish()`.
            return Vec::new();
        };

        let mut out = Vec::new();

        if let Some(reason) = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            self.finish_reason = Some(reason.to_string());
        }

        let Some(delta) = choice.get("delta") else {
            return out;
        };

        if delta.get("role").and_then(Value::as_str).is_some() {
            self.ensure_started(&mut out);
        }

        if let Some(reasoning) = extract_reasoning(delta) {
            self.ensure_started(&mut out);
            let idx = match self.active_text {
                Some(ActiveTextBlock::Thinking(i)) => i,
                _ => {
                    self.close_active_text(&mut out);
                    let i = self.next_block_index;
                    self.next_block_index += 1;
                    self.active_text = Some(ActiveTextBlock::Thinking(i));
                    out.push(format_sse(
                        "content_block_start",
                        &json!({
                            "type": "content_block_start",
                            "index": i,
                            "content_block": {
                                "type": "thinking",
                                "thinking": "",
                            }
                        }),
                    ));
                    i
                }
            };
            out.push(format_sse(
                "content_block_delta",
                &json!({
                    "type": "content_block_delta",
                    "index": idx,
                    "delta": {
                        "type": "thinking_delta",
                        "thinking": reasoning,
                    }
                }),
            ));
        }

        if let Some(text) = delta
            .get("content")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            self.ensure_started(&mut out);
            let idx = match self.active_text {
                Some(ActiveTextBlock::Text(i)) => i,
                _ => {
                    self.close_active_text(&mut out);
                    let i = self.next_block_index;
                    self.next_block_index += 1;
                    self.active_text = Some(ActiveTextBlock::Text(i));
                    out.push(format_sse(
                        "content_block_start",
                        &json!({
                            "type": "content_block_start",
                            "index": i,
                            "content_block": {
                                "type": "text",
                                "text": "",
                            }
                        }),
                    ));
                    i
                }
            };
            out.push(format_sse(
                "content_block_delta",
                &json!({
                    "type": "content_block_delta",
                    "index": idx,
                    "delta": {
                        "type": "text_delta",
                        "text": text,
                    }
                }),
            ));
        }

        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc_val in tool_calls {
                let parsed = parse_tool_delta(tc_val);
                if parsed.id.is_none() && parsed.name.is_none() && parsed.arguments.is_none() {
                    continue;
                }
                self.ensure_started(&mut out);
                self.close_active_text(&mut out);

                let slot = match resolve_tool_slot(&self.tool_blocks, &parsed) {
                    Some(existing) => {
                        let tc = &mut self.tool_blocks[existing];
                        if tc.provider_id.is_none()
                            && let Some(id) = parsed.id
                        {
                            tc.provider_id = Some(id.to_string());
                            if tc.block_index.is_none() {
                                tc.anthropic_id = id.to_string();
                            }
                        }
                        if let Some(name) = parsed.name {
                            if tc.name.is_empty() {
                                tc.name = name.to_string();
                            } else if tc.block_index.is_none() {
                                tc.name.push_str(name);
                            }
                        }
                        existing
                    }
                    None => {
                        let anthropic_id = parsed
                            .id
                            .map(ToString::to_string)
                            .unwrap_or_else(|| next_id("toolu"));
                        self.tool_blocks.push(ToolBlockState {
                            provider_index: parsed.index,
                            provider_id: parsed.id.map(ToString::to_string),
                            anthropic_id,
                            name: parsed.name.unwrap_or("").to_string(),
                            block_index: None,
                            buffered_args: String::new(),
                            has_non_ws_args: false,
                            stopped: false,
                        });
                        self.tool_blocks.len() - 1
                    }
                };

                if !self.tool_blocks[slot].name.is_empty() {
                    self.start_tool_block(slot, &mut out);
                }

                if let Some(args) = parsed.arguments.as_deref()
                    && !args.is_empty()
                {
                    let tc = &mut self.tool_blocks[slot];
                    if let Some(idx) = tc.block_index {
                        if !args.trim().is_empty() {
                            tc.has_non_ws_args = true;
                        }
                        out.push(format_sse(
                            "content_block_delta",
                            &json!({
                                "type": "content_block_delta",
                                "index": idx,
                                "delta": {
                                    "type": "input_json_delta",
                                    "partial_json": args,
                                }
                            }),
                        ));
                    } else {
                        tc.buffered_args.push_str(args);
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
        self.ensure_started(&mut out);
        self.close_active_text(&mut out);
        self.close_open_tool_blocks(&mut out);

        let has_tool_calls = !self.tool_blocks.is_empty();
        let stop_reason = map_stop_reason(self.finish_reason.as_deref(), has_tool_calls);

        out.push(format_sse(
            "message_delta",
            &json!({
                "type": "message_delta",
                "delta": {
                    "stop_reason": stop_reason,
                    "stop_sequence": Value::Null,
                },
                "usage": anthropic_usage(self.usage),
            }),
        ));
        out.push(format_sse(
            "message_stop",
            &json!({ "type": "message_stop" }),
        ));
        out
    }

    /// The provider failed in mid-stream: this format's error event.
    pub fn fail(&mut self, message: &str) -> Vec<String> {
        self.finished = true;
        vec![format_sse(
            "error",
            &json!({
                "type": "error",
                "error": {
                    "type": "api_error",
                    "message": message,
                }
            }),
        )]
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
    fn request_system_string_and_blocks_drop_billing_header() {
        let req = json!({
            "model": "claude-sonnet-4-5",
            "system": [
                { "type": "text", "text": "x-anthropic-billing-header: cc_version=2.1; cc_entrypoint=cli" },
                { "type": "text", "text": "You are Claude Code." },
                { "type": "text", "text": "Follow instructions." }
            ],
            "messages": [
                { "role": "system", "content": "Extra inline system." },
                { "role": "user", "content": "Hi" }
            ],
            "max_tokens": 1024,
            "temperature": 0.2,
            "top_p": 0.9,
            "stop_sequences": ["DONE", "STOP"],
            "stream": true,
            "unknown_future_field": { "nested": true }
        });

        let chat = request_to_chat(&req, "llama-3.3-70b").expect("valid request");
        assert_eq!(chat["model"], "llama-3.3-70b");
        assert_eq!(chat["max_tokens"], 1024);
        assert_eq!(chat["temperature"], 0.2);
        assert_eq!(chat["top_p"], 0.9);
        assert_eq!(chat["stop"], json!(["DONE", "STOP"]));
        assert_eq!(chat["stream"], true);
        assert_eq!(chat["stream_options"]["include_usage"], true);

        let msgs = chat["messages"].as_array().expect("messages array");
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0]["role"], "system");
        assert_eq!(
            msgs[0]["content"],
            "You are Claude Code.\n\nFollow instructions."
        );
        assert_eq!(msgs[1]["role"], "system");
        assert_eq!(msgs[1]["content"], "Extra inline system.");
        assert_eq!(msgs[2]["role"], "user");
        assert_eq!(msgs[2]["content"], "Hi");
    }

    #[test]
    fn request_images_tools_tool_results_ordering_and_thinking_dropped() {
        let req = json!({
            "system": "Be concise.",
            "messages": [
                {
                    "role": "user",
                    "content": [
                        { "type": "text", "text": "Look at these" },
                        {
                            "type": "image",
                            "source": { "type": "base64", "media_type": "image/jpeg", "data": "QUJD" }
                        },
                        {
                            "type": "image",
                            "source": { "type": "url", "url": "https://example.com/pic.png" }
                        }
                    ]
                },
                {
                    "role": "assistant",
                    "content": [
                        { "type": "thinking", "thinking": "secret chain", "signature": "sig" },
                        { "type": "redacted_thinking", "data": "opaque" },
                        { "type": "text", "text": "Running tool" },
                        { "type": "tool_use", "id": "toolu_1", "name": "read_file", "input": { "path": "a.rs" } }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "text", "text": "User note before result" },
                        {
                            "type": "tool_result",
                            "tool_use_id": "toolu_1",
                            "is_error": true,
                            "content": [
                                { "type": "text", "text": "permission denied" },
                                {
                                    "type": "image",
                                    "source": { "type": "base64", "media_type": "image/png", "data": "iVBORw==" }
                                }
                            ]
                        }
                    ]
                }
            ],
            "tools": [
                {
                    "name": "read_file",
                    "description": "Reads a file",
                    "input_schema": { "type": "object", "properties": { "path": { "type": "string" } } }
                },
                {
                    "type": "web_search_20250305",
                    "name": "web_search"
                }
            ],
            "tool_choice": { "type": "any", "disable_parallel_tool_use": true }
        });

        let chat = request_to_chat(&req, "gpt-4o").expect("valid request");
        let msgs = chat["messages"].as_array().expect("messages");
        assert_eq!(msgs.len(), 5);
        assert_eq!(
            msgs[0],
            json!({ "role": "system", "content": "Be concise." })
        );

        // User message with base64 + url images.
        let user0 = msgs[1]["content"].as_array().expect("multimodal content");
        assert_eq!(user0[0], json!({ "type": "text", "text": "Look at these" }));
        assert_eq!(
            user0[1],
            json!({ "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,QUJD" } })
        );
        assert_eq!(
            user0[2],
            json!({ "type": "image_url", "image_url": { "url": "https://example.com/pic.png" } })
        );

        // Assistant message drops thinking/redacted_thinking and converts tool_use.
        assert_eq!(msgs[2]["role"], "assistant");
        assert_eq!(msgs[2]["content"], "Running tool");
        assert_eq!(msgs[2]["tool_calls"][0]["id"], "toolu_1");
        assert_eq!(msgs[2]["tool_calls"][0]["function"]["name"], "read_file");
        assert_eq!(
            msgs[2]["tool_calls"][0]["function"]["arguments"],
            "{\"path\":\"a.rs\"}"
        );

        // Tool result comes directly after assistant, BEFORE user text, with is_error marked.
        assert_eq!(msgs[3]["role"], "tool");
        assert_eq!(msgs[3]["tool_call_id"], "toolu_1");
        assert_eq!(msgs[3]["content"], "Error: permission denied");

        // Moved image from tool_result + user text follow in a user message.
        assert_eq!(msgs[4]["role"], "user");
        let user4 = msgs[4]["content"].as_array().expect("user content parts");
        assert_eq!(
            user4[0],
            json!({ "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBORw==" } })
        );
        assert_eq!(
            user4[1],
            json!({ "type": "text", "text": "User note before result" })
        );

        // Server tool without input_schema dropped; client tool mapped.
        let tools = chat["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["function"]["name"], "read_file");
        assert_eq!(
            tools[0]["function"]["parameters"]["properties"]["path"]["type"],
            "string"
        );
        assert_eq!(chat["tool_choice"], "required");
        assert_eq!(chat["parallel_tool_calls"], false);
    }

    #[test]
    fn request_tool_choice_variants_and_validation() {
        let base = json!({ "messages": [{ "role": "user", "content": "hi" }] });

        let mut r = base.clone();
        r["tool_choice"] = json!({ "type": "auto" });
        assert_eq!(request_to_chat(&r, "m").unwrap()["tool_choice"], "auto");

        r["tool_choice"] = json!({ "type": "none" });
        assert_eq!(request_to_chat(&r, "m").unwrap()["tool_choice"], "none");

        r["tool_choice"] = json!({ "type": "tool", "name": "bash" });
        assert_eq!(
            request_to_chat(&r, "m").unwrap()["tool_choice"],
            json!({ "type": "function", "function": { "name": "bash" } })
        );

        assert!(request_to_chat(&json!("bad"), "m").is_err());
        assert!(request_to_chat(&json!({}), "m").is_err());
    }

    #[test]
    fn response_from_chat_reasoning_tools_cached_usage_and_stop_override() {
        let chat = json!({
            "id": "chatcmpl-1",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "reasoning_content": "Let me think.",
                    "content": "Calling tools.",
                    "tool_calls": [
                        {
                            "id": "call_1",
                            "type": "function",
                            "function": { "name": "get_a", "arguments": "{\"x\":1}" }
                        },
                        {
                            "id": "",
                            "type": "function",
                            "function": { "name": "get_b", "arguments": "" }
                        }
                    ]
                },
                "finish_reason": "stop"
            }],
            "usage": {
                "prompt_tokens": 100,
                "completion_tokens": 35,
                "prompt_tokens_details": { "cached_tokens": 40 }
            }
        });

        let resp = response_from_chat(&chat, "claude-opus-4");
        assert_eq!(resp["id"], "chatcmpl-1");
        assert_eq!(resp["model"], "claude-opus-4");
        assert_eq!(resp["stop_reason"], "tool_use");
        assert_eq!(resp["usage"]["input_tokens"], 60);
        assert_eq!(resp["usage"]["output_tokens"], 35);
        assert_eq!(resp["usage"]["cache_read_input_tokens"], 40);

        let content = resp["content"].as_array().expect("content array");
        assert_eq!(content.len(), 4);
        assert_eq!(content[0]["type"], "thinking");
        assert_eq!(content[0]["thinking"], "Let me think.");
        assert_eq!(
            content[1],
            json!({ "type": "text", "text": "Calling tools." })
        );
        assert_eq!(
            content[2],
            json!({ "type": "tool_use", "id": "call_1", "name": "get_a", "input": { "x": 1 } })
        );
        assert_eq!(content[3]["type"], "tool_use");
        assert_eq!(content[3]["name"], "get_b");
        assert_eq!(content[3]["input"], json!({}));
        assert!(!content[3]["id"].as_str().unwrap().is_empty());
    }

    #[test]
    fn response_stop_reasons() {
        for (provider_reason, expected) in [
            ("stop", "end_turn"),
            ("length", "max_tokens"),
            ("tool_calls", "tool_use"),
            ("content_filter", "refusal"),
        ] {
            let chat = json!({
                "choices": [{
                    "message": { "role": "assistant", "content": "ok" },
                    "finish_reason": provider_reason
                }]
            });
            assert_eq!(response_from_chat(&chat, "m")["stop_reason"], expected);
        }
    }

    #[test]
    fn stream_thinking_text_multiple_tools_missing_index_id_and_final_usage() {
        let mut tr = StreamTranslator::new("claude-sonnet-4");
        let mut all = Vec::new();

        // Reasoning arrives using `reasoning` field.
        all.extend(tr.feed(&json!({
            "id": "chatcmpl-stream-1",
            "choices": [{ "index": 0, "delta": { "role": "assistant", "reasoning": "step 1" } }]
        })));
        // Text arrives next.
        all.extend(tr.feed(&json!({
            "choices": [{ "index": 0, "delta": { "content": "Hello " } }]
        })));
        all.extend(tr.feed(&json!({
            "choices": [{ "index": 0, "delta": { "content": "world" } }]
        })));
        // Tool 0: arguments in pieces.
        all.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_a",
                        "type": "function",
                        "function": { "name": "alpha", "arguments": "{\"k\":" }
                    }]
                }
            }]
        })));
        all.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "function": { "arguments": "\"v\"}" }
                    }]
                }
            }]
        })));
        // Tool 1: missing index AND missing id, empty arguments -> must emit "{}".
        all.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "type": "function",
                        "function": { "name": "beta", "arguments": "" }
                    }]
                }
            }]
        })));
        // Tool 2: missing index, arguments all at once.
        all.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "id": "call_c",
                        "type": "function",
                        "function": { "name": "gamma", "arguments": "{\"n\":3}" }
                    }]
                }
            }]
        })));
        // Provider wrongly says finish_reason: "stop" despite tool calls.
        all.extend(tr.feed(&json!({
            "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }]
        })));
        // Final chunk has empty choices and usage with cached tokens.
        all.extend(tr.feed(&json!({
            "choices": [],
            "usage": {
                "prompt_tokens": 200,
                "completion_tokens": 80,
                "prompt_tokens_details": { "cached_tokens": 50 }
            }
        })));
        all.extend(tr.finish());
        // Calling finish() twice is a safe no-op.
        assert!(tr.finish().is_empty());

        let events = parse_sse(&all);
        let summary: Vec<(&str, Option<u64>, Option<&str>)> = events
            .iter()
            .map(|(ev, data)| {
                let idx = data.get("index").and_then(Value::as_u64);
                let delta_type = data
                    .get("delta")
                    .and_then(|d| d.get("type"))
                    .and_then(Value::as_str);
                (ev.as_str(), idx, delta_type)
            })
            .collect();

        assert_eq!(
            summary,
            vec![
                ("message_start", None, None),
                ("content_block_start", Some(0), None),
                ("content_block_delta", Some(0), Some("thinking_delta")),
                ("content_block_stop", Some(0), None),
                ("content_block_start", Some(1), None),
                ("content_block_delta", Some(1), Some("text_delta")),
                ("content_block_delta", Some(1), Some("text_delta")),
                ("content_block_stop", Some(1), None),
                ("content_block_start", Some(2), None),
                ("content_block_delta", Some(2), Some("input_json_delta")),
                ("content_block_delta", Some(2), Some("input_json_delta")),
                ("content_block_start", Some(3), None),
                ("content_block_start", Some(4), None),
                ("content_block_delta", Some(4), Some("input_json_delta")),
                ("content_block_stop", Some(2), None),
                ("content_block_delta", Some(3), Some("input_json_delta")),
                ("content_block_stop", Some(3), None),
                ("content_block_stop", Some(4), None),
                ("message_delta", None, None),
                ("message_stop", None, None),
            ]
        );

        // Verify empty tool call got "{}" partial_json.
        assert_eq!(events[15].1["delta"]["partial_json"], "{}");
        // Verify stop_reason overridden to tool_use and cached usage excluded from input_tokens.
        let msg_delta = &events[18].1;
        assert_eq!(msg_delta["delta"]["stop_reason"], "tool_use");
        assert_eq!(msg_delta["usage"]["input_tokens"], 150);
        assert_eq!(msg_delta["usage"]["output_tokens"], 80);
        assert_eq!(msg_delta["usage"]["cache_read_input_tokens"], 50);
    }

    #[test]
    fn stream_empty_finish_and_fail_and_odd_inputs_never_panic() {
        let mut empty = StreamTranslator::new("claude-sonnet-4");
        let events = parse_sse(&empty.finish());
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].0, "message_start");
        assert_eq!(events[1].0, "message_delta");
        assert_eq!(events[1].1["delta"]["stop_reason"], "end_turn");
        assert_eq!(events[2].0, "message_stop");
        assert!(empty.finish().is_empty());

        let mut odd = StreamTranslator::new("claude-sonnet-4");
        assert!(odd.feed(&Value::Null).is_empty());
        assert!(odd.feed(&json!("not-an-object")).is_empty());
        assert!(odd.feed(&json!({ "choices": [123] })).is_empty());
        let err_events = parse_sse(&odd.fail("upstream timeout"));
        assert_eq!(err_events.len(), 1);
        assert_eq!(err_events[0].0, "error");
        assert_eq!(err_events[0].1["error"]["message"], "upstream timeout");
        assert!(odd.finish().is_empty());
    }

    #[test]
    fn request_billing_only_system_and_server_only_tools_dropped() {
        let req = json!({
            "system": [
                { "type": "text", "text": "x-anthropic-billing-header: cc_version=2.1" }
            ],
            "messages": [
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "t1", "content": "plain ok" },
                        {
                            "type": "tool_result",
                            "tool_use_id": "t2",
                            "content": [{
                                "type": "image",
                                "source": { "type": "url", "url": "https://example.com/shot.png" }
                            }]
                        }
                    ]
                }
            ],
            "tools": [{ "type": "web_search_20250305", "name": "web_search" }],
            "tool_choice": { "type": "auto" }
        });

        let chat = request_to_chat(&req, "m").expect("valid");
        assert!(chat.get("tools").is_none());
        assert!(chat.get("tool_choice").is_none());
        let msgs = chat["messages"].as_array().expect("messages");
        assert_eq!(msgs.len(), 3);
        assert_eq!(
            msgs[0],
            json!({ "role": "tool", "tool_call_id": "t1", "content": "plain ok" })
        );
        assert_eq!(msgs[1]["role"], "tool");
        assert_eq!(msgs[1]["tool_call_id"], "t2");
        assert_eq!(msgs[2]["role"], "user");
        assert_eq!(
            msgs[2]["content"][0],
            json!({ "type": "image_url", "image_url": { "url": "https://example.com/shot.png" } })
        );
    }

    #[test]
    fn stream_reused_index_and_inline_error_chunk() {
        let mut tr = StreamTranslator::new("claude-sonnet-4");
        let mut frames = Vec::new();
        frames.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_1",
                        "function": { "name": "first", "arguments": "{\"a\":1}" }
                    }]
                }
            }]
        })));
        // Provider erroneously reuses index: 0 for a second call with a new id.
        frames.extend(tr.feed(&json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_2",
                        "function": { "name": "second", "arguments": "{\"b\":" }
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
                        "function": { "arguments": "2}" }
                    }]
                }
            }]
        })));
        frames.extend(tr.finish());

        let events = parse_sse(&frames);
        let starts: Vec<&Value> = events
            .iter()
            .filter(|(e, _)| e == "content_block_start")
            .map(|(_, d)| d)
            .collect();
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0]["index"], 0);
        assert_eq!(starts[0]["content_block"]["id"], "call_1");
        assert_eq!(starts[1]["index"], 1);
        assert_eq!(starts[1]["content_block"]["id"], "call_2");

        let mut err_tr = StreamTranslator::new("claude-sonnet-4");
        let err_events = parse_sse(&err_tr.feed(&json!({
            "error": { "message": "rate limit" }
        })));
        assert_eq!(err_events.len(), 1);
        assert_eq!(err_events[0].0, "error");
        assert_eq!(err_events[0].1["error"]["message"], "rate limit");
    }
}
