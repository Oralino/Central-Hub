//! Pointing one Claude Code child at a model service (T-012, shared since T-034). Build-job
//! workers (`orchestrator::launchers`) and hub chats on Local · API models (`chats::runs`)
//! both call `apply`, so a child is configured the same way everywhere.
//!
//! Hard rules: the variables go only into that child's environment, never into the owner's
//! Claude Code settings or any file; keys come from Credential Manager and are never logged.

use super::credentials::{CredentialStore, load_provider_key};
use super::process::CliCommand;
use super::strata::{self, StrataHarness};
use super::{freellm, ollama_relay};

/// Which model service a Claude Code child talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// Claude Code's own sign-in (the owner's subscription).
    Anthropic,
    /// The Anthropic API with the key saved in Credential Manager (billed per token).
    AnthropicApi,
    Ollama,
    FreeLlm,
    Strata,
    /// Central's own API router (T-193), through its local relay.
    Router,
}

impl Backend {
    /// The Local · API source id (`chats::runs::LocalSource::id`) for this backend.
    pub fn from_source(id: &str) -> Option<Backend> {
        match id {
            "anthropic" => Some(Backend::AnthropicApi),
            "ollama" => Some(Backend::Ollama),
            "freellm" => Some(Backend::FreeLlm),
            "strata" => Some(Backend::Strata),
            crate::routing::SOURCE => Some(Backend::Router),
            _ => None,
        }
    }
}

/// Variables a Claude Code child must not inherit when it talks to anything but the
/// owner's own sign-in: a key in the hub's environment must never reach a local gateway.
const INHERITED: [&str; 3] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
];

/// Claude Code's model slots: its side requests (titles, summaries, the small/fast model)
/// would otherwise ask a local server for Claude models it doesn't have.
const MODEL_SLOTS: [&str; 5] = [
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
];

/// Sets `cmd`'s environment for `backend`. `model` is the model the child runs: for Ollama,
/// FreeLLMAPI and the API router every model slot is pinned to it. Strata's slots come from
/// `strata connect`. Fails, before anything starts, when a needed key or Strata is missing.
pub fn apply(
    cmd: &mut CliCommand,
    backend: Backend,
    store: &dyn CredentialStore,
    model: Option<&str>,
) -> Result<(), String> {
    if backend != Backend::Anthropic {
        cmd.env_remove.extend(INHERITED);
    }
    let mut env = match backend {
        Backend::Anthropic => Vec::new(),
        Backend::AnthropicApi => {
            let key = load_provider_key(store, "anthropic")?.ok_or_else(|| {
                "No Anthropic API key is saved. Add one in Settings > Providers.".to_string()
            })?;
            vec![("ANTHROPIC_API_KEY".into(), key.expose().to_string())]
        }
        Backend::Ollama => {
            // Claude Code talks to the hub's shaping relay (T-040), which reshapes each request
            // for Ollama's chat templates and forwards it; the token is this child's own.
            let (relay, token) = ollama_relay::endpoint()?;
            // Marked as Ollama's own launcher does (`ollama launch claude`): the host manages the
            // provider, and the base URL is the session's Ollama host. Without both, an
            // Ollama-routing Claude Code mod treats the requests as its own and blocks them or
            // swaps the model (seen in T-034 and T-040). For this child the relay is its Ollama.
            vec![
                ("ANTHROPIC_BASE_URL".into(), relay.clone()),
                ("ANTHROPIC_AUTH_TOKEN".into(), token),
                ("CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST".into(), "1".into()),
                ("OLLAMA_HOST".into(), relay),
            ]
        }
        Backend::FreeLlm => {
            freellm::check_enabled()?;
            freellm::harness_a_env_from_store(None, store)?
        }
        Backend::Router => {
            // The relay's own token, revoked when the child exits (`process::start`). With it
            // set, the child never falls back to the owner's Claude sign-in, and it gets no
            // provider key.
            let (relay, token) = crate::routing::endpoint()?;
            vec![
                ("ANTHROPIC_BASE_URL".into(), relay),
                ("ANTHROPIC_AUTH_TOKEN".into(), token),
            ]
        }
        Backend::Strata => {
            let bin = strata::find_strata()
                .ok_or_else(|| "Strata (strata.exe) was not found.".to_string())?;
            strata::read_connect(
                &bin,
                StrataHarness::ClaudeCode,
                std::time::Duration::from_secs(15),
            )?
            .env
        }
    };
    // Claude Code sends its own default effort, which local chat templates can reject: a
    // qwen template accepts only xhigh/medium/low and failed with a 500 (T-034). Medium is
    // the level the common templates share.
    if backend == Backend::Ollama && !cmd.args.iter().any(|a| a == "--effort") {
        cmd.args.extend(["--effort".into(), "medium".into()]);
    }
    if let (Backend::Ollama | Backend::FreeLlm | Backend::Router, Some(m)) =
        (backend, model.map(str::trim).filter(|m| !m.is_empty()))
    {
        env.extend(MODEL_SLOTS.iter().map(|k| (k.to_string(), m.to_string())));
        env.push((
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC".into(),
            "1".into(),
        ));
    }
    ask_with_block_when_simple(cmd, &env);
    cmd.env = env;
    Ok(())
}

