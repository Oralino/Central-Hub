//! Rule-based routing (T-093): the owner's ordered rules decide which agent takes a task the
//! orchestrator did not address, and which agents review it and check it with QA.
//!
//! Resolution order in `assign_task` (one pure function, `resolve_route`, shared with the
//! Settings "Test routing" preview so the two can never disagree):
//! 1. `agentId` given by the orchestrator, 2. `role` given by the orchestrator, 3. the first
//!    enabled rule that matches, 4. the owner's default agent, 5. the first idle writer.
//!
//! A rule matches when every non-empty list of its `when` matches (AND); inside one list any
//! entry is enough (OR). A rule with all lists empty matches everything. The first matching
//! rule wins for good: if its agent is busy or unknown the call fails and names the rule
//! (no silent fall-through). A rule without `agent` only sets the reviewer or QA agent.
//!
//! The rules are read live from the settings at assign time (`set_routing_source`), so an edit
//! applies to the next task of a running job.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tauri::State;

use super::engine::{OrchestratorState, select_worker};
use super::model::{AgentState, AgentStatus, WorkerSpec};
use super::review::{ReviewConfig, pick_reviewer_for};
use crate::store::{RoleKind, StoreState, validate_id};

pub const MAX_RULES: usize = 50;
const MAX_NAME: usize = 60;
const MAX_TARGET: usize = 64;
const MAX_LIST: usize = 20;
const MAX_ENTRY: usize = 200;
const MAX_DOUBLE_STAR: usize = 4;
/// Declared and extracted file paths a single task contributes.
const MAX_FILES: usize = 100;
const MAX_PATH: usize = 300;

/// What kind of work a task is; the orchestrator may tag it and rules may match on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskKind {
    Feature,
    Bugfix,
    Docs,
    Test,
    Refactor,
    Chore,
}

impl TaskKind {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "feature" => Some(Self::Feature),
            "bugfix" => Some(Self::Bugfix),
            "docs" => Some(Self::Docs),
            "test" => Some(Self::Test),
            "refactor" => Some(Self::Refactor),
            "chore" => Some(Self::Chore),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Feature => "feature",
            Self::Bugfix => "bugfix",
            Self::Docs => "docs",
            Self::Test => "test",
            Self::Refactor => "refactor",
            Self::Chore => "chore",
        }
    }
}

/// Reads an optional task kind; a value that is not a known kind is ignored, not an error
/// (an LLM orchestrator may invent kinds).
pub fn lenient_kind<'de, D: Deserializer<'de>>(d: D) -> Result<Option<TaskKind>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(value
        .as_ref()
        .and_then(Value::as_str)
        .and_then(TaskKind::parse))
}

fn yes() -> bool {
    true
}

/// What a rule looks at. Empty lists are not checked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RuleMatch {
    pub kinds: Vec<TaskKind>,
    /// The `role` the orchestrator passed to `assign_task`.
    pub roles: Vec<String>,
    /// Case-insensitive substrings of the title and description.
    pub keywords: Vec<String>,
    /// Globs (`*`, `**`, `?`) against every path the task touches.
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingRule {
    pub id: String,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default, rename = "when")]
    pub when: RuleMatch,
    /// Agent id or role that writes the task; `None` leaves the choice to the default.
    #[serde(default)]
    pub agent: Option<String>,
    /// Agent id or role that reviews it, instead of the job's reviewer.
    #[serde(default)]
    pub reviewer: Option<String>,
    /// Agent id or role named for QA of the task.
    #[serde(default)]
    pub qa: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RoutingConfig {
    pub rules: Vec<RoutingRule>,
    /// Agent id or role used when no rule matches; `None` is the first idle writer.
    pub default_agent: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RouteSource {
    /// The orchestrator named the agent or the role.
    Explicit,
    Rule,
    Default,
}

/// How a task got its agent; kept on the task and shown in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteInfo {
    pub source: RouteSource,
    #[serde(default)]
    pub rule_id: Option<String>,
    #[serde(default)]
    pub rule_name: Option<String>,
    /// One short sentence, for example "matched keyword 'login'".
    pub reason: String,
    /// Reviewer the matched rule asked for (agent id or role).
    #[serde(default)]
    pub reviewer: Option<String>,
    /// QA agent the matched rule asked for.
    #[serde(default)]
    pub qa: Option<String>,
}

