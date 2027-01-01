//! Who a chat may hand work to (T-144): the members of its team, a roster preset. Pure matching
//! between a member (provider and model) and the models this PC can run (`catalog.rs`), plus what
//! is remembered per chat: its team, tokens the owner added, and handoffs waiting for the owner's
//! choice (`chat-teams.json`). Used by `subagents::mod` and the Roster's `check_team`.

use std::collections::VecDeque;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::catalog::SubagentModel;
use crate::store::model::{AgentSpec, ProviderKind, RoleKind, RosterPreset};

/// The team id a chat carries when the owner picked "No team".
pub const NO_TEAM: &str = "none";
/// Share of the budget at which members stop taking work and write a handoff; the rest is for that.
const WRAP_UP_PCT: u64 = 90;
/// What "Add 500k and continue" adds to one chat's budget.
pub const EXTRA_TOKENS: u64 = 500_000;
/// Chats remembered in `chat-teams.json` (newest).
const MAX_CHATS: usize = 2000;

/// The tokens after which members wrap up, for a chat with `limit` tokens in all.
pub fn wrap_up_at(limit: u64) -> u64 {
    limit / 100 * WRAP_UP_PCT
}

/// The tokens a team may still use after its members were asked to wrap up: a tenth of the budget,
/// and at least what a step or two of one of them takes.
pub fn handoff_room(limit: u64) -> u64 {
    (limit / 10).max(10_000)
}

/// The members a chat may use: every worker switched on for chats. The lead is for build jobs.
pub fn chat_members(team: &RosterPreset) -> Vec<&AgentSpec> {
    team.agents
        .iter()
        .filter(|a| !a.is_lead() && a.in_chats())
        .collect()
}

/// The chat member an agent asked for, by id or by name (models mix the two up).
pub fn find_member<'a>(team: &'a RosterPreset, wanted: &str) -> Option<&'a AgentSpec> {
    let wanted = wanted.trim();
    let members = chat_members(team);
    members
        .iter()
        .find(|a| a.id == wanted)
        .or_else(|| {
            members
                .iter()
                .find(|a| a.role.trim().eq_ignore_ascii_case(wanted))
        })
        .copied()
}

/// "writer", "reviewer" or "qa": what the member is told it is, and what decides its access.
pub fn role_of(member: &AgentSpec) -> &'static str {
    match RoleKind::resolve(member.role_kind, &member.role) {
        RoleKind::Writer => "writer",
        RoleKind::Reviewer => "reviewer",
        RoleKind::Qa => "qa",
    }
}

fn provider_label(p: ProviderKind) -> &'static str {
    match p {
        ProviderKind::ClaudeCode => "Claude Code",
        ProviderKind::AnthropicApi => "The Anthropic API",
        ProviderKind::OpenAi => "The OpenAI API",
        ProviderKind::Codex => "Codex",
        ProviderKind::Grok => "Grok",
        ProviderKind::GrokApi => "The Grok API",
        ProviderKind::Ollama => "Ollama",
        ProviderKind::Strata => "Strata",
        ProviderKind::Antigravity => "Antigravity",
        ProviderKind::FreeLlmApi => "Central API",
    }
}

/// The catalog's key prefix and group for a provider's models.
fn catalog_place(p: ProviderKind) -> (&'static str, &'static str) {
    match p {
        ProviderKind::ClaudeCode => ("claude:", "Claude Code"),
        ProviderKind::Antigravity => ("agy:", "Antigravity"),
        ProviderKind::Codex => ("codex:", "Codex"),
        ProviderKind::Grok => ("grok:", "Grok"),
        ProviderKind::GrokApi => ("api:xai:", "Paid API"),
        ProviderKind::Ollama => ("local:ollama:", "Local"),
        ProviderKind::Strata => ("local:strata:", "Local"),
        ProviderKind::FreeLlmApi => ("local:freellm:", "Local"),
        ProviderKind::AnthropicApi => ("api:anthropic:", "Paid API"),
        ProviderKind::OpenAi => ("api:openai:", "Paid API"),
    }
}

/// The catalog groups a team's members need, so a check doesn't ask every tool for its models.
pub fn groups_of(team: &RosterPreset) -> Vec<&'static str> {
    let mut groups: Vec<_> = team
        .agents
        .iter()
        .map(|a| catalog_place(a.provider).1)
        .collect();
    groups.sort_unstable();
    groups.dedup();
    groups
}