/// Simple mode (`CLAUDE_CODE_SIMPLE=1`) leaves out AskUserQuestion, so a hub chat's appended
/// prompt also gets the question-block rule and the owner still gets a question card (T-121).
/// Commands without `--append-system-prompt` (build-job workers) are left alone.
fn ask_with_block_when_simple(cmd: &mut CliCommand, env: &[(String, String)]) {
    if env
        .iter()
        .any(|(k, v)| k == "CLAUDE_CODE_SIMPLE" && v == "1")
        && let Some(i) = cmd.args.iter().position(|a| a == "--append-system-prompt")
        && let Some(prompt) = cmd.args.get(i + 1).and_then(|a| a.to_str())
    {
        let ask = super::chat_guide::claude_code_simple_ask();
        cmd.args[i + 1] = format!("{prompt} {ask}").into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::credentials::{MemoryCredentialStore, TARGET_PREFIX};
    use std::path::PathBuf;

    #[allow(non_snake_case)]
    fn Keys(keys: Vec<(&str, &str)>) -> MemoryCredentialStore {
        let store = MemoryCredentialStore::new();
        for (provider, key) in keys {
            store
                .save(&format!("{TARGET_PREFIX}{provider}"), key)
                .unwrap();
        }
        store
    }

    fn cmd() -> CliCommand {
        crate::providers::claude_cli::new_command(
            PathBuf::from("claude.exe"),
            PathBuf::from("C:\\"),
            "hi",
            Default::default(),
            "m",
            None,
        )
    }
    fn get<'a>(c: &'a CliCommand, k: &str) -> Option<&'a str> {
        c.env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }

    #[test]
    fn simple_mode_chats_ask_with_a_question_block() {
        let simple = vec![("CLAUDE_CODE_SIMPLE".to_string(), "1".to_string())];
        let mut chat = cmd();
        chat.args
            .extend(["--append-system-prompt".into(), "guide".into()]);
        ask_with_block_when_simple(&mut chat, &simple);
        let at = chat
            .args
            .iter()
            .position(|a| a == "--append-system-prompt")
            .unwrap();
        let prompt = chat.args[at + 1].to_string_lossy().into_owned();
        assert!(prompt.starts_with("guide ") && prompt.contains("language is `question`"));
        // Not simple, or no chat prompt (a worker): unchanged.
        let mut full = cmd();
        full.args
            .extend(["--append-system-prompt".into(), "guide".into()]);
        ask_with_block_when_simple(&mut full, &[]);
        assert_eq!(full.args.last().unwrap(), "guide");
        let mut worker = cmd();
        let before = worker.args.clone();
        ask_with_block_when_simple(&mut worker, &simple);
        assert_eq!(worker.args, before);
    }

    #[test]
    fn plan_keeps_the_owners_environment() {
        let mut c = cmd();
        apply(&mut c, Backend::Anthropic, &Keys(vec![]), Some("opus")).unwrap();
        assert!(c.env.is_empty());
        assert!(!c.env_remove.contains(&"ANTHROPIC_API_KEY"));
    }

    #[test]
    fn ollama_strips_inherited_keys_and_pins_every_model_slot() {
        let mut c = cmd();
        apply(&mut c, Backend::Ollama, &Keys(vec![]), Some("qwen:latest")).unwrap();
        for k in INHERITED {
            assert!(c.env_remove.contains(&k), "{k}");
        }
        // Through the shaping relay (T-040), with a token of its own; Ollama stays OLLAMA_HOST.
        let base = get(&c, "ANTHROPIC_BASE_URL").unwrap();
        assert!(base.starts_with("http://127.0.0.1:"), "{base}");
        assert!(!base.contains("11434"), "{base}");
        assert_eq!(get(&c, "ANTHROPIC_AUTH_TOKEN").map(str::len), Some(64));
        // The launcher marker: host-managed, and OLLAMA_HOST is the same address as the base.
        assert_eq!(get(&c, "CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST"), Some("1"));
        assert_eq!(get(&c, "OLLAMA_HOST"), Some(base));
        assert!(
            c.args
                .windows(2)
                .any(|w| w[0] == "--effort" && w[1] == "medium")
        );
        for k in MODEL_SLOTS {
            assert_eq!(get(&c, k), Some("qwen:latest"), "{k}");
        }
        let token = get(&c, "ANTHROPIC_AUTH_TOKEN").unwrap().to_string();
        assert!(
            c.args.iter().all(|a| !a.to_string_lossy().contains(&token)),
            "no secret in args"
        );
    }

    #[test]
    fn api_key_goes_only_into_the_child_env_and_a_missing_key_fails() {
        let mut c = cmd();
        let keys = Keys(vec![("anthropic", "sk-test-123")]);
        apply(
            &mut c,
            Backend::AnthropicApi,
            &keys,
            Some("claude-opus-5-5"),
        )
        .unwrap();
        assert_eq!(get(&c, "ANTHROPIC_API_KEY"), Some("sk-test-123"));
        assert!(
            c.args
                .iter()
                .all(|a| !a.to_string_lossy().contains("sk-test"))
        );
        assert!(get(&c, "ANTHROPIC_SMALL_FAST_MODEL").is_none());
        let err = apply(&mut cmd(), Backend::AnthropicApi, &Keys(vec![]), None).unwrap_err();
        assert!(err.contains("No Anthropic API key"));
    }

    #[test]
    fn the_router_gets_the_relay_a_token_of_its_own_and_every_model_slot() {
        crate::routing::init_for_test();
        let mut c = cmd();
        apply(&mut c, Backend::Router, &Keys(vec![]), Some("groq/llama")).unwrap();
        for k in INHERITED {
            assert!(c.env_remove.contains(&k), "{k}");
        }
        let base = get(&c, "ANTHROPIC_BASE_URL").unwrap();
        assert!(base.starts_with("http://127.0.0.1:"), "{base}");
        assert_eq!(get(&c, "ANTHROPIC_AUTH_TOKEN").map(str::len), Some(64));
        for k in MODEL_SLOTS {
            assert_eq!(get(&c, k), Some("groq/llama"), "{k}");
        }
        // The process's end revokes the token.
        let token = get(&c, "ANTHROPIC_AUTH_TOKEN").unwrap().to_string();
        let lease = crate::routing::lease_for_env(&c.env).expect("the relay's token");
        drop(lease);
        assert!(crate::routing::lease_for_env(&c.env).is_none(), "{token}");
    }

    #[test]
    fn sources_map_to_backends() {
        assert_eq!(Backend::from_source("router"), Some(Backend::Router));
        assert_eq!(Backend::from_source("ollama"), Some(Backend::Ollama));
        assert_eq!(
            Backend::from_source("anthropic"),
            Some(Backend::AnthropicApi)
        );
        assert_eq!(Backend::from_source("openai"), None);
    }
}