// ---- Validation -----------------------------------------------------------------------------

fn check_text(text: &str, what: &str, max: usize) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err(format!("{what} cannot be empty."));
    }
    if text.chars().count() > max {
        return Err(format!("{what} is too long (max {max} characters)."));
    }
    if text.chars().any(char::is_control) {
        return Err(format!("{what} cannot contain control characters."));
    }
    Ok(())
}

/// Rejects a glob this module cannot match: empty, too long, `[`/`{` classes, `**` inside a
/// name, parent steps, or too many `**`.
pub fn validate_glob(pattern: &str) -> Result<(), String> {
    check_text(pattern, "A path pattern", MAX_ENTRY)?;
    if pattern.contains(['[', ']', '{', '}']) {
        return Err(format!(
            "Path pattern '{pattern}' uses a character class or braces; only *, ** and ? are supported."
        ));
    }
    let norm = norm_path(pattern);
    let mut stars = 0;
    for seg in norm.split('/').filter(|s| !s.is_empty()) {
        if seg == ".." {
            return Err(format!("Path pattern '{pattern}' cannot contain '..'."));
        }
        if seg.contains("**") {
            if seg != "**" {
                return Err(format!(
                    "Path pattern '{pattern}': ** must be a whole folder name (like src/**/x.rs)."
                ));
            }
            stars += 1;
        }
    }
    if stars > MAX_DOUBLE_STAR {
        return Err(format!(
            "Path pattern '{pattern}' has more than {MAX_DOUBLE_STAR} '**'."
        ));
    }
    Ok(())
}

fn check_target(value: &Option<String>, what: &str) -> Result<(), String> {
    match value {
        Some(v) => check_text(v, what, MAX_TARGET),
        None => Ok(()),
    }
}

impl RoutingConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.rules.len() > MAX_RULES {
            return Err(format!("You can have at most {MAX_RULES} routing rules."));
        }
        check_target(&self.default_agent, "The default agent")?;
        let mut seen = HashSet::new();
        for rule in &self.rules {
            validate_id(&rule.id, "Routing rule")?;
            if !seen.insert(rule.id.as_str()) {
                return Err(format!("Duplicate routing rule id '{}'.", rule.id));
            }
            check_text(&rule.name, "A routing rule name", MAX_NAME)?;
            let name = rule.name.trim();
            check_target(&rule.agent, &format!("Rule '{name}': agent"))?;
            check_target(&rule.reviewer, &format!("Rule '{name}': reviewer"))?;
            check_target(&rule.qa, &format!("Rule '{name}': QA agent"))?;
            let when = &rule.when;
            for (list, what) in [
                (when.roles.len(), "roles"),
                (when.keywords.len(), "keywords"),
                (when.paths.len(), "paths"),
                (when.kinds.len(), "kinds"),
            ] {
                if list > MAX_LIST {
                    return Err(format!("Rule '{name}' has more than {MAX_LIST} {what}."));
                }
            }
            for role in &when.roles {
                check_text(role, &format!("Rule '{name}': a role"), MAX_TARGET)?;
            }
            for word in &when.keywords {
                check_text(word, &format!("Rule '{name}': a keyword"), MAX_ENTRY)?;
            }
            for path in &when.paths {
                validate_glob(path).map_err(|e| format!("Rule '{name}': {e}"))?;
            }
        }
        Ok(())
    }
}

// ---- Paths and globs ------------------------------------------------------------------------

/// Lowercase, forward slashes, no leading `./` or `/`, no empty parts: how paths and
/// patterns are compared (Windows paths are case-insensitive).
fn norm_path(raw: &str) -> String {
    let mut s = raw.trim().replace('\\', "/").to_lowercase();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    let parts: Vec<&str> = s
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    parts.join("/")
}