/// Why a member can't run in a chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// Its tool works but doesn't have this model.
    NotListed(String),
    /// Its tool has no models to offer, or can't run a chat's subagents.
    Unavailable(String),
}

impl Missing {
    pub fn reason(&self) -> &str {
        match self {
            Missing::NotListed(r) | Missing::Unavailable(r) => r,
        }
    }
}

/// The model a member runs on, from `catalog`. Ollama's names may leave out ":latest", and Claude
/// Code takes any full `claude-...` id, listed or not.
pub fn find_model(member: &AgentSpec, catalog: &[SubagentModel]) -> Result<SubagentModel, Missing> {
    let (prefix, _) = catalog_place(member.provider);
    let label = provider_label(member.provider);
    let key = format!("{prefix}{}", member.model);
    let latest = format!("{key}:latest");
    let found = catalog.iter().find(|m| m.key == key).or_else(|| {
        (member.provider == ProviderKind::Ollama)
            .then(|| catalog.iter().find(|m| m.key == latest))
            .flatten()
    });
    if let Some(m) = found {
        return match &m.unavailable {
            Some(why) => Err(Missing::Unavailable(why.clone())),
            None => Ok(m.clone()),
        };
    }
    let Some(sibling) = catalog.iter().find(|m| m.key.starts_with(prefix)) else {
        return Err(Missing::Unavailable(format!(
            "{label} isn't set up, or its model list couldn't be read."
        )));
    };
    if member.provider == ProviderKind::ClaudeCode && member.model.starts_with("claude-") {
        return Ok(SubagentModel {
            key,
            label: member.model.clone(),
            ..sibling.clone()
        });
    }
    Err(Missing::NotListed(format!(
        "{label} doesn't list \"{}\".",
        member.model
    )))
}

/// Work a member left when the budget ran out, until the owner says how to go on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    /// Its subagent id, for `continue_from`.
    pub id: String,
    pub member: String,
    /// The roster id to start again.
    pub member_id: String,
    pub handoff: String,
    /// False for one that was still waiting for its turn.
    pub started: bool,
}

/// What Central remembers about one chat's team.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatTeam {
    /// A roster id or `NO_TEAM`; `None` follows the default team (chats from before T-144).
    pub team: Option<String>,
    /// Tokens the owner added to this chat's budget.
    pub extra: u64,
    pub pending: Vec<Pending>,
}

/// Every chat's `ChatTeam` by session id, oldest first.
pub type ChatTeams = VecDeque<(String, ChatTeam)>;

/// The entry of `chat_id`, made when it is new; dropping the oldest above `MAX_CHATS`.
pub fn entry<'a>(teams: &'a mut ChatTeams, chat_id: &str) -> &'a mut ChatTeam {
    let at = teams
        .iter()
        .position(|(id, _)| id == chat_id)
        .unwrap_or_else(|| {
            if teams.len() >= MAX_CHATS {
                teams.pop_front();
            }
            teams.push_back((chat_id.to_string(), ChatTeam::default()));
            teams.len() - 1
        });
    &mut teams[at].1
}

/// The entries of one conversation's sessions.
pub fn of<'a>(teams: &'a ChatTeams, ids: &'a [String]) -> impl Iterator<Item = &'a ChatTeam> {
    teams
        .iter()
        .filter(|(id, _)| ids.contains(id))
        .map(|(_, t)| t)
}

pub fn load(dir: &Path) -> ChatTeams {
    crate::store::io::load_or_default(&dir.join("chat-teams.json"))
}

