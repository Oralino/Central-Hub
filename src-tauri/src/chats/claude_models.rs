//! Claude Code's own model list (T-131), read from the CLI's `initialize` reply: no prompt is
//! sent, so it costs nothing and takes under a second. `runs` uses it for the picker, for
//! checking a picked model and for naming models, so a new Claude model needs no Central
//! release. The list is process-wide because the name helpers are called without app state.

use std::path::Path;
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::providers::Effort;
use crate::providers::antigravity::ModelFamily;
use crate::providers::process::{self, CliCommand};
use crate::tools::{ToolId, gate};

/// How long a list is used before Claude Code is asked again (an update can add models).
const MAX_AGE: Duration = Duration::from_secs(600);
/// How long a failed read is remembered, so a broken CLI doesn't slow every picker open.
const FAILED_AGE: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(15);

/// Aliases every Claude Code accepts, offered until (or if never) the CLI's list is read. Their
/// names carry no version, because only the CLI knows which one an alias runs.
const FALLBACK: [(&str, &str); 4] = [
    ("opus", "Opus"),
    ("sonnet", "Sonnet"),
    ("fable", "Fable"),
    ("haiku", "Haiku"),
];
/// The CLI's own alias (T-089), which its list leaves out: Opus while the permission mode is
/// Plan, Sonnet otherwise.
const OPUS_PLAN: (&str, &str) = ("opusplan", "Opus Plan");

/// One model the CLI lists: what `--model` takes, the full id it runs now, and its name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClaudeModel {
    id: String,
    resolved: String,
    label: String,
    efforts: Vec<Effort>,
}

#[derive(Default)]
struct Cache {
    models: Vec<ClaudeModel>,
    /// When the CLI was last asked, and whether it answered.
    read: Option<(Instant, bool)>,
}

static CACHE: RwLock<Cache> = RwLock::new(Cache {
    models: Vec::new(),
    read: None,
});

fn known() -> Vec<ClaudeModel> {
    CACHE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .models
        .clone()
}

/// The models in the CLI's stream-json output. Skips `default` (it repeats another entry) and
/// the older models the CLI marks `overflow`, which its own menu folds away too.
fn parse(output: &str) -> Vec<ClaudeModel> {
    let Some(list) = output.lines().find_map(|line| {
        let v: Value = serde_json::from_str(line).ok()?;
        (v["type"] == "control_response")
            .then(|| v["response"]["response"]["models"].as_array().cloned())
            .flatten()
    }) else {
        return Vec::new();
    };
    list.iter()
        .filter(|m| m["overflow"] != true)
        .filter_map(|m| {
            let id = m["value"]
                .as_str()
                .filter(|v| *v != "default" && super::runs::valid_model(v))?;
            let resolved = m["resolvedModel"].as_str().unwrap_or(id);
            Some(ClaudeModel {
                id: id.to_string(),
                resolved: resolved.to_string(),
                label: m["displayName"]
                    .as_str()
                    .filter(|l| !l.trim().is_empty())
                    .map_or_else(|| name_from_id(resolved), str::to_string),
                efforts: m["supportedEffortLevels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|l| {
                        Effort::ALL
                            .into_iter()
                            .find(|e| Some(e.word()) == l.as_str())
                    })
                    .collect(),
            })
        })
        .collect()
}

/// Asks the CLI for its list. The owner's settings, hooks and MCP servers are left out, so
/// nothing of theirs runs, and no session file is written.
fn read_from_cli(exe: &Path) -> Vec<ClaudeModel> {
    let args = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--setting-sources=",
        "--strict-mcp-config",
        "--no-session-persistence",
    ];
    let cmd = CliCommand {
        program: exe.to_path_buf(),
        args: args.iter().map(Into::into).collect(),
        cwd: std::env::temp_dir(),
        stdin: b"{\"type\":\"control_request\",\"request_id\":\"models\",\"request\":{\"subtype\":\"initialize\"}}\n".to_vec(),
        env_remove: vec!["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT"],
        env: Vec::new(),
    };
    process::collect(cmd, TIMEOUT, "Claude Code's model list")
        .map(|out| parse(&out))
        .unwrap_or_default()
}

