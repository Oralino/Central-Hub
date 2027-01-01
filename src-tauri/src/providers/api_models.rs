//! The models an Anthropic, OpenAI or Grok API key can use (T-131, T-230), from each API's
//! free `/v1/models` list, so new models show up without a Central release. Called by
//! `chats::runs` for the picker's API sources; the caller falls back to its own short list
//! when this returns None.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::credentials::{self, CredentialStore};
use super::http;

const MAX_AGE: Duration = Duration::from_secs(600);
/// A failed read is kept this long, so being offline doesn't slow every picker open.
const FAILED_AGE: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(4);
/// OpenAI lists every model it ever served; the newest ones are enough for a menu.
const OPENAI_MAX: usize = 12;

/// The last answer for one provider.
struct Read {
    /// Which key was used (a hash, never the key), so a replaced key is asked about at once.
    key: u64,
    at: Instant,
    ok: bool,
    /// The last good list; kept when a later read fails.
    ids: Option<Vec<String>>,
}

/// The model ids `provider` ("anthropic", "openai" or "xai") lists for the saved key, newest
/// first. None without a key, or when the list was never read. `keep` names models that stay
/// in a shortened list as long as the API still has them.
pub fn list(store: &dyn CredentialStore, provider: &str, keep: &[&str]) -> Option<Vec<String>> {
    static CACHE: Mutex<Option<HashMap<String, Read>>> = Mutex::new(None);
    let key = credentials::load_provider_key(store, provider).ok()??;
    // Held over the request on purpose: a second caller waits for the answer, not asks again.
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = cache.get_or_insert_default();
    let key_hash = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        key.expose().hash(&mut h);
        h.finish()
    };
    let last = cache.get(provider).filter(|r| r.key == key_hash);
    if let Some(r) = last
        && r.at.elapsed() < if r.ok { MAX_AGE } else { FAILED_AGE }
    {
        return r.ids.clone();
    }
    let old = last.and_then(|r| r.ids.clone());
    let bearer = format!("Bearer {}", key.expose());
    let reply = match provider {
        "anthropic" => http::get_json(
            "https://api.anthropic.com/v1/models?limit=100",
            &[
                ("x-api-key", key.expose()),
                ("anthropic-version", "2023-06-01"),
            ],
            TIMEOUT,
        ),
        "openai" => http::get_json(
            "https://api.openai.com/v1/models",
            &[("Authorization", &bearer)],
            TIMEOUT,
        ),
        "xai" => http::get_json(
            "https://api.grok.com/v1/models",
            &[("Authorization", &bearer)],
            TIMEOUT,
        ),
        _ => return None,
    };
    let ids = reply
        .ok()
        .filter(|(status, _)| *status == 200)
        .map(|(_, body)| parse(provider, &body, keep))
        .filter(|ids| !ids.is_empty());
    let read = Read {
        key: key_hash,
        at: Instant::now(),
        ok: ids.is_some(),
        ids: ids.or(old),
    };
    let ids = read.ids.clone();
    cache.insert(provider.to_string(), read);
    ids
}

/// Reads the ids out of a `/v1/models` reply. Pure, so the filters are testable.
fn parse(provider: &str, body: &[u8], keep: &[&str]) -> Vec<String> {
    let root: Value = serde_json::from_slice(body).unwrap_or_default();
    let mut rows: Vec<(i64, String)> = root["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["id"]
                .as_str()
                .filter(|id| crate::chats::runs::valid_model(id))?;
            Some((m["created"].as_i64().unwrap_or(0), id.to_string()))
        })
        .filter(|(_, id)| match provider {
            "openai" => is_openai_chat_model(id),
            "xai" => is_xai_chat_model(id),
            _ => true,
        })
        .collect();
    // Anthropic already lists the newest first and has no `created`; the sort is stable.
    rows.sort_by_key(|(created, _)| std::cmp::Reverse(*created));
    if provider == "openai" {
        let mut n = 0;
        rows.retain(|(_, id)| {
            n += 1;
            n <= OPENAI_MAX || keep.contains(&id.as_str())
        });
    }
    rows.into_iter().map(|(_, id)| id).collect()
}