pub fn save(dir: &Path, teams: &ChatTeams) {
    let saved = serde_json::to_vec(teams)
        .map_err(|e| e.to_string())
        .and_then(|bytes| {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            crate::store::io::write_atomic_verified(&dir.join("chat-teams.json"), &bytes)
        });
    if let Err(e) = saved {
        eprintln!("central-hub: couldn't save which team a chat uses ({e})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::HarnessKind;

    fn member(id: &str, provider: ProviderKind, model: &str) -> AgentSpec {
        AgentSpec {
            id: id.into(),
            role: format!("The {id}"),
            role_kind: None,
            provider,
            model: model.into(),
            effort: None,
            harness: HarnessKind::Native,
            count: 1,
            use_in_chats: None,
        }
    }

    fn listed(key: &str) -> SubagentModel {
        SubagentModel {
            key: key.into(),
            label: key.into(),
            provider: "p".into(),
            group: "g".into(),
            pays_from: "plan".into(),
            unavailable: None,
            running: true,
        }
    }

    fn team(agents: Vec<AgentSpec>) -> RosterPreset {
        RosterPreset {
            id: "t".into(),
            name: "T".into(),
            agents,
            built_in: false,
        }
    }

    #[test]
    fn chats_get_every_switched_on_worker_but_never_the_lead() {
        let mut off = member("off", ProviderKind::Codex, "x");
        off.use_in_chats = Some(false);
        let mut allowed = member("paid-ok", ProviderKind::AnthropicApi, "x");
        allowed.use_in_chats = Some(true);
        let t = team(vec![
            member("orchestrator", ProviderKind::Antigravity, "x"),
            member("coder", ProviderKind::ClaudeCode, "sonnet"),
            member("paid", ProviderKind::AnthropicApi, "x"),
            member("paid-too", ProviderKind::OpenAi, "x"),
            member("paid-grok", ProviderKind::GrokApi, "x"),
            off,
            allowed,
        ]);
        let ids: Vec<_> = chat_members(&t).iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["coder", "paid-ok"]);
        assert_eq!(find_member(&t, "coder").unwrap().id, "coder");
        assert_eq!(find_member(&t, " the CODER ").unwrap().id, "coder");
        for refused in ["orchestrator", "paid", "paid-grok", "off", "sonnet"] {
            assert!(find_member(&t, refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn a_members_model_is_found_or_the_reason_given() {
        let catalog = [
            listed("claude:sonnet"),
            listed("local:ollama:llama3:latest"),
            listed("codex:gpt-6-luna"),
            SubagentModel {
                unavailable: Some("no tools".into()),
                ..listed("api:openai:gpt")
            },
            SubagentModel {
                unavailable: Some("no grok tools".into()),
                ..listed("api:xai:grok-4.7")
            },
        ];
        let key = |p, m: &str| find_model(&member("a", p, m), &catalog).map(|m| m.key);
        assert_eq!(
            key(ProviderKind::ClaudeCode, "sonnet").unwrap(),
            "claude:sonnet"
        );
        assert_eq!(
            key(ProviderKind::ClaudeCode, "claude-opus-5-5").unwrap(),
            "claude:claude-opus-5-5"
        );
        assert_eq!(
            key(ProviderKind::Ollama, "llama3").unwrap(),
            "local:ollama:llama3:latest"
        );
        assert_eq!(
            key(ProviderKind::Codex, "gpt-6.1-terra").unwrap_err(),
            Missing::NotListed("Codex doesn't list \"gpt-6.1-terra\".".into())
        );
        assert_eq!(
            key(ProviderKind::OpenAi, "gpt").unwrap_err(),
            Missing::Unavailable("no tools".into())
        );
        assert_eq!(
            key(ProviderKind::GrokApi, "grok-4.7").unwrap_err(),
            Missing::Unavailable("no grok tools".into())
        );
        assert!(matches!(
            key(ProviderKind::Strata, "strata").unwrap_err(),
            Missing::Unavailable(_)
        ));
    }

    #[test]
    fn a_chats_team_is_kept_and_old_chats_go_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut teams = ChatTeams::new();
        for i in 0..=MAX_CHATS {
            entry(&mut teams, &format!("c{i}")).extra = i as u64;
        }
        assert_eq!(teams.len(), MAX_CHATS);
        assert!(!teams.iter().any(|(id, _)| id == "c0"));
        entry(&mut teams, "c5").team = Some(NO_TEAM.into());
        save(dir.path(), &teams);
        let back = load(dir.path());
        assert_eq!(back, teams);
        let ids = ["c5".to_string(), "c6".to_string()];
        assert_eq!(of(&back, &ids).map(|t| t.extra).sum::<u64>(), 11);
        assert_eq!(wrap_up_at(1_000_000), 900_000);
    }
}