/// Reads the list again when it is missing or old. A failed read keeps the last good list.
/// Called at launch and by `list_models`; a second caller waits for the first one's result.
pub fn refresh(exe: &Path) {
    static READING: Mutex<()> = Mutex::new(());
    let _one = READING.lock().unwrap_or_else(|e| e.into_inner());
    let read = CACHE.read().unwrap_or_else(|e| e.into_inner()).read;
    if read.is_some_and(|(at, ok)| at.elapsed() < if ok { MAX_AGE } else { FAILED_AGE }) {
        return;
    }
    // Being replaced: keep the list there is; `expire` has it read again afterwards.
    if gate::updating(ToolId::Claude) {
        return;
    }
    let models = read_from_cli(exe);
    let mut cache = CACHE.write().unwrap_or_else(|e| e.into_inner());
    cache.read = Some((Instant::now(), !models.is_empty()));
    if !models.is_empty() {
        cache.models = models;
    }
}

/// Has the next `refresh` read the list again. Called after a Claude Code update (T-132).
pub fn expire() {
    CACHE.write().unwrap_or_else(|e| e.into_inner()).read = None;
}

/// The models the picker offers, in the CLI's order. Called by `runs::list_models`.
pub fn offered() -> Vec<ModelFamily> {
    offered_from(&known())
}

fn offered_from(models: &[ClaudeModel]) -> Vec<ModelFamily> {
    let family = |(id, label): (&str, &str)| ModelFamily {
        id: id.to_string(),
        label: label.to_string(),
        efforts: Effort::ALL.to_vec(),
        group: None,
    };
    let mut out: Vec<ModelFamily> = if models.is_empty() {
        FALLBACK.into_iter().map(family).collect()
    } else {
        models
            .iter()
            .map(|m| ModelFamily {
                id: m.id.clone(),
                label: m.label.clone(),
                efforts: m.efforts.clone(),
                group: None,
            })
            .collect()
    };
    out.push(family(OPUS_PLAN));
    out
}

/// True for a model a chat may be started on: an alias, or one the CLI lists. Keeps anything
/// from the UI from being read as a flag. Called by `runs::plan_new` and `validate_switch_target`.
pub fn is_offered(model: &str) -> bool {
    model == OPUS_PLAN.0
        || FALLBACK.iter().any(|(id, _)| *id == model)
        || known().iter().any(|m| m.id == model)
}

/// Display name for a Claude model alias or full id.
pub fn label(model: &str) -> String {
    label_from(&known(), model)
}

fn label_from(models: &[ClaudeModel], model: &str) -> String {
    let model = model.trim();
    if model.is_empty() {
        return "Claude Code".into();
    }
    if let Some(m) = models
        .iter()
        .find(|m| m.id == model)
        .or_else(|| models.iter().find(|m| m.resolved == model))
    {
        return m.label.clone();
    }
    FALLBACK
        .iter()
        .chain([&OPUS_PLAN])
        .find(|(id, _)| *id == model)
        .map_or_else(|| name_from_id(model), |(_, l)| (*l).to_string())
}

/// Maps a session's `message.model` (or an alias) to `(picker id, display name)`: the listed
/// model that runs it, else its family alias. The name always says which model really ran.
pub fn normalize(raw: &str) -> (String, String) {
    normalize_from(&known(), raw)
}

fn normalize_from(models: &[ClaudeModel], raw: &str) -> (String, String) {
    let raw = raw.trim();
    let lower = raw.to_ascii_lowercase();
    let id = if raw == OPUS_PLAN.0 {
        raw.to_string()
    } else if let Some(m) = models
        .iter()
        .find(|m| m.id == raw)
        .or_else(|| models.iter().find(|m| m.resolved == raw))
    {
        m.id.clone()
    } else {
        FALLBACK
            .iter()
            .find(|(alias, _)| lower.contains(alias))
            .map_or_else(|| raw.to_string(), |(alias, _)| (*alias).to_string())
    };
    (id, label_from(models, raw))
}

