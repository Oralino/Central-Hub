//! Which models a chat may start as subagents (T-130), and with what access. Built from the
//! same lists the new-chat picker uses (`chats::runs`), so a model the owner can't chat with
//! can't be a subagent either. Read by `list_subagent_models` (Settings) and by the hub agents
//! tools (`hub_list_models`, `hub_start_subagent`).

use serde::Serialize;

use crate::chats::{
    claude_models,
    runs::{self, ChatRuns, Engine, LocalSource},
};
use crate::extensions::roots::Roots;
use crate::providers::Effort;
use crate::providers::antigravity::ModelFamily;
use crate::store::model::{SubagentAccess, SubagentSettings};

/// One model in Settings › Subagents. Mirrors `SubagentModel` in `src/chats/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentModel {
    /// `claude:<alias or full id>`, `agy:<family>`, `codex:<model>`, `local:<source>:<model>`,
    /// `api:anthropic:<model>` or `api:openai:<model>`.
    pub key: String,
    pub label: String,
    pub provider: String,
    pub group: String,
    pub pays_from: String,
    pub paid: bool,
    pub default_access: SubagentAccess,
    /// Why it can't run as a subagent yet; such a model is always treated as off.
    pub unavailable: Option<String>,
}

/// Every model this PC can run, in Settings order (Claude Code, Antigravity, Codex, Local,
/// Paid API). Lists that fail to load (a CLI not installed) are left out.
pub fn catalog(roots: &Roots, chat_runs: &ChatRuns) -> Vec<SubagentModel> {
    let mut out = Vec::new();
    if let Some(exe) = runs::find_claude(&roots.home) {
        claude_models::refresh(&exe);
        out.extend(claude_models());
    }
    if let Ok(families) = runs::agy_models(roots, chat_runs, true) {
        out.extend(families.iter().map(|f| SubagentModel {
            key: format!("agy:{}", f.id),
            label: f.label.clone(),
            provider: "antigravity".into(),
            group: "Antigravity".into(),
            pays_from: "Antigravity quota".into(),
            paid: false,
            default_access: SubagentAccess::Write,
            unavailable: None,
        }));
    }
    if let Ok(families) = runs::codex_models(chat_runs, false) {
        out.extend(families.iter().map(|f| SubagentModel {
            key: format!("codex:{}", f.id),
            label: f.label.clone(),
            provider: "codex".into(),
            group: "Codex".into(),
            pays_from: "Codex sign-in".into(),
            paid: false,
            default_access: SubagentAccess::Write,
            unavailable: None,
        }));
    }
    let sources = runs::current_local_sources(roots, None);
    let (local, paid): (Vec<_>, Vec<_>) = sources
        .iter()
        .partition(|s| !matches!(s.id.as_str(), "anthropic" | "openai"));
    for s in local.into_iter().chain(paid) {
        out.extend(source_models(s));
    }
    out
}

/// The models Claude Code lists (T-131), without `opusplan` (an alias that changes model with
/// the mode).
fn claude_models() -> Vec<SubagentModel> {
    claude_models::offered()
        .into_iter()
        .filter(|m| m.id != "opusplan")
        .map(|m| SubagentModel {
            key: format!("claude:{}", m.id),
            label: m.label,
            provider: "claude".into(),
            group: "Claude Code".into(),
            pays_from: "Claude plan".into(),
            paid: false,
            default_access: SubagentAccess::Write,
            unavailable: None,
        })
        .collect()
}

/// One Local · API source's models. Subagents need tools, so they run on the Claude Code
/// engine; a source that can't (OpenAI API) is listed with the reason.
fn source_models(s: &LocalSource) -> Vec<SubagentModel> {
    let paid = matches!(s.id.as_str(), "anthropic" | "openai");
    let unavailable = (!s.engines.contains(&Engine::ClaudeCode)).then(|| {
        if s.id == "openai" {
            "OpenAI API models can't use tools in the hub yet, so they can't work as subagents."
                .to_string()
        } else {
            s.tools_note
                .clone()
                .unwrap_or_else(|| "This source can't run Claude Code's tools.".into())
        }
    });
    s.models
        .iter()
        .map(|m| SubagentModel {
            key: if paid {
                format!("api:{}:{}", s.id, m.id)
            } else {
                format!("local:{}:{}", s.id, m.id)
            },
            label: m.label.clone(),
            provider: s.id.clone(),
            group: if paid { "Paid API" } else { "Local" }.into(),
            pays_from: s.hint.clone(),
            paid,
            default_access: if paid {
                SubagentAccess::Off
            } else {
                SubagentAccess::Write
            },
            unavailable: unavailable.clone(),
        })
        .collect()
}

