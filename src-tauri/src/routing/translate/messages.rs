//! Anthropic Messages (Claude Code) to and from Chat Completions (T-193).

use serde_json::Value;

/// Turns a request into a Chat Completions body for `model` (the provider's own model name).
/// Err is a sentence for the client's 400 answer.
pub fn request_to_chat(_body: &Value, _model: &str) -> Result<Value, String> {
    Err("Not built yet.".into())
}

/// Turns a finished Chat Completions answer into this format; `model` is the name the client used.
pub fn response_from_chat(_chat: &Value, _model: &str) -> Value {
    Value::Null
}

/// Turns Chat Completions stream chunks into this format's SSE frames, each a complete
/// `event: ...\ndata: ...\n\n` text.
pub struct StreamTranslator {
    _model: String,
}

impl StreamTranslator {
    pub fn new(model: &str) -> Self {
        Self {
            _model: model.to_string(),
        }
    }

    /// One parsed `data:` chunk from the provider.
    pub fn feed(&mut self, _chunk: &Value) -> Vec<String> {
        Vec::new()
    }

    /// The provider's stream ended (`[DONE]` or closed): close open blocks and send the last events.
    pub fn finish(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// The provider failed in mid-stream: this format's error event.
    pub fn fail(&mut self, _message: &str) -> Vec<String> {
        Vec::new()
    }
}