/// True for OpenAI's text chat models: not its audio, image or search ones, and not the dated
/// snapshots of a model that is listed under its plain name too.
fn is_openai_chat_model(id: &str) -> bool {
    let reasoning = id
        .strip_prefix('o')
        .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    const OTHER: [&str; 9] = [
        "audio",
        "realtime",
        "image",
        "transcribe",
        "tts",
        "search",
        "instruct",
        "deep-research",
        "live",
    ];
    let dated = id
        .split('-')
        .any(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_digit()));
    (id.starts_with("gpt-") || reasoning) && !dated && !OTHER.iter().any(|w| id.contains(w))
}

/// True for xAI's text chat models, dropping image, video, voice, multi-agent, embedding
/// and speech models. Called by `parse` when `provider == "xai"`.
fn is_xai_chat_model(id: &str) -> bool {
    const OTHER: [&str; 8] = [
        "imagine",
        "image",
        "video",
        "voice",
        "multi-agent",
        "embedding",
        "tts",
        "stt",
    ];
    let lower = id.to_ascii_lowercase();
    !OTHER.iter().any(|w| lower.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::credentials::MemoryCredentialStore;

    #[test]
    fn anthropic_models_keep_the_apis_order() {
        let body = br#"{"data":[{"id":"claude-opus-5-6"},{"id":"claude-haiku-5-5"},{"id":"--x"}]}"#;
        assert_eq!(
            parse("anthropic", body, &[]),
            ["claude-opus-5-6", "claude-haiku-5-5"]
        );
        assert!(parse("anthropic", b"oops", &[]).is_empty());
    }

    #[test]
    fn openai_models_are_chat_only_newest_first() {
        let body = br#"{"data":[
            {"id":"gpt-5.2","created":10},{"id":"gpt-6.3","created":30},{"id":"o4-mini","created":5},
            {"id":"gpt-6.3-2026-10-01","created":31},{"id":"gpt-4o-0613","created":31},
            {"id":"gpt-image-2","created":40},{"id":"gpt-realtime","created":40},
            {"id":"text-embedding-3","created":40},{"id":"omni-moderation","created":40}]}"#;
        assert_eq!(
            parse("openai", body, &[]),
            ["gpt-6.3", "gpt-5.2", "o4-mini"]
        );
    }

    #[test]
    fn a_long_openai_list_is_cut_but_keeps_the_built_in_models() {
        let rows: Vec<Value> = (0..20)
            .map(|i| serde_json::json!({"id": format!("gpt-7.{i}"), "created": 100 - i}))
            .chain([serde_json::json!({"id": "o4-mini", "created": 1})])
            .collect();
        let body = serde_json::json!({ "data": rows }).to_string();
        let ids = parse("openai", body.as_bytes(), &["o4-mini", "gone"]);
        assert_eq!(ids.len(), OPENAI_MAX + 1);
        assert_eq!(ids.last().unwrap(), "o4-mini");
    }

    #[test]
    fn xai_models_are_chat_only_newest_first() {
        let body = br#"{"data":[
            {"id":"grok-4.3","created":10},{"id":"grok-4.7","created":40},
            {"id":"grok-4.6","created":30},{"id":"grok-5-beta","created":50},
            {"id":"grok-imagine-image","created":60},{"id":"grok-2-image-1212","created":60},
            {"id":"grok-video-1","created":60},{"id":"grok-voice-1","created":60},
            {"id":"grok-4.20-multi-agent","created":60},{"id":"grok-embedding-1","created":60},
            {"id":"grok-tts-1","created":60},{"id":"grok-stt-1","created":60},
            {"id":"--bad","created":70}]}"#;
        assert_eq!(
            parse("xai", body, &[]),
            ["grok-5-beta", "grok-4.7", "grok-4.6", "grok-4.3"]
        );
    }

    #[test]
    fn no_key_means_no_request() {
        assert_eq!(
            list(&MemoryCredentialStore::default(), "anthropic", &[]),
            None
        );
        assert_eq!(list(&MemoryCredentialStore::default(), "xai", &[]), None);
    }
}