fn seg_match(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) && pattern[p] != '*' {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if let Some((sp, st)) = star {
            p = sp + 1;
            t = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

fn match_segments(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|skip| match_segments(rest, &path[skip..])),
        Some((first, rest)) => match path.split_first() {
            Some((seg, tail)) => {
                let p: Vec<char> = first.chars().collect();
                let t: Vec<char> = seg.chars().collect();
                seg_match(&p, &t) && match_segments(rest, tail)
            }
            None => false,
        },
    }
}

/// Whether `pattern` matches `path`. `*` and `?` stay inside one folder or file name, `**`
/// spans folders (and may be empty), `\` and `/` are the same, case is ignored. A pattern with
/// no `/` (`*.md`, `Cargo.toml`) matches the file name at any depth; a pattern with no
/// wildcard also matches everything under that folder; a trailing `/` means "everything under".
pub fn glob_match(pattern: &str, path: &str) -> bool {
    let trailing = pattern.trim_end().ends_with(['/', '\\']);
    let pat = norm_path(pattern);
    let path = norm_path(path);
    if pat.is_empty() || path.is_empty() {
        return false;
    }
    let has_wildcard = pat.contains(['*', '?']);
    if !has_wildcard && (path == pat || path.starts_with(&format!("{pat}/"))) {
        return true;
    }
    let mut psegs: Vec<&str> = pat.split('/').collect();
    if trailing {
        psegs.push("**");
    }
    psegs.dedup_by(|a, b| *a == "**" && *b == "**");
    let tsegs: Vec<&str> = path.split('/').collect();
    if psegs.len() == 1 && psegs[0] != "**" {
        return match_segments(&psegs, &tsegs[tsegs.len() - 1..]);
    }
    match_segments(&psegs, &tsegs)
}

const KNOWN_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "json", "toml", "md", "css", "scss", "html",
    "py", "go", "java", "kt", "c", "cc", "cpp", "h", "hpp", "cs", "swift", "vue", "svelte", "yml",
    "yaml", "sql", "sh", "ps1", "lock", "txt", "xml", "ini", "cfg", "env",
];

fn looks_like_file(token: &str) -> bool {
    let last = token.rsplit(['/', '\\']).next().unwrap_or(token);
    match last.rsplit_once('.') {
        Some((name, ext)) => {
            !name.is_empty() && KNOWN_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
        }
        None => false,
    }
}

/// Path-like tokens in free text: anything with a `/` or `\`, or a known file extension.
/// URLs are skipped and a trailing `:line` is dropped.
pub fn extract_paths(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '`' | '\'' | '"' | '(' | ')' | ',' | ';' | '[' | ']' | '{' | '}' | '<' | '>' | '|'
            )
    }) {
        let mut token = raw.trim_end_matches(['.', ',', ':', ';', '!', '?']);
        if token.contains("://") || token.starts_with("--") {
            continue;
        }
        // `file.rs:42` and `file.rs:42:7`
        while let Some((head, tail)) = token.rsplit_once(':') {
            if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
                token = head;
            } else {
                break;
            }
        }
        if token.is_empty() || token.chars().count() > MAX_PATH {
            continue;
        }
        if !token.chars().any(char::is_alphabetic) {
            continue;
        }
        let pathish = token.contains(['/', '\\']) || looks_like_file(token);
        if !pathish {
            continue;
        }
        let norm = norm_path(token);
        if !norm.is_empty() && !out.contains(&norm) {
            out.push(norm);
            if out.len() >= MAX_FILES {
                break;
            }
        }
    }
    out
}

// ---- Matching -------------------------------------------------------------------------------

/// A task as the router sees it.
pub struct RouteRequest<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub kind: Option<TaskKind>,
    pub role: Option<&'a str>,
    pub agent_id: Option<&'a str>,
    /// Paths the orchestrator listed; paths in the description are added.
    pub files: &'a [String],
    /// `false` skips the rules and the default agent (a message that goes to "the" writer,
    /// like review fixes, must not be re-routed).
    pub use_rules: bool,
}

struct Facts {
    text: String,
    kind: Option<TaskKind>,
    role: Option<String>,
    files: Vec<String>,
}

