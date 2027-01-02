//! Grok Build, xAI's CLI (T-230): finding out whether it is signed in, which models it offers,
//! and signing in. Chats and workers run it through `grok_acp`.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::Effort;
use super::antigravity::ModelFamily;
use super::process::{self, CliCommand, Limits, LineParser};
use super::{ProviderEvent, grok_acp, shorten};
use crate::extensions::roots::Roots;

/// How long the owner has to finish signing in in the browser.
const SIGN_IN_WAIT: Duration = Duration::from_secs(10 * 60);

/// Whether the owner signed in to Grok itself (`grok login` writes `auth.json`). Called for the
/// provider status, and to decide whether a run needs the saved xAI key.
pub fn signed_in(roots: &Roots) -> bool {
    roots.grok_dir().join("auth.json").is_file()
}

/// Who pays for a Grok run now: the owner's plan when signed in, else the saved key.
pub fn billing() -> crate::usage::BillingKind {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    if home.is_some_and(|h| signed_in(&Roots::new(h))) {
        crate::usage::BillingKind::Plan
    } else {
        crate::usage::BillingKind::ApiBilled
    }
}

/// The saved xAI API key for a run on a PC that isn't signed in to Grok; None when it is. It goes
/// only into that run's environment. Called by everything that starts Grok.
pub fn key_for_run(
    roots: &Roots,
    store: &dyn super::credentials::CredentialStore,
) -> Result<Option<super::credentials::SecretString>, String> {
    if signed_in(roots) {
        return Ok(None);
    }
    super::credentials::load_provider_key(store, "xai")?
        .map(Some)
        .ok_or_else(|| {
            "Grok isn't signed in. Sign in, or add a Grok API key, in Settings > Providers.".into()
        })
}

/// One run of Grok: what to open and how.
pub struct Start<'a> {
    pub open: grok_acp::Open,
    pub cwd: PathBuf,
    /// None keeps the conversation's own model.
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub access: grok_acp::Access,
    pub prompt: &'a str,
}

/// Builds the process and its parser for one reply, signed in with the owner's Grok sign-in or the
/// saved key. The one way the hub starts Grok: called by `chats::runs`, `subagents::launch_real`
/// and the build-job launcher.
pub fn run(
    roots: &Roots,
    store: &dyn super::credentials::CredentialStore,
    start: Start,
) -> Result<(CliCommand, LineParser), String> {
    let exe = roots.grok_exe();
    if !exe.is_file() {
        return Err("Grok isn't installed. Install it in Settings > Providers.".into());
    }
    let key = key_for_run(roots, store)?;
    let mut parser = grok_acp::Parser::new(
        start.open,
        &start.cwd,
        start.model,
        start.effort,
        start.access,
        start.prompt,
        key.is_some(),
    );
    let cmd = grok_acp::command(exe, start.cwd, start.access, key.as_ref());
    Ok((cmd, Box::new(move |l: &str| parser.line(l))))
}

/// Runs `grok models` and adds each model's thinking levels from the list Grok keeps beside it.
/// Called by `chats::runs::grok_models`, which caches the result.
pub fn list_models(
    roots: &Roots,
    store: &dyn super::credentials::CredentialStore,
) -> Result<Vec<ModelFamily>, String> {
    let exe = roots.grok_exe();
    if !exe.is_file() {
        return Err("Grok isn't installed.".into());
    }
    let env = key_for_run(roots, store)?
        .map(|k| vec![(grok_acp::KEY_ENV.to_string(), k.expose().to_string())])
        .unwrap_or_default();
    let cmd = CliCommand {
        program: exe,
        args: vec!["--no-auto-update".into(), "models".into()],
        cwd: std::env::temp_dir(),
        stdin: Vec::new(),
        env_remove: Vec::new(),
        env,
    };
    let out = process::collect(cmd, Duration::from_secs(30), "grok models")
        .map_err(|e| format!("Grok couldn't list its models: {}", shorten(&e, 200)))?;
    let cache = std::fs::read(
        roots
            .grok_dir()
            .join("agent-host")
            .join("models_cache.json"),
    )
    .ok()
    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    .unwrap_or_default();
    let models = parse_models(&out, &cache);
    if models.is_empty() {
        return Err("Grok didn't list any models. Check that you're signed in to it.".into());
    }
    Ok(models)
}

