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
    /// False for an installed local model that isn't loaded or running yet (T-141): the hub
    /// starts it, or asks the owner to, when an agent picks it.
    pub running: bool,
}

/// The local models on disk, listed even when nothing serves them.
#[derive(Debug, Clone, Default)]
pub struct Installed {
    pub strata: Vec<String>,
    pub ollama: Vec<String>,
}

/// One Settings group's list, loaded by itself so a slow tool doesn't hold the others up.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupList {
    pub models: Vec<SubagentModel>,
    /// Why a source in the group has nothing to list ("FreeLLMAPI isn't running").
    pub notes: Vec<String>,
}

/// The groups, in Settings order.
pub const GROUPS: [&str; 5] = ["Claude Code", "Antigravity", "Codex", "Local", "Paid API"];

/// Every model this PC can run, in Settings order (`GROUPS`), the groups read side by side.
/// Lists that fail to load (a CLI not installed) are left out.
pub fn catalog(
    roots: &Roots,
    chat_runs: &ChatRuns,
    installed: &(dyn Fn() -> Installed + Sync),
) -> Vec<SubagentModel> {
    std::thread::scope(|scope| {
        let reads = GROUPS.map(|g| scope.spawn(move || group(roots, chat_runs, g, installed)));
        reads
            .into_iter()
            .flat_map(|r| r.join().map(|l| l.models).unwrap_or_default())
            .collect()
    })
}

/// One group's models. Called by `catalog` and by `list_subagent_models` (Settings).
pub fn group(
    roots: &Roots,
    chat_runs: &ChatRuns,
    group: &str,
    installed: &(dyn Fn() -> Installed + Sync),
) -> GroupList {
    let mut out = GroupList::default();
    let family =
        |key: String, label: &str, provider: &str, group: &str, pays: &str| SubagentModel {
            key,
            label: label.into(),
            provider: provider.into(),
            group: group.into(),
            pays_from: pays.into(),
            paid: false,
            default_access: SubagentAccess::Write,
            unavailable: None,
            running: true,
        };
    match group {
        "Claude Code" => {
            if let Some(exe) = runs::find_claude(&roots.home) {
                claude_models::refresh(&exe);
                out.models = claude_models();
            }
        }
        "Antigravity" => {
            // Any list already read is used: a fresh one takes seconds.
            if let Ok(families) = runs::agy_models(roots, chat_runs, false) {
                out.models = families
                    .iter()
                    .map(|f| {
                        family(
                            format!("agy:{}", f.id),
                            &f.label,
                            "antigravity",
                            group,
                            "Antigravity quota",
                        )
                    })
                    .collect();
            }
        }
        "Codex" => {
            if let Ok(families) = runs::codex_models(chat_runs, false) {
                out.models = families
                    .iter()
                    .map(|f| {
                        family(
                            format!("codex:{}", f.id),
                            &f.label,
                            "codex",
                            group,
                            "Codex sign-in",
                        )
                    })
                    .collect();
            }
        }
        "Local" => {
            // Naming one local source keeps the paid APIs' lists from being fetched.
            let sources = runs::current_local_sources(roots, Some("ollama"));
            let installed = installed();
            for s in sources
                .iter()
                .filter(|s| !matches!(s.id.as_str(), "anthropic" | "openai"))
            {
                let on_disk = match s.id.as_str() {
                    "strata" => installed.strata.as_slice(),
                    "ollama" => installed.ollama.as_slice(),
                    _ => &[],
                };
                let models = local_models(s, on_disk);
                if models.is_empty()
                    && let Some(note) = &s.note
                {
                    out.notes.push(note.clone());
                }
                out.models.extend(models);
            }
        }
        "Paid API" => {
            for s in runs::current_local_sources(roots, None)
                .iter()
                .filter(|s| matches!(s.id.as_str(), "anthropic" | "openai"))
            {
                out.models.extend(source_models(s));
            }
        }
        _ => {}
    }
    out
}

/// A local source's served models, then those on disk that it isn't serving.
fn local_models(s: &LocalSource, on_disk: &[String]) -> Vec<SubagentModel> {
    let mut out = source_models(s);
    let idle: Vec<ModelFamily> = on_disk
        .iter()
        .filter(|id| !s.models.iter().any(|m| &m.id == *id))
        .map(|id| ModelFamily {
            id: id.clone(),
            label: id.clone(),
            efforts: Vec::new(),
        })
        .collect();
    let idle = LocalSource {
        models: idle,
        ..s.clone()
    };
    out.extend(source_models(&idle).into_iter().map(|m| SubagentModel {
        running: false,
        ..m
    }));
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
            running: true,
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
            running: true,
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
    fn installed_models_that_are_not_served_are_listed_as_not_running() {
        let strata = source("strata", vec![Engine::ClaudeCode]);
        let list = local_models(&strata, &["m1".into(), "m2".into()]);
        let got: Vec<_> = list.iter().map(|m| (m.key.as_str(), m.running)).collect();
        assert_eq!(got, [("local:strata:m1", true), ("local:strata:m2", false)]);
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