impl Facts {
    fn new(req: &RouteRequest<'_>) -> Self {
        let mut files: Vec<String> = req
            .files
            .iter()
            .map(|f| norm_path(f))
            .filter(|f| !f.is_empty() && f.chars().count() <= MAX_PATH)
            .take(MAX_FILES)
            .collect();
        for found in extract_paths(&format!("{}\n{}", req.title, req.description)) {
            if !files.contains(&found) && files.len() < MAX_FILES * 2 {
                files.push(found);
            }
        }
        Self {
            text: format!("{}\n{}", req.title, req.description).to_lowercase(),
            kind: req.kind,
            role: req
                .role
                .map(|r| r.trim().to_lowercase())
                .filter(|r| !r.is_empty()),
            files,
        }
    }
}

/// `Some(reason)` when every non-empty list of the rule matches.
fn rule_reason(rule: &RoutingRule, facts: &Facts) -> Option<String> {
    let when = &rule.when;
    let mut reasons: Vec<String> = Vec::new();
    if !when.kinds.is_empty() {
        let kind = facts.kind.filter(|k| when.kinds.contains(k))?;
        reasons.push(format!("matched kind {}", kind.as_str()));
    }
    if !when.roles.is_empty() {
        let role = facts.role.as_deref()?;
        let hit = when
            .roles
            .iter()
            .find(|r| r.trim().eq_ignore_ascii_case(role))?;
        reasons.push(format!("matched role '{}'", hit.trim()));
    }
    if !when.keywords.is_empty() {
        let hit = when.keywords.iter().find(|k| {
            let k = k.trim().to_lowercase();
            !k.is_empty() && facts.text.contains(&k)
        })?;
        reasons.push(format!("matched keyword '{}'", hit.trim()));
    }
    if !when.paths.is_empty() {
        let hit = when
            .paths
            .iter()
            .find(|p| facts.files.iter().any(|f| glob_match(p, f)))?;
        reasons.push(format!("matched path {}", hit.trim()));
    }
    if reasons.is_empty() {
        reasons.push("catch-all rule".into());
    }
    Some(reasons.join(" and "))
}

fn first_match<'a>(config: &'a RoutingConfig, facts: &Facts) -> Option<(&'a RoutingRule, String)> {
    config
        .rules
        .iter()
        .filter(|r| r.enabled)
        .find_map(|r| rule_reason(r, facts).map(|reason| (r, reason)))
}

fn clean(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// The agent an id or role names: the id first, then the first role match.
pub fn find_agent<'a>(agents: &'a [AgentState], target: &str) -> Option<&'a AgentState> {
    agents
        .iter()
        .find(|a| a.id == target)
        .or_else(|| agents.iter().find(|a| a.role.eq_ignore_ascii_case(target)))
}

/// A writer for a rule or the default agent: `target` is an agent id or a role. Reviewer and
/// QA agents are refused; busy or unknown agents give an error that starts with `label`.
fn resolve_target(
    label: &str,
    target: &str,
    agents: &[AgentState],
    specs: &HashMap<String, WorkerSpec>,
) -> Result<String, String> {
    let Some(agent) = find_agent(agents, target) else {
        return Err(format!(
            "{label} targets '{target}', which is not an agent or role in this roster."
        ));
    };
    if agent.id == target {
        let kind = specs.get(&agent.id).map(WorkerSpec::kind);
        if let Some(kind) = kind.filter(|k| *k != RoleKind::Writer) {
            return Err(format!(
                "{label} targets '{target}', a {} agent that does not take ordinary tasks.",
                if kind == RoleKind::Reviewer {
                    "reviewer"
                } else {
                    "QA"
                }
            ));
        }
        return select_worker(agents, specs, Some(target), None)
            .map_err(|e| format!("{label}: {e}"));
    }
    select_worker(agents, specs, None, Some(target)).map_err(|e| format!("{label}: {e}"))
}

/// The outcome of routing one task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub agent_id: String,
    pub info: RouteInfo,
}