/// The `  * grok-4.7 (default)` lines of `grok models`, named and given their thinking levels
/// from `cache` (Grok's `models_cache.json`). The cache isn't documented, so a model it doesn't
/// describe is still offered, named from its id and without levels. A model with a single level
/// (as on the free plan) offers no choice, so it lists none.
fn parse_models(out: &str, cache: &Value) -> Vec<ModelFamily> {
    let known: Vec<&Value> = cache["models"]
        .as_object()
        .map(|m| m.values().collect())
        .unwrap_or_default();
    out.lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let id = l
                .strip_prefix("* ")
                .or_else(|| l.strip_prefix("- "))?
                .split_whitespace()
                .next()?;
            if !crate::chats::runs::valid_model(id) {
                return None;
            }
            let info = known.iter().find(|m| m["name"] == id);
            let label = info
                .and_then(|m| m["clientDisplayName"].as_str())
                .filter(|s| !s.trim().is_empty())
                .map_or_else(|| label_of(id), |s| shorten(s, 60));
            let efforts: Vec<Effort> = info
                .and_then(|m| m["parameterDefinitions"].as_array())
                .and_then(|p| p.iter().find(|d| d["id"] == "reasoning_effort"))
                .and_then(|d| d["parameterType"]["enumParameter"]["values"].as_array())
                .map(|values| {
                    Effort::ALL
                        .into_iter()
                        .filter(|e| values.iter().any(|v| v["value"] == e.word()))
                        .collect()
                })
                .unwrap_or_default();
            Some(ModelFamily {
                id: id.to_string(),
                label,
                efforts: if efforts.len() > 1 {
                    efforts
                } else {
                    Vec::new()
                },
            })
        })
        .collect()
}

/// "Grok 4.7 Fast" for `grok-4.7-fast`. Also names a model a saved chat used.
pub fn label_of(id: &str) -> String {
    id.split('-')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Signs in to Grok in the owner's browser (`grok login`) and waits for it. Called by the
/// Settings row's "Sign in"; nothing the CLI prints is shown, as it can hold a sign-in link.
#[tauri::command]
pub fn grok_sign_in(chats: tauri::State<'_, crate::chats::ChatsState>) -> Result<(), String> {
    let roots = &chats.roots;
    let exe = roots.grok_exe();
    if !exe.is_file() {
        return Err("Grok isn't installed.".into());
    }
    let cmd = CliCommand {
        program: exe,
        args: vec!["--no-auto-update".into(), "login".into()],
        cwd: roots.home.clone(),
        stdin: Vec::new(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    let limits = Limits {
        idle: SIGN_IN_WAIT,
        ..Limits::default()
    };
    let task = process::start(cmd, Box::new(|_: &str| Vec::new()), limits)
        .map_err(|e| format!("Couldn't start Grok: {e}."))?;
    // The run has no reply to end with, so how it ended says nothing: the sign-in file does.
    for event in task.events.iter() {
        if matches!(
            event,
            ProviderEvent::Failed { .. } | ProviderEvent::Done { .. }
        ) {
            break;
        }
    }
    if signed_in(roots) {
        Ok(())
    } else {
        Err("The sign-in wasn't finished. Try again, and allow access in the browser.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// As `grok models` 2.0.31 printed it on the free plan (probe, 2027-01-01), with a second model.
    const LIST: &str = "You are logged in with cursor.com.\n\nDefault model: grok-4.7\n\nAvailable models:\n  * grok-4.7 (default)\n  - grok-4.6-fast\n";

    fn levels(name: &str, values: &[&str]) -> Value {
        let values: Vec<Value> = values.iter().map(|v| json!({ "value": v })).collect();
        json!({ "name": name, "clientDisplayName": "Grok 4.7", "parameterDefinitions": [
            { "id": "context" },
            { "id": "reasoning_effort", "parameterType": { "enumParameter": { "values": values } } },
        ] })
    }

    #[test]
    fn models_are_named_and_get_their_levels_from_groks_own_list() {
        let cache = json!({ "models": { "0000": levels("grok-4.7", &["low", "high", "xhigh"]) } });
        let m = parse_models(LIST, &cache);
        assert_eq!(m.len(), 2);
        assert_eq!(
            (m[0].id.as_str(), m[0].label.as_str()),
            ("grok-4.7", "Grok 4.7")
        );
        assert_eq!(m[0].efforts, [Effort::Low, Effort::High, Effort::Xhigh]);
        assert_eq!(m[1].label, "Grok 4.6 Fast");
        assert!(m[1].efforts.is_empty());
    }

    #[test]
    fn a_single_level_is_no_choice_and_a_missing_list_is_no_problem() {
        let one = json!({ "models": { "0": levels("grok-4.7", &["medium"]) } });
        assert!(parse_models(LIST, &one)[0].efforts.is_empty());
        assert_eq!(parse_models(LIST, &Value::Null).len(), 2);
        assert!(parse_models("You are not logged in.\n", &Value::Null).is_empty());
        // Nothing that could be read as a flag.
        assert!(parse_models("  * --yolo\n", &Value::Null).is_empty());
    }
}