/// The access the owner gave `model`: their choice, else its default; always off when it
/// can't run.
pub fn access_for(settings: &SubagentSettings, model: &SubagentModel) -> SubagentAccess {
    if model.unavailable.is_some() {
        return SubagentAccess::Off;
    }
    settings
        .models
        .get(&model.key)
        .copied()
        .unwrap_or(model.default_access)
}

/// The highest level a model offers up to `wanted`, else its lowest; none when nothing is
/// wanted or the model has no levels (its tool's default is used then). Called by
/// `subagents::launch_real`.
pub fn nearest_effort(wanted: Option<Effort>, offered: &[Effort]) -> Option<Effort> {
    let rank = |e: &Effort| Effort::ALL.iter().position(|x| x == e);
    let wanted = rank(&wanted?);
    offered
        .iter()
        .filter(|e| rank(e) <= wanted)
        .max_by_key(|e| rank(e))
        .or_else(|| offered.iter().min_by_key(|e| rank(e)))
        .copied()
}

/// The thinking level a subagent runs an Antigravity family at. The level is part of the
/// model's name there, so one is always picked: medium when none is wanted.
pub fn agy_effort(family: &ModelFamily, wanted: Option<Effort>) -> Option<Effort> {
    nearest_effort(wanted.or(Some(Effort::Medium)), &family.efforts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: &str, engines: Vec<Engine>) -> LocalSource {
        LocalSource {
            id: id.into(),
            label: id.into(),
            hint: "hint".into(),
            models: vec![ModelFamily {
                id: "m1".into(),
                label: "Model 1".into(),
                efforts: vec![],
            }],
            note: None,
            engines,
            tools_note: None,
            model_details: Default::default(),
        }
    }

    #[test]
    fn local_models_default_to_write_and_paid_apis_to_off() {
        let local = source_models(&source("ollama", vec![Engine::ClaudeCode, Engine::Plain]));
        assert_eq!(local[0].key, "local:ollama:m1");
        assert_eq!(local[0].default_access, SubagentAccess::Write);
        assert!(!local[0].paid);
        let api = source_models(&source(
            "anthropic",
            vec![Engine::ClaudeCode, Engine::Plain],
        ));
        assert_eq!(api[0].key, "api:anthropic:m1");
        assert_eq!(api[0].default_access, SubagentAccess::Off);
        assert_eq!(api[0].group, "Paid API");
    }

    #[test]
    fn effort_falls_back_to_what_the_model_offers() {
        use Effort::{High, Low, Max, Medium, Xhigh};
        assert_eq!(nearest_effort(Some(High), &Effort::ALL), Some(High));
        assert_eq!(nearest_effort(Some(High), &[Low, Medium]), Some(Medium));
        assert_eq!(nearest_effort(Some(Low), &[Max, High, Xhigh]), Some(High));
        assert_eq!(nearest_effort(Some(High), &[]), None);
        assert_eq!(nearest_effort(None, &Effort::ALL), None);
        let family = |efforts| ModelFamily {
            id: "f".into(),
            label: "F".into(),
            efforts,
        };
        assert_eq!(
            agy_effort(&family(vec![Low, Medium, High]), None),
            Some(Medium)
        );
        assert_eq!(agy_effort(&family(vec![High]), None), Some(High));
        assert_eq!(agy_effort(&family(vec![]), Some(Low)), None);
    }

    #[test]
    fn a_model_without_tools_is_always_off() {
        let openai = source_models(&source("openai", vec![Engine::Plain]));
        assert!(openai[0].unavailable.is_some());
        let mut settings = SubagentSettings::default();
        settings
            .models
            .insert(openai[0].key.clone(), SubagentAccess::Write);
        assert_eq!(access_for(&settings, &openai[0]), SubagentAccess::Off);
    }

    #[test]
    fn the_owners_choice_wins_over_the_default() {
        let claude = claude_models();
        assert!(claude.iter().all(|m| m.key != "claude:opusplan"));
        let opus = claude.iter().find(|m| m.key == "claude:opus").unwrap();
        let mut settings = SubagentSettings::default();
        assert_eq!(access_for(&settings, opus), SubagentAccess::Write);
        settings
            .models
            .insert("claude:opus".into(), SubagentAccess::Off);
        assert_eq!(access_for(&settings, opus), SubagentAccess::Off);
    }
}