/// Picks the agent for a task. Pure: the engine and the preview both call it.
pub fn resolve_route(
    config: &RoutingConfig,
    agents: &[AgentState],
    specs: &HashMap<String, WorkerSpec>,
    req: &RouteRequest<'_>,
) -> Result<Route, String> {
    let facts = Facts::new(req);
    let matched = if req.use_rules {
        first_match(config, &facts)
    } else {
        None
    };
    let rule: Option<&RoutingRule> = matched.as_ref().map(|(r, _)| *r);
    let reviewer = rule.and_then(|r| clean(&r.reviewer));
    let qa = rule.and_then(|r| clean(&r.qa));
    let sets_agents = reviewer.is_some() || qa.is_some();
    let info = |source: RouteSource, reason: String, with_rule: bool| RouteInfo {
        source,
        rule_id: rule.filter(|_| with_rule).map(|r| r.id.clone()),
        rule_name: rule
            .filter(|_| with_rule)
            .map(|r| r.name.trim().to_string()),
        reason,
        reviewer: reviewer.clone(),
        qa: qa.clone(),
    };
    fn blank_none(v: Option<&str>) -> Option<&str> {
        v.map(str::trim).filter(|s| !s.is_empty())
    }
    // When the writer is not the rule's to choose, a matching rule is still named if it sets
    // the reviewer or QA agent.
    let note = match rule {
        Some(r) if sets_agents => format!("; rule '{}' sets the reviewer or QA", r.name.trim()),
        _ => String::new(),
    };

    if let Some(id) = blank_none(req.agent_id) {
        let agent_id = select_worker(agents, specs, Some(id), None)?;
        let reason = format!("agentId given by the orchestrator{note}");
        return Ok(Route {
            agent_id,
            info: info(RouteSource::Explicit, reason, sets_agents),
        });
    }
    if let Some(role) = blank_none(req.role) {
        let agent_id = select_worker(agents, specs, None, Some(role))?;
        let reason = format!("role '{role}' given by the orchestrator{note}");
        return Ok(Route {
            agent_id,
            info: info(RouteSource::Explicit, reason, sets_agents),
        });
    }

    if let Some((rule, reason)) = &matched
        && let Some(target) = clean(&rule.agent)
    {
        let label = format!("Routing rule '{}'", rule.name.trim());
        let agent_id = resolve_target(&label, &target, agents, specs)?;
        return Ok(Route {
            agent_id,
            info: info(RouteSource::Rule, reason.clone(), true),
        });
    }

    // No agent from a rule (none matched, or the match only sets reviewer or QA).
    let default_target = req
        .use_rules
        .then(|| clean(&config.default_agent))
        .flatten();
    let (agent_id, reason) = match default_target {
        Some(target) => {
            let id = resolve_target("The default agent", &target, agents, specs)?;
            (id, format!("default agent '{target}'"))
        }
        None => (
            select_worker(agents, specs, None, None)?,
            "default: first idle writer".to_string(),
        ),
    };
    Ok(Route {
        agent_id,
        info: info(RouteSource::Default, format!("{reason}{note}"), sets_agents),
    })
}

// ---- Preview --------------------------------------------------------------------------------