/// "claude-opus-5-6" is "Opus 5.6"; a release date at the end is dropped. An id that isn't
/// `claude-<family>-<version>` is returned as it is.
fn name_from_id(id: &str) -> String {
    let lower = id.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("claude-") else {
        return id.to_string();
    };
    let is_version = |p: &&str| p.len() <= 2 && p.bytes().all(|b| b.is_ascii_digit());
    let mut parts = rest.split('-');
    let family = parts.next().unwrap_or_default();
    if family.is_empty() || !family.bytes().all(|b| b.is_ascii_alphabetic()) {
        return id.to_string();
    }
    let version: Vec<&str> = parts.take_while(is_version).collect();
    let name = format!("{}{}", family[..1].to_ascii_uppercase(), &family[1..]);
    if version.is_empty() {
        format!("Claude {name}")
    } else {
        format!("{name} {}", version.join("."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trimmed from Claude Code 2.1.354's real reply, after a hook line as it prints them.
    const REPLY: &str = r#"{"type":"system","subtype":"hook_started"}
{"type":"control_response","response":{"subtype":"success","request_id":"models","response":{"models":[
{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)"},
{"value":"opus","resolvedModel":"claude-opus-5-6","displayName":"Opus 5.6","supportedEffortLevels":["low","medium","high","xhigh","max"]},
{"value":"claude-opus-5-5","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5","supportedEffortLevels":["low","high","future"]},
{"value":"--evil","resolvedModel":"x","displayName":"Evil"},
{"value":"haiku","resolvedModel":"claude-haiku-5-5"},
{"value":"claude-opus-4-8","resolvedModel":"claude-opus-4-8","displayName":"Opus 4.8","overflow":true}]}}}"#;

    fn models() -> Vec<ClaudeModel> {
        // The CLI prints the reply on one line.
        let (hook, reply) = REPLY.split_once('\n').unwrap();
        parse(&format!("{hook}\n{}", reply.replace('\n', "")))
    }

    #[test]
    fn the_picker_lists_what_the_cli_reports() {
        let f = offered_from(&models());
        let rows: Vec<(&str, &str)> = f.iter().map(|m| (&*m.id, &*m.label)).collect();
        assert_eq!(
            rows,
            [
                ("opus", "Opus 5.6"),
                ("claude-opus-5-5", "Opus 5.5"),
                ("haiku", "Haiku 5.5"),
                ("opusplan", "Opus Plan"),
            ]
        );
        assert_eq!(f[1].efforts, [Effort::Low, Effort::High]);
        assert!(f[2].efforts.is_empty());
    }

    #[test]
    fn without_a_list_the_aliases_are_offered_without_a_version() {
        assert!(parse("not json\n{}").is_empty());
        let f = offered_from(&[]);
        assert_eq!(f[0].id, "opus");
        assert_eq!(f[0].label, "Opus");
        assert_eq!(f.last().unwrap().id, "opusplan");
    }

    #[test]
    fn a_session_model_maps_to_its_row_and_its_real_name() {
        let m = models();
        let n = |raw: &str| normalize_from(&m, raw);
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(n("claude-opus-5-6"), pair("opus", "Opus 5.6"));
        assert_eq!(n("claude-opus-5-5"), pair("claude-opus-5-5", "Opus 5.5"));
        assert_eq!(n("opus"), pair("opus", "Opus 5.6"));
        assert_eq!(n("opusplan"), pair("opusplan", "Opus Plan"));
        // Not listed: the family alias, but still the name of the model that ran.
        assert_eq!(n("claude-opus-4-8"), pair("opus", "Opus 4.8"));
        assert_eq!(
            normalize_from(&[], "claude-sonnet-6"),
            pair("sonnet", "Sonnet 6")
        );
    }

    #[test]
    fn names_come_from_the_id() {
        assert_eq!(name_from_id("claude-opus-5-6"), "Opus 5.6");
        assert_eq!(name_from_id("claude-haiku-4-5-20251001"), "Haiku 4.5");
        assert_eq!(name_from_id("claude-fable-next"), "Claude Fable");
        assert_eq!(name_from_id("claude-3-opus"), "claude-3-opus");
        assert_eq!(name_from_id("qwen3:8b"), "qwen3:8b");
        assert_eq!(label_from(&[], ""), "Claude Code");
    }
}