/// What the Settings "Test routing" panel sends.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PreviewInput {
    pub title: String,
    pub description: String,
    #[serde(deserialize_with = "lenient_kind")]
    pub kind: Option<TaskKind>,
    pub role: Option<String>,
    pub files: Vec<String>,
    /// A live job: its agents are used and a busy target is reported as a warning.
    pub job_id: Option<String>,
    /// The roster of a new job, when no `job_id` is given.
    pub workers: Vec<WorkerSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRef {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutePreview {
    pub agent_id: String,
    pub agent_name: String,
    pub provider: String,
    pub model: String,
    pub source: RouteSource,
    pub rule_id: Option<String>,
    pub rule_name: Option<String>,
    pub reason: String,
    pub reviewer: Option<AgentRef>,
    pub qa: Option<AgentRef>,
    pub warnings: Vec<String>,
}

fn agent_ref(spec: &WorkerSpec) -> AgentRef {
    AgentRef {
        id: spec.id.clone(),
        name: spec.role.clone(),
        provider: spec.provider.clone(),
        model: spec.model.clone(),
    }
}

/// Routes `req` with the same function the engine uses, ignoring who is busy, and works out
/// the reviewer and QA agent. `report_busy` adds a warning when the chosen agent is running.
pub fn preview_with(
    config: &RoutingConfig,
    agents: &[AgentState],
    specs: &HashMap<String, WorkerSpec>,
    review: &ReviewConfig,
    req: &RouteRequest<'_>,
    report_busy: bool,
) -> Result<RoutePreview, String> {
    let idle: Vec<AgentState> = agents
        .iter()
        .map(|a| AgentState {
            status: AgentStatus::Idle,
            current_task_id: None,
            ..a.clone()
        })
        .collect();
    let route = resolve_route(config, &idle, specs, req)?;
    let spec = specs
        .get(&route.agent_id)
        .ok_or_else(|| format!("worker spec missing for '{}'", route.agent_id))?;
    let mut warnings = Vec::new();
    if report_busy
        && agents
            .iter()
            .any(|a| a.id == spec.id && a.status == AgentStatus::Running)
    {
        warnings.push(format!(
            "{} is busy with another task right now; assigning would fail until it is done.",
            spec.role
        ));
    }
    let reviewer = if review.review {
        match pick_reviewer_for(
            agents,
            specs,
            review,
            Some(&route.info),
            Some((spec.provider.as_str(), spec.model.as_str())),
        ) {
            Ok(r) => Some(agent_ref(&r)),
            Err(why) => {
                warnings.push(why);
                None
            }
        }
    } else {
        None
    };
    let qa = match route.info.qa.as_deref() {
        Some(target) => match find_agent(agents, target).and_then(|a| specs.get(&a.id)) {
            Some(q) => Some(agent_ref(q)),
            None => {
                warnings.push(format!(
                    "The rule's QA agent '{target}' is not in this roster."
                ));
                None
            }
        },
        None => None,
    };
    Ok(RoutePreview {
        agent_id: spec.id.clone(),
        agent_name: spec.role.clone(),
        provider: spec.provider.clone(),
        model: spec.model.clone(),
        source: route.info.source,
        rule_id: route.info.rule_id,
        rule_name: route.info.rule_name,
        reason: route.info.reason,
        reviewer,
        qa,
        warnings,
    })
}

impl OrchestratorState {
    /// Runs the saved rules against a sample task, on a job's agents or a new job's roster.
    pub fn preview_route(
        &self,
        config: &RoutingConfig,
        input: PreviewInput,
    ) -> Result<RoutePreview, String> {
        let job_id = input
            .job_id
            .as_deref()
            .map(str::trim)
            .filter(|j| !j.is_empty());
        let (agents, specs, review, live) = match job_id {
            Some(id) => {
                let handle = self.get_handle(id).map_err(|_| {
                    "That job is not running, so its agents are not available. Test with the roster instead."
                        .to_string()
                })?;
                let job = handle.job.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let review = job.review.map(|r| r.config).unwrap_or(ReviewConfig {
                    review: false,
                    qa: false,
                    ..ReviewConfig::default()
                });
                (job.agents, handle.specs.clone(), review, true)
            }
            None => {
                if input.workers.is_empty() {
                    return Err("There is no roster to test against. Pick a roster first.".into());
                }
                let agents = input
                    .workers
                    .iter()
                    .map(|w| AgentState {
                        api_cost_usd: 0.0,
                        id: w.id.clone(),
                        role: w.role.clone(),
                        provider: w.provider.clone(),
                        model: w.model.clone(),
                        status: AgentStatus::Idle,
                        current_task_id: None,
                        usage: crate::providers::Usage::default(),
                    })
                    .collect();
                let specs = input
                    .workers
                    .iter()
                    .map(|w| (w.id.clone(), w.clone()))
                    .collect();
                (agents, specs, ReviewConfig::default(), false)
            }
        };
        let req = RouteRequest {
            title: &input.title,
            description: &input.description,
            kind: input.kind,
            role: input.role.as_deref(),
            agent_id: None,
            files: &input.files,
            use_rules: true,
        };
        preview_with(config, &agents, &specs, &review, &req, live)
    }
}

/// Tauri command: where would this task go under the saved rules?
#[tauri::command]
pub fn routing_preview(
    jobs: State<'_, OrchestratorState>,
    store: State<'_, StoreState>,
    input: PreviewInput,
) -> Result<RoutePreview, String> {
    jobs.preview_route(&store.get_settings().routing, input)
}
