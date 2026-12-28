//! The pull request loop of a build job (T-091): review the job branch diff, open a PR, watch
//! its CI checks and merge, every step started by the owner. This is the only module that runs
//! `gh` or pushes; everything else goes through the `GitHubApi` trait, which tests replace
//! with `FakeGitHub`.
//!
//! The owner's GitHub account is a name stored per repository. The token is read from
//! `gh auth token -u <account>` at call time and handed to the one child process through
//! `GH_TOKEN`: never written to a file, logged, kept or returned to the UI.
//!
//! Nothing here is a hub or MCP tool, so no agent can create a PR or merge one. `merge_pr`
//! refuses unless the checks it reads at that moment are all green.
//!
//! Known gaps: there is no privacy gate before a push (planned), and a finished job cannot
//! take a follow-up message (see `OrchestratorState::deliver_to_worker`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::artifacts::DiffResult;
use crate::chats::claude::shorten;
use crate::chats::handoff::redact_secrets;
use crate::orchestrator::model::now_secs;
use crate::orchestrator::{
    CheckState, CiCheck, CiOverall, CiSummary, Delivery, EventSink, Job, JobEvent, JobStatus,
    OrchestratorState, PrState, PrStatus, TaskStatus, merge_hint, review_gate, waiting_branch,
};
use crate::store::StoreState;
use crate::workspace::git::{run_command, run_git};

#[cfg(test)]
mod tests;

/// How often open pull requests are checked.
pub const POLL_INTERVAL: Duration = Duration::from_secs(30);
/// A failing log is cut to its last lines, and to this many bytes.
const LOG_LINES: usize = 60;
const LOG_MAX_BYTES: usize = 8 * 1024;
/// Longest time one `gh` or `git push` call may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// Longest PR body sent on a command line.
const MAX_BODY_CHARS: usize = 20_000;
const MAX_DIFF_BYTES: usize = 512 * 1024;

// ---- The API -------------------------------------------------------------------------------

/// What a new pull request is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrRequest {
    pub head: String,
    pub base: String,
    pub title: String,
    pub body: String,
}

/// A pull request as GitHub reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrInfo {
    pub number: u64,
    pub url: String,
    pub head_sha: String,
    pub base: String,
    pub state: PrStatus,
}

/// Everything the hub asks of GitHub. `account` is a login name; the real implementation turns
/// it into a token for the one call.
pub trait GitHubApi: Send + Sync {
    fn push_branch(&self, repo: &Path, branch: &str, account: &str) -> Result<(), String>;
    fn create_pr(&self, repo: &Path, account: &str, request: &PrRequest) -> Result<PrInfo, String>;
    fn get_pr(&self, repo: &Path, account: &str, number: u64, url: &str) -> Result<PrInfo, String>;
    fn list_checks(
        &self,
        repo: &Path,
        account: &str,
        number: u64,
        url: &str,
    ) -> Result<Vec<CiCheck>, String>;
    /// The last lines of the named check's failing log, capped; empty when there is none.
    fn check_log_excerpt(
        &self,
        repo: &Path,
        account: &str,
        number: u64,
        url: &str,
        check: &str,
    ) -> Result<String, String>;
    fn merge_pr(&self, repo: &Path, account: &str, number: u64) -> Result<(), String>;
}

const INVALID_PR_URL_ERR: &str = "The saved pull request URL is not valid.";

/// Checks that `url` is strictly `https://<host>/<owner>/<repo>/pull/<number>` with `number`.
/// Called by `pr_read_target` so a saved URL can never pass an option or bad target to `gh`.
pub fn valid_pr_url(url: &str, number: u64) -> bool {
    if number == 0 {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let mut parts = rest.split('/');
    let (Some(host), Some(owner), Some(repo), Some("pull"), Some(num), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    let ok_host = !host.is_empty()
        && !host.starts_with('-')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    let ok_owner = !owner.is_empty()
        && !owner.starts_with('-')
        && !owner.starts_with('.')
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let ok_repo = !repo.is_empty()
        && repo != "."
        && repo != ".."
        && !repo.starts_with('-')
        && repo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    ok_host && ok_owner && ok_repo && num == number.to_string()
}

/// Picks the working folder and PR reference for `gh pr view` and `gh pr checks`.
/// Called by `GhCli` and `FakeGitHub`; falls back to the temp dir and validated URL when `repo` is gone.
fn pr_read_target(repo: &Path, number: u64, url: &str) -> Result<(PathBuf, String), String> {
    if repo.is_dir() {
        return Ok((repo.to_path_buf(), number.to_string()));
    }
    if !valid_pr_url(url, number) {
        return Err(INVALID_PR_URL_ERR.into());
    }
    Ok((std::env::temp_dir(), url.to_string()))
}

/// Extracts `<host>/<owner>/<repo>` from a validated PR URL for `gh run view --repo` when the
/// job's folder is gone (T-166). Called by `GhCli::check_log_excerpt`.
fn pr_repo_slug(url: &str, number: u64) -> Option<String> {
    if !valid_pr_url(url, number) {
        return None;
    }
    let mut parts = url.strip_prefix("https://")?.split('/');
    let (Some(host), Some(owner), Some(repo)) = (parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    Some(format!("{host}/{owner}/{repo}"))
}

/// A GitHub login: letters, digits and single hyphens, at most 39 characters. Anything else
/// is refused so a name can never act as an option of `gh`.
pub fn valid_account(account: &str) -> bool {
    !account.is_empty()
        && account.len() <= 39
        && !account.starts_with('-')
        && account
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Settings key of a repository folder: slashes, case and trailing separator don't matter.
pub fn repo_key(path: &str) -> String {
    path.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

/// A log as people and agents read it: `gh` puts the job, the step and a time before every line, and the tools
/// write colour codes. Lines that have neither stay as they are.
pub fn readable_log(log: &str) -> String {
    log.lines()
        .map(|line| {
            let text = line.splitn(3, '\t').nth(2).unwrap_or(line);
            let text = text.trim_start_matches('\u{feff}');
            // "2026-12-24T22:01:50.6405738Z rest"
            let text = match text.split_once(' ').unwrap_or((text, "")) {
                (time, rest) if is_log_time(time) => rest,
                _ => text,
            };
            let text = without_colours(text);
            match text.strip_prefix("##[") {
                Some(rest) => match rest.split_once(']') {
                    Some(("error", message)) => format!("Error: {message}"),
                    Some((_, message)) => message.to_string(),
                    None => text,
                },
                None => text,
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_log_time(word: &str) -> bool {
    word.len() >= 20
        && word.ends_with('Z')
        && word.as_bytes().get(10) == Some(&b'T')
        && word.bytes().take(4).all(|b| b.is_ascii_digit())
}

/// Drops `ESC [ ... m`, which some terminals print as the two characters `^[`.
fn without_colours(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let found = ["\u{1b}[", "^[["]
            .iter()
            .filter_map(|start| rest.find(start).map(|at| (at, start.len())))
            .min();
        let Some((at, len)) = found else {
            out.push_str(rest);
            return out;
        };
        let after = &rest[at + len..];
        let codes = after
            .find(|c: char| !c.is_ascii_digit() && c != ';')
            .unwrap_or(after.len());
        if after[codes..].starts_with('m') {
            out.push_str(&rest[..at]);
            rest = &after[codes + 1..];
        } else {
            out.push_str(&rest[..at + len]);
            rest = after;
        }
    }
}

/// The last `lines` lines of a log, cut to `max_bytes` from the end at a character boundary,
/// with credentials redacted.
pub fn tail_excerpt(log: &str, lines: usize, max_bytes: usize) -> String {
    let all: Vec<&str> = log.lines().collect();
    let tail = all[all.len().saturating_sub(lines)..].join("\n");
    let mut text = redact_secrets(tail.trim_end());
    if text.len() > max_bytes {
        let mut start = text.len() - max_bytes;
        while !text.is_char_boundary(start) {
            start += 1;
        }
        text = format!("…{}", &text[start..]);
    }
    text
}

// ---- The real thing: `git push` and the `gh` CLI ---------------------------------------------

/// Talks to GitHub through the owner's `gh` login.
pub struct GhCli;

impl GhCli {
    /// The token of `account`, read now and never kept. Also used by chat worktree PRs (T-101).
    pub(crate) fn token(account: &str) -> Result<String, String> {
        if !valid_account(account) {
            return Err("The GitHub account name is not valid.".into());
        }
        let mut cmd = Command::new("gh");
        cmd.args(["auth", "token", "-u", account])
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN");
        let out = run_command(cmd, "gh", CALL_TIMEOUT)?;
        let token = out.stdout.trim().to_string();
        if !out.success() || token.is_empty() {
            return Err(format!(
                "gh has no login for '{account}'. Run `gh auth login` for that account."
            ));
        }
        Ok(token)
    }

    /// Runs `gh <args>` in `repo` with the account's token in `GH_TOKEN` for this child only.
    fn gh(
        repo: &Path,
        account: &str,
        args: &[&str],
    ) -> Result<crate::workspace::git::GitOutput, String> {
        let token = Self::token(account)?;
        let mut cmd = Command::new("gh");
        cmd.args(args)
            .current_dir(crate::workspace::git::normalize_git_path(repo))
            .env("GH_TOKEN", token)
            .env("GH_PROMPT_DISABLED", "1")
            .env("NO_COLOR", "1");
        run_command(cmd, "gh", CALL_TIMEOUT)
    }

    fn gh_ok(repo: &Path, account: &str, args: &[&str]) -> Result<String, String> {
        let out = Self::gh(repo, account, args)?;
        if out.success() {
            Ok(out.stdout)
        } else {
            Err(redact_secrets(&out.combined_error()))
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPr {
    number: u64,
    url: String,
    head_ref_oid: String,
    base_ref_name: String,
    state: String,
}

#[derive(Deserialize)]
struct GhCheck {
    name: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    bucket: String,
    #[serde(default, rename = "startedAt")]
    started_at: Option<String>,
    #[serde(default, rename = "completedAt")]
    completed_at: Option<String>,
    #[serde(default)]
    link: Option<String>,
}

/// Maps `gh pr checks --json state,bucket` to the five states the UI shows.
fn check_state(bucket: &str, state: &str) -> CheckState {
    match bucket {
        "pass" => CheckState::Pass,
        "fail" | "cancel" => CheckState::Fail,
        "skipping" => CheckState::NotRun,
        _ => match state {
            "IN_PROGRESS" => CheckState::Running,
            _ => CheckState::Pending,
        },
    }
}

/// Seconds between two RFC 3339 timestamps like `2026-12-12T10:00:05Z`.
fn secs_between(start: &str, end: &str) -> Option<u64> {
    fn parse(ts: &str) -> Option<i64> {
        let (date, time) = ts.trim_end_matches('Z').split_once('T')?;
        let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
        let (y, m, day) = (d.next()??, d.next()??, d.next()??);
        let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
        let (h, mi, s) = (t.next()??, t.next()??, t.next()??);
        // Days since 1970 (civil-from-days inverse).
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        Some(days * 86_400 + h * 3600 + mi * 60 + s)
    }
    u64::try_from(parse(end)? - parse(start)?).ok()
}

fn parse_pr(json: &str) -> Result<PrInfo, String> {
    let pr: GhPr = serde_json::from_str(json).map_err(|e| format!("unexpected gh output: {e}"))?;
    let state = match pr.state.as_str() {
        "MERGED" => PrStatus::Merged,
        "CLOSED" => PrStatus::Closed,
        _ => PrStatus::Open,
    };
    Ok(PrInfo {
        number: pr.number,
        url: pr.url,
        head_sha: pr.head_ref_oid,
        base: pr.base_ref_name,
        state,
    })
}

const PR_FIELDS: &str = "number,url,headRefOid,baseRefName,state";
const CHECK_FIELDS: &str = "name,state,bucket,startedAt,completedAt,link";

impl GhCli {
    /// Reads raw JSON check rows for a pull request, falling back to `url` in temp dir if `repo` is gone.
    /// Called by `list_checks` and `check_log_excerpt` because `gh pr checks` exits non-zero while checks fail.
    fn raw_checks(
        repo: &Path,
        account: &str,
        number: u64,
        url: &str,
    ) -> Result<Vec<GhCheck>, String> {
        let (cwd, target) = pr_read_target(repo, number, url)?;
        // `gh pr checks` exits non-zero while checks fail or wait, yet still prints them.
        let out = Self::gh(
            &cwd,
            account,
            &["pr", "checks", &target, "--json", CHECK_FIELDS],
        )?;
        match serde_json::from_str::<Vec<GhCheck>>(&out.stdout) {
            Ok(list) => Ok(list),
            Err(_) if out.stdout.trim().is_empty() && out.stderr.contains("no checks") => {
                Ok(Vec::new())
            }
            Err(_) => Err(redact_secrets(&out.combined_error())),
        }
    }
}

impl GitHubApi for GhCli {
    fn push_branch(&self, repo: &Path, branch: &str, account: &str) -> Result<(), String> {
        if !branch.starts_with("hub/job-") || branch.contains("..") || branch.contains(' ') {
            return Err("Only a hub/job-<id> branch can be pushed.".into());
        }
        let token = Self::token(account)?;
        let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
        // gh is git's credential helper for this one push, reading the token from GH_TOKEN:
        // it never appears on a command line or in a config file.
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(crate::workspace::git::normalize_git_path(repo))
            .args(["-c", "credential.helper="])
            .args(["-c", "credential.helper=!gh auth git-credential"])
            .args(["push", "origin", &refspec])
            .env("GH_TOKEN", token)
            .env("GIT_TERMINAL_PROMPT", "0");
        let out = run_command(cmd, "git push", CALL_TIMEOUT)?;
        if out.success() {
            Ok(())
        } else {
            Err(redact_secrets(&out.combined_error()))
        }
    }

    fn create_pr(&self, repo: &Path, account: &str, request: &PrRequest) -> Result<PrInfo, String> {
        let url = Self::gh_ok(
            repo,
            account,
            &[
                "pr",
                "create",
                "--head",
                &request.head,
                "--base",
                &request.base,
                "--title",
                &request.title,
                "--body",
                &request.body,
            ],
        )?;
        let url = url.lines().last().unwrap_or("").trim().to_string();
        if url.is_empty() {
            return Err("gh created the pull request but did not say where.".into());
        }
        let json = Self::gh_ok(repo, account, &["pr", "view", &url, "--json", PR_FIELDS])?;
        parse_pr(&json)
    }

    /// Reads a pull request's metadata via `gh pr view`, using `url` from temp dir if `repo` is gone.
    /// Called by `GitHub::refresh` and `GitHub::merge`.
    fn get_pr(&self, repo: &Path, account: &str, number: u64, url: &str) -> Result<PrInfo, String> {
        let (cwd, target) = pr_read_target(repo, number, url)?;
        parse_pr(&Self::gh_ok(
            &cwd,
            account,
            &["pr", "view", &target, "--json", PR_FIELDS],
        )?)
    }

    /// Reads CI checks for a pull request via `gh pr checks`, using `url` from temp dir if `repo` is gone.
    /// Called by `GitHub::refresh`.
    fn list_checks(
        &self,
        repo: &Path,
        account: &str,
        number: u64,
        url: &str,
    ) -> Result<Vec<CiCheck>, String> {
        Ok(Self::raw_checks(repo, account, number, url)?
            .into_iter()
            .map(|c| CiCheck {
                state: check_state(&c.bucket, &c.state),
                duration_secs: match (&c.started_at, &c.completed_at) {
                    (Some(s), Some(e)) => secs_between(s, e),
                    _ => None,
                },
                name: c.name,
            })
            .collect())
    }

    /// Reads the failing log of one check, falling back to the validated PR URL and `--repo` when
    /// the job's folder is gone (T-166). Called by `GitHub::check_log`.
    fn check_log_excerpt(
        &self,
        repo: &Path,
        account: &str,
        number: u64,
        url: &str,
        check: &str,
    ) -> Result<String, String> {
        let checks = Self::raw_checks(repo, account, number, url)?;
        let link = checks
            .iter()
            .find(|c| c.name == check)
            .and_then(|c| c.link.clone())
            .unwrap_or_default();
        // https://github.com/<owner>/<repo>/actions/runs/<run id>/job/<job id>
        let run_id = link
            .split("/runs/")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()));
        let Some(run_id) = run_id else {
            return Ok(String::new());
        };
        let out = if repo.is_dir() {
            Self::gh(repo, account, &["run", "view", run_id, "--log-failed"])?
        } else {
            let slug = pr_repo_slug(url, number).ok_or_else(|| INVALID_PR_URL_ERR.to_string())?;
            Self::gh(
                &std::env::temp_dir(),
                account,
                &["run", "view", run_id, "--repo", &slug, "--log-failed"],
            )?
        };
        if !out.success() && out.stdout.trim().is_empty() {
            return Err(redact_secrets(&out.combined_error()));
        }
        Ok(tail_excerpt(
            &readable_log(&out.stdout),
            LOG_LINES,
            LOG_MAX_BYTES,
        ))
    }

    fn merge_pr(&self, repo: &Path, account: &str, number: u64) -> Result<(), String> {
        let n = number.to_string();
        Self::gh_ok(repo, account, &["pr", "merge", &n, "--merge"]).map(|_| ())
    }
}

// ---- What the owner sees and sends -----------------------------------------------------------

/// The title and body offered before the PR is made. Mirrors `PrDraft` in `src/review/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrDraft {
    pub title: String,
    pub body: String,
    pub head: String,
    pub base: String,
    /// The GitHub account set for this repository, if any.
    pub account: Option<String>,
}

/// One line comment on the job diff.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffComment {
    pub path: String,
    pub line: u32,
    /// `old` for a removed line.
    #[serde(default)]
    pub side: String,
    #[serde(default)]
    pub code: String,
    pub text: String,
}

/// The message built for the agent and what became of it, so the UI can show the exact text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub message: String,
    pub delivery: Delivery,
}

/// A change in a PR's CI result the owner should hear about, once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrNotice {
    /// A check failed; names the first failing one ("CI failed: <check>").
    CiFailed { check: String },
    /// Every check passed.
    ReadyToMerge,
}

pub type NoticeHook = Arc<dyn Fn(&Job, &PrNotice) + Send + Sync>;
pub type AccountSource = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Folds fresh checks into the job's CI summary. Returns the new summary and a notice when the
/// result newly turned failing or passing; the same result seen again gives none.
pub fn apply_checks(
    prev: Option<&CiSummary>,
    checks: Vec<CiCheck>,
    now: u64,
) -> (CiSummary, Option<PrNotice>) {
    let overall = if checks.is_empty() {
        CiOverall::None
    } else if checks.iter().any(|c| c.state == CheckState::Fail) {
        CiOverall::Failing
    } else if checks.iter().all(|c| c.state == CheckState::Pass) {
        CiOverall::Passing
    } else {
        CiOverall::Running
    };
    let notified = prev.and_then(|p| p.notified);
    let notice = if notified == Some(overall) {
        None
    } else {
        match overall {
            CiOverall::Failing => checks
                .iter()
                .find(|c| c.state == CheckState::Fail)
                .map(|c| PrNotice::CiFailed {
                    check: c.name.clone(),
                }),
            CiOverall::Passing => Some(PrNotice::ReadyToMerge),
            _ => None,
        }
    };
    // Once the owner sent a failure to the agent, it stays handled while the result is the
    // same; any other result starts afresh.
    let sent_to_agent = overall == CiOverall::Failing
        && prev.is_some_and(|p| p.overall == overall && p.sent_to_agent);
    (
        CiSummary {
            checks,
            overall,
            updated_at: now,
            notified: Some(overall),
            sent_to_agent,
        },
        notice,
    )
}

/// True for transient connectivity, timeout, rate-limit or 5xx errors that must keep last state.
/// Called by `unreadable_reason` before checking permanent failures.
fn is_transient_gh_error(low: &str) -> bool {
    [
        "timed out",
        "timeout",
        "deadline exceeded",
        "rate limit",
        "http 429",
        "too many requests",
        "abuse detection",
        "error connecting",
        "failed to connect",
        "could not resolve host",
        "no such host",
        "network is unreachable",
        "network unreachable",
        "connection refused",
        "connection reset",
        "broken pipe",
        "unexpected eof",
        "dial tcp",
        "name resolution",
        "tls handshake",
        "x509:",
        "offline",
        "http 500",
        "http 502",
        "http 503",
        "http 504",
        "bad gateway",
        "service unavailable",
        "gateway timeout",
        "internal server error",
    ]
    .iter()
    .any(|pat| low.contains(pat))
}

/// True when GitHub reports that the pull request or repository does not exist.
/// Called by `unreadable_reason`; ignores local process spawn failures so missing `gh` is not a 404.
fn is_not_found_gh_error(low: &str) -> bool {
    if low.starts_with("failed to start ") || low.starts_with("failed to wait ") {
        return false;
    }
    let named_missing = (low.contains("pull request") || low.contains("repository"))
        && (low.contains("not found") || low.contains("does not exist"));
    named_missing
        || [
            "could not resolve to a pullrequest",
            "could not resolve to a pull request",
            "could not resolve to a repository",
            "no pull requests found",
            "could not find pull request",
            "http 404",
            "404 not found",
            "graphql: not found",
        ]
        .iter()
        .any(|pat| low.contains(pat))
}

/// Classifies a `gh` refresh error into a short `PrState::unreadable` reason, or `None` when
/// transient (network, timeout, rate limit) or recoverable so the last known state is kept.
/// Called by `GitHub::refresh`.
fn unreadable_reason(err: &str, folder_exists: bool) -> Option<String> {
    let low = err.to_ascii_lowercase();
    if is_transient_gh_error(&low) {
        return None;
    }
    if is_not_found_gh_error(&low) {
        return Some("The pull request or repository was not found on GitHub.".into());
    }
    if !folder_exists {
        if err == INVALID_PR_URL_ERR {
            return Some(
                "The job's folder is gone and the saved pull request URL is not valid.".into(),
            );
        }
        if low.contains("gh has no login for") {
            return Some(
                "The job's folder is gone and gh has no login for its GitHub account.".into(),
            );
        }
        return Some(
            "The job's folder is gone and the pull request could not be read by URL.".into(),
        );
    }
    None
}

/// Compares two CI summaries ignoring `updated_at` so unchanged polls emit no redundant `PrUpdated`.
/// Called by `GitHub::refresh`.
fn ci_same(a: Option<&CiSummary>, b: Option<&CiSummary>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.checks == b.checks
                && a.overall == b.overall
                && a.notified == b.notified
                && a.sent_to_agent == b.sent_to_agent
        }
        _ => false,
    }
}

/// The reason line shown for a failing PR in "Needs you" and in the toast.
pub fn ci_failed_reason(check: &str) -> String {
    format!("CI failed: {check}")
}

/// The check to blame for a failing result: the first one that failed.
pub fn first_failing(ci: &CiSummary) -> Option<&CiCheck> {
    ci.checks.iter().find(|c| c.state == CheckState::Fail)
}

// ---- The service ----------------------------------------------------------------------------

/// The PR loop over the job engine. Cheap to clone; Tauri manages one.
#[derive(Clone)]
pub struct GitHub {
    api: Arc<dyn GitHubApi>,
    jobs: OrchestratorState,
    account_for: AccountSource,
    emit: EventSink,
    notice: NoticeHook,
    polling: Arc<AtomicBool>,
    /// Serialises refresh/create/merge per process so two refreshes never both announce.
    busy: Arc<Mutex<()>>,
}

impl GitHub {
    pub fn new(
        api: Arc<dyn GitHubApi>,
        jobs: OrchestratorState,
        account_for: AccountSource,
        emit: EventSink,
        notice: NoticeHook,
    ) -> Self {
        Self {
            api,
            jobs,
            account_for,
            emit,
            notice,
            polling: Arc::new(AtomicBool::new(false)),
            busy: Arc::new(Mutex::new(())),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.busy.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn account(&self, job: &Job) -> Option<String> {
        (self.account_for)(&job.repo_path).filter(|a| valid_account(a))
    }

    fn need_account(&self, job: &Job) -> Result<String, String> {
        self.account(job).ok_or_else(|| {
            "Set the GitHub account for this repository first (Settings, or the field above)."
                .to_string()
        })
    }

    fn emit_pr(&self, job: &Job) {
        (self.emit)(JobEvent::PrUpdated {
            job_id: job.id.clone(),
            pr: job.pr.clone(),
            ci: job.ci.clone(),
        });
    }

    /// Title and body for the PR, built from the job's task summaries.
    pub fn draft(&self, job_id: &str) -> Result<PrDraft, String> {
        let job = self.jobs.get_job(job_id)?;
        Ok(PrDraft {
            title: shorten(job.title.trim(), 120),
            body: build_body(&job),
            head: job.job_branch.clone(),
            base: base_branch(Path::new(&job.repo_path)).0,
            account: self.account(&job),
        })
    }

    /// Pushes `hub/job-<id>` and opens the pull request. Only the owner's click calls this.
    pub fn create_pr(&self, job_id: &str, title: &str, body: &str) -> Result<Job, String> {
        let _turn = self.lock();
        let job = self.jobs.get_job(job_id)?;
        if job.status != JobStatus::Completed {
            return Err("The job has to be finished before a pull request is made.".into());
        }
        review_gate(&job)?;
        if job.pr.as_ref().is_some_and(|p| p.state == PrStatus::Open) {
            return Err("This job already has an open pull request.".into());
        }
        let account = self.need_account(&job)?;
        let title = title.trim();
        if title.is_empty() {
            return Err("The pull request needs a title.".into());
        }
        let body: String = body.chars().take(MAX_BODY_CHARS).collect();
        let repo = Path::new(&job.repo_path);
        let (base, _) = base_branch(repo);

        self.api.push_branch(repo, &job.job_branch, &account)?;
        let info = self.api.create_pr(
            repo,
            &account,
            &PrRequest {
                head: job.job_branch.clone(),
                base,
                title: title.to_string(),
                body: body.clone(),
            },
        )?;
        let pr = PrState {
            number: info.number,
            url: info.url,
            head_sha: info.head_sha,
            base: info.base,
            title: title.to_string(),
            body,
            state: info.state,
            unreadable: None,
            dismissed: false,
        };
        let (job, ()) = self.jobs.update_pr(job_id, |j| {
            j.pr = Some(pr);
            j.ci = None;
        })?;
        self.emit_pr(&job);
        self.ensure_poller();
        Ok(job)
    }

    /// Saves a new `PrState::unreadable` reason and emits `PrUpdated` only when the reason changed.
    /// Called by `GitHub::refresh` on permanent read failures.
    fn record_unreadable(&self, job_id: &str, current: Option<&str>, reason: String) {
        if current == Some(reason.as_str()) {
            return;
        }
        if let Ok((job, true)) = self.jobs.update_pr(job_id, |j| {
            if let Some(p) = j.pr.as_mut()
                && p.unreadable.as_deref() != Some(reason.as_str())
            {
                p.unreadable = Some(reason.clone());
                return true;
            }
            false
        }) {
            self.emit_pr(&job);
        }
    }

    /// Reads the PR and its checks now, stores them and announces a new result once.
    /// Falls back to the PR URL when the job folder is gone, records permanent read failures in
    /// `PrState::unreadable`, clears `unreadable`/`dismissed` on success, and emits `PrUpdated`
    /// only when something changed.
    pub fn refresh(&self, job_id: &str) -> Result<Job, String> {
        let _turn = self.lock();
        let job = self.jobs.get_job(job_id)?;
        let Some(pr) = job.pr.clone() else {
            return Err("This job has no pull request.".into());
        };
        let account = match self.need_account(&job) {
            Ok(account) => account,
            Err(e) => {
                self.record_unreadable(
                    job_id,
                    pr.unreadable.as_deref(),
                    "No GitHub account is set for this repository.".into(),
                );
                return Err(e);
            }
        };
        let repo = Path::new(&job.repo_path);
        let folder_exists = repo.is_dir();
        let info = match self.api.get_pr(repo, &account, pr.number, &pr.url) {
            Ok(info) => info,
            Err(e) => {
                if let Some(reason) = unreadable_reason(&e, folder_exists) {
                    self.record_unreadable(job_id, pr.unreadable.as_deref(), reason);
                }
                return Err(e);
            }
        };
        let checks = if info.state == PrStatus::Open {
            match self.api.list_checks(repo, &account, pr.number, &pr.url) {
                Ok(checks) => Some(checks),
                Err(e) => {
                    if let Some(reason) = unreadable_reason(&e, folder_exists) {
                        self.record_unreadable(job_id, pr.unreadable.as_deref(), reason);
                    }
                    return Err(e);
                }
            }
        } else {
            None
        };
        let was_dismissed = pr.dismissed;
        let now = now_secs();
        let (job, (notice, changed)) = self.jobs.update_pr(job_id, |j| {
            let before_pr = j.pr.clone();
            let before_ci = j.ci.clone();
            let mut notice = None;
            if let Some(p) = j.pr.as_mut() {
                if p.head_sha != info.head_sha {
                    // A new push: the checks of the old commit mean nothing now.
                    j.ci = None;
                }
                p.head_sha = info.head_sha.clone();
                p.state = info.state;
                p.unreadable = None;
                p.dismissed = false;
            }
            if let Some(checks) = checks {
                let (summary, n) = apply_checks(j.ci.as_ref(), checks, now);
                j.ci = Some(summary);
                notice = n;
            }
            let changed = before_pr != j.pr || !ci_same(before_ci.as_ref(), j.ci.as_ref());
            (notice, changed)
        })?;
        if changed {
            self.emit_pr(&job);
        }
        if was_dismissed && info.state == PrStatus::Open {
            self.ensure_poller();
        }
        if let Some(notice) = notice {
            (self.notice)(&job, &notice);
        }
        Ok(job)
    }

    /// Marks an unreadable pull request as dismissed so it leaves Home, Needs you and the poller.
    /// Called by `dismiss_unreadable_pr`; refused unless `PrState::unreadable` is currently set.
    pub fn dismiss_unreadable(&self, job_id: &str) -> Result<Job, String> {
        let _turn = self.lock();
        let job = self.jobs.get_job(job_id)?;
        let Some(pr) = job.pr.as_ref() else {
            return Err("This job has no pull request.".into());
        };
        if pr.unreadable.is_none() {
            return Err("Only an unreadable pull request can be dismissed.".into());
        }
        if pr.dismissed {
            return Ok(job);
        }
        let (job, ()) = self.jobs.update_pr(job_id, |j| {
            if let Some(p) = j.pr.as_mut() {
                p.dismissed = true;
            }
        })?;
        self.emit_pr(&job);
        Ok(job)
    }

    /// The failing log of one check, last lines only.
    pub fn check_log(&self, job_id: &str, check: &str) -> Result<String, String> {
        let job = self.jobs.get_job(job_id)?;
        let pr = job.pr.as_ref().ok_or("This job has no pull request.")?;
        let account = self.need_account(&job)?;
        let log = self.api.check_log_excerpt(
            Path::new(&job.repo_path),
            &account,
            pr.number,
            &pr.url,
            check,
        )?;
        Ok(tail_excerpt(&log, LOG_LINES, LOG_MAX_BYTES))
    }

    /// Sends a failing check to the job's agent: the check, the end of its log and what to do.
    pub fn send_ci_failure(&self, job_id: &str, check: &str) -> Result<Sent, String> {
        let job = self.jobs.get_job(job_id)?;
        let ci = job.ci.as_ref().ok_or("No checks have been read yet.")?;
        if !ci
            .checks
            .iter()
            .any(|c| c.name == check && c.state == CheckState::Fail)
        {
            return Err(format!("The check '{check}' is not failing."));
        }
        let excerpt = self.check_log(job_id, check).unwrap_or_default();
        let message = ci_failure_message(&job.job_branch, check, &excerpt);
        let delivery = self.jobs.deliver_to_worker(
            job_id,
            &format!("Fix CI: {}", shorten(check, 60)),
            &message,
        );
        if matches!(delivery, Delivery::Assigned { .. }) {
            let (job, ()) = self.jobs.update_pr(job_id, |j| {
                if let Some(ci) = j.ci.as_mut() {
                    ci.sent_to_agent = true;
                }
            })?;
            self.emit_pr(&job);
        }
        Ok(Sent { message, delivery })
    }

    /// Sends the owner's line comments on the job diff to the job's agent.
    pub fn send_diff_comments(
        &self,
        job_id: &str,
        comments: &[DiffComment],
    ) -> Result<Sent, String> {
        if comments.iter().all(|c| c.text.trim().is_empty()) {
            return Err("There are no comments to send.".into());
        }
        let job = self.jobs.get_job(job_id)?;
        let message =
            diff_comments_message(&job.job_branch, waiting_branch(&job).as_deref(), comments);
        let delivery = self
            .jobs
            .deliver_to_worker(job_id, "Address review comments", &message);
        Ok(Sent { message, delivery })
    }

    /// Merges the pull request. Refuses unless it is open and the checks, read again now,
    /// are all green. Only the owner's confirmed click calls this.
    pub fn merge(&self, job_id: &str) -> Result<Job, String> {
        review_gate(&self.jobs.get_job(job_id)?)?;
        let job = self.refresh(job_id)?;
        let _turn = self.lock();
        let pr = job.pr.clone().ok_or("This job has no pull request.")?;
        if pr.state != PrStatus::Open {
            return Err("The pull request is not open.".into());
        }
        if let Some(why) = merge_blocker(job.ci.as_ref()) {
            return Err(why);
        }
        let account = self.need_account(&job)?;
        let repo = Path::new(&job.repo_path);
        self.api.merge_pr(repo, &account, pr.number)?;
        let info = self.api.get_pr(repo, &account, pr.number, &pr.url)?;
        let (job, ()) = self.jobs.update_pr(job_id, |j| {
            if let Some(p) = j.pr.as_mut() {
                p.state = info.state;
                p.unreadable = None;
                p.dismissed = false;
            }
        })?;
        self.emit_pr(&job);
        Ok(job)
    }

    /// The job branch against the repository's base, for the review diff.
    pub fn job_diff(&self, job_id: &str) -> Result<DiffResult, String> {
        let job = self.jobs.get_job(job_id)?;
        let repo = Path::new(&job.repo_path);
        let (_, base_ref) = base_branch(repo);
        let range = format!("{base_ref}...refs/heads/{}", job.job_branch);
        let out = run_git(repo, ["diff", "--no-color", "--no-ext-diff", &range])?;
        if !out.success() {
            return Err(out.combined_error());
        }
        let mut diff = out.stdout;
        let truncated = diff.len() > MAX_DIFF_BYTES;
        if truncated {
            let mut cut = MAX_DIFF_BYTES;
            while !diff.is_char_boundary(cut) {
                cut -= 1;
            }
            diff.truncate(cut);
        }
        let base_commit = run_git(repo, ["merge-base", &base_ref, &job.job_branch])
            .ok()
            .filter(|o| o.success())
            .map(|o| o.stdout.trim().to_string());
        Ok(DiffResult {
            is_repo: true,
            base_label: base_ref,
            base_commit,
            diff,
            truncated,
        })
    }

    /// Open pull requests that have not been dismissed, so the poller stops watching dismissed ones.
    /// Called by `ensure_poller` and `setup` without modifying `orchestrator/engine.rs`.
    pub(crate) fn watched_open_prs(&self) -> Vec<Job> {
        self.jobs
            .jobs_with_open_pr()
            .into_iter()
            .filter(|j| j.pr.as_ref().is_some_and(|p| !p.dismissed))
            .collect()
    }

    /// Starts the 30 second poll of open pull requests if it is not running. It looks at
    /// every open, non-dismissed PR each round and ends when none is left (a new PR or manual
    /// refresh starts it again). A thread rather than a tokio task: the crate has no direct
    /// tokio dependency.
    pub fn ensure_poller(&self) {
        if self.polling.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = self.clone();
        std::thread::spawn(move || {
            loop {
                let open = this.watched_open_prs();
                if open.is_empty() {
                    this.polling.store(false, Ordering::SeqCst);
                    // A PR opened between the check and the flag reset must not go unwatched.
                    if this.watched_open_prs().is_empty()
                        || this.polling.swap(true, Ordering::SeqCst)
                    {
                        return;
                    }
                    continue;
                }
                for job in open {
                    let refreshed = crate::guard::caught("a pull request check", || {
                        this.refresh(&job.id).map(|_| ())
                    });
                    if let Some(Err(e)) = refreshed {
                        eprintln!("[github] couldn't refresh checks of job {}: {e}", job.id);
                    }
                }
                std::thread::sleep(POLL_INTERVAL);
            }
        });
    }
}

/// Why the PR cannot be merged yet, from the latest checks; `None` when it can.
pub fn merge_blocker(ci: Option<&CiSummary>) -> Option<String> {
    let Some(ci) = ci else {
        return Some("The checks have not been read yet.".into());
    };
    match ci.overall {
        CiOverall::Passing => None,
        CiOverall::None => Some("No checks have reported yet.".into()),
        CiOverall::Failing => Some(match first_failing(ci) {
            Some(c) => format!("A check is failing: {}.", c.name),
            None => "A check is failing.".into(),
        }),
        CiOverall::Running => Some("Checks are still running.".into()),
    }
}

/// The base branch of the repository: the PR's target and the ref the diff is read against.
/// Follows `origin/HEAD` when it is set, otherwise `main`.
pub fn base_branch(repo: &Path) -> (String, String) {
    let exists =
        |r: &str| run_git(repo, ["rev-parse", "--verify", "--quiet", r]).is_ok_and(|o| o.success());
    if let Ok(o) = run_git(
        repo,
        ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    ) && o.success()
    {
        let full = o.stdout.trim().to_string();
        if let Some(name) = full.strip_prefix("origin/")
            && exists(&full)
        {
            return (name.to_string(), full);
        }
    }
    ("main".to_string(), "main".to_string())
}

/// The PR text: what the job did, from its summary and the tasks that were merged.
pub fn build_body(job: &Job) -> String {
    let mut body = String::from("## Summary\n\n");
    let summary = job.summary.as_deref().map(str::trim).unwrap_or("");
    body.push_str(if summary.is_empty() {
        job.goal.trim()
    } else {
        summary
    });
    let done: Vec<_> = job
        .tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Done)
        .collect();
    if !done.is_empty() {
        body.push_str("\n\n## Changes\n\n");
        for task in done {
            let note = task
                .summary
                .as_deref()
                .and_then(|s| s.lines().find(|l| !l.trim().is_empty()))
                .map(|l| shorten(l.trim(), 200));
            match note {
                Some(note) => body.push_str(&format!("- **{}**: {note}\n", task.title.trim())),
                None => body.push_str(&format!("- **{}**\n", task.title.trim())),
            }
        }
    }
    body.trim_end().to_string()
}

/// The text sent to the agent for a failing check.
pub fn ci_failure_message(branch: &str, check: &str, excerpt: &str) -> String {
    let mut text = format!(
        "The CI check \"{check}\" failed on the pull request for your branch `{branch}`.\n\n"
    );
    if excerpt.trim().is_empty() {
        text.push_str("No log excerpt was available.\n\n");
    } else {
        text.push_str(&format!(
            "End of its log:\n```\n{}\n```\n\n",
            excerpt.trim_end()
        ));
    }
    text.push_str(&format!(
        "Fix it on the job branch `{branch}`, run the same checks locally, and push again."
    ));
    text
}

/// The text sent to the agent for the owner's diff comments and instructions (a comment without a path). Work that
/// waits in Review is not on the job branch, so the agent is told to start from its branch. The UI shows the same
/// text before it is sent (`src/review/messages.ts`); a test on each side pins it.
pub fn diff_comments_message(
    job_branch: &str,
    task_branch: Option<&str>,
    comments: &[DiffComment],
) -> String {
    let given = || comments.iter().filter(|c| !c.text.trim().is_empty());
    let mut text = if given().all(|c| c.path.is_empty()) {
        given()
            .map(|c| c.text.trim())
            .collect::<Vec<_>>()
            .join("\n\n")
    } else {
        let mut text = format!("Review comments on your changes on `{job_branch}`:\n\n");
        for c in given() {
            let old = if c.side == "old" {
                " (removed line)"
            } else {
                ""
            };
            let place = if c.path.is_empty() {
                String::new()
            } else {
                format!("{}:{}{old}: ", c.path, c.line)
            };
            text.push_str(&format!("- {place}{}\n", c.text.trim()));
            if !c.code.trim().is_empty() {
                text.push_str(&format!("  > {}\n", c.code.trim()));
            }
        }
        text.trim_end().to_string()
    };
    match task_branch {
        Some(branch) => {
            text.push_str(&merge_hint(Some(branch)));
            text.push_str("\nTouch nothing unrelated, run the checks, and commit.");
        }
        None => text.push_str(&format!(
            "\n\nAddress this on the job branch `{job_branch}`, run the checks, and push again."
        )),
    }
    text
}

// ---- Fake for tests --------------------------------------------------------------------------

/// An in-memory GitHub for tests: scriptable PR and check states, and a record of every call.
/// It is only compiled for tests, so no code path of the app can reach it.
#[cfg(test)]
#[derive(Default)]
pub struct FakeGitHub {
    pub calls: Mutex<Vec<String>>,
    pub checks: Mutex<Vec<CiCheck>>,
    pub head_sha: Mutex<String>,
    pub pr_state: Mutex<Option<PrStatus>>,
    pub log: Mutex<String>,
    pub fail_push: AtomicBool,
    pub get_pr_error: Mutex<Option<String>>,
    pub list_checks_error: Mutex<Option<String>>,
}

#[cfg(test)]
impl FakeGitHub {
    pub fn new() -> Arc<Self> {
        let fake = Self::default();
        *fake.head_sha.lock().unwrap_or_else(|e| e.into_inner()) = "sha-1".into();
        Arc::new(fake)
    }

    pub fn set_checks(&self, checks: Vec<CiCheck>) {
        *self.checks.lock().unwrap_or_else(|e| e.into_inner()) = checks;
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn record(&self, call: String) {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(call);
    }

    fn info(&self) -> PrInfo {
        PrInfo {
            number: 7,
            url: "https://github.com/o/r/pull/7".into(),
            head_sha: self
                .head_sha
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            base: "main".into(),
            state: self
                .pr_state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or(PrStatus::Open),
        }
    }
}

#[cfg(test)]
impl GitHubApi for FakeGitHub {
    fn push_branch(&self, _repo: &Path, branch: &str, account: &str) -> Result<(), String> {
        self.record(format!("push {branch} as {account}"));
        if self.fail_push.load(Ordering::SeqCst) {
            return Err("push rejected".into());
        }
        Ok(())
    }

    fn create_pr(
        &self,
        _repo: &Path,
        account: &str,
        request: &PrRequest,
    ) -> Result<PrInfo, String> {
        self.record(format!(
            "create_pr {} -> {} '{}' as {account}",
            request.head, request.base, request.title
        ));
        *self.pr_state.lock().unwrap_or_else(|e| e.into_inner()) = Some(PrStatus::Open);
        Ok(self.info())
    }

    fn get_pr(
        &self,
        repo: &Path,
        _account: &str,
        number: u64,
        url: &str,
    ) -> Result<PrInfo, String> {
        let (_cwd, target) = pr_read_target(repo, number, url)?;
        self.record(format!("get_pr {target}"));
        if let Some(err) = self
            .get_pr_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(err);
        }
        Ok(self.info())
    }

    fn list_checks(
        &self,
        repo: &Path,
        _account: &str,
        number: u64,
        url: &str,
    ) -> Result<Vec<CiCheck>, String> {
        let (_cwd, target) = pr_read_target(repo, number, url)?;
        self.record(format!("list_checks {target}"));
        if let Some(err) = self
            .list_checks_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(err);
        }
        Ok(self
            .checks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn check_log_excerpt(
        &self,
        repo: &Path,
        _account: &str,
        number: u64,
        url: &str,
        check: &str,
    ) -> Result<String, String> {
        let (_cwd, target) = pr_read_target(repo, number, url)?;
        self.record(format!("log {target} {check}"));
        Ok(self.log.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    fn merge_pr(&self, _repo: &Path, account: &str, number: u64) -> Result<(), String> {
        self.record(format!("merge {number} as {account}"));
        *self.pr_state.lock().unwrap_or_else(|e| e.into_inner()) = Some(PrStatus::Merged);
        Ok(())
    }
}

// ---- Tauri commands -------------------------------------------------------------------------

/// Builds the service for the app and starts watching open pull requests from earlier sessions.
pub fn setup(app: &AppHandle, jobs: OrchestratorState, notice: NoticeHook) -> GitHub {
    let emitter = app.clone();
    let settings = app.clone();
    let github = GitHub::new(
        Arc::new(GhCli),
        jobs,
        Arc::new(move |repo: &str| {
            settings
                .state::<StoreState>()
                .get_settings()
                .github_accounts
                .get(&repo_key(repo))
                .cloned()
        }),
        Arc::new(move |event| {
            let _ = emitter.emit(crate::orchestrator::JOB_EVENT_NAME, &event);
        }),
        notice,
    );
    if !github.watched_open_prs().is_empty() {
        github.ensure_poller();
    }
    github
}

/// The GitHub account set for a repository folder, if any.
#[tauri::command]
pub fn get_github_account(store: State<'_, StoreState>, repo_path: String) -> Option<String> {
    store
        .get_settings()
        .github_accounts
        .get(&repo_key(&repo_path))
        .cloned()
}

/// Sets (or, with an empty name, clears) the GitHub account of a repository folder. Stores
/// the account name only; the token stays with `gh`.
#[tauri::command]
pub fn set_github_account(
    store: State<'_, StoreState>,
    repo_path: String,
    account: String,
) -> Result<BTreeMap<String, String>, String> {
    let key = repo_key(&repo_path);
    if key.is_empty() {
        return Err("Choose a repository folder.".into());
    }
    let account = account.trim().to_string();
    if !account.is_empty() && !valid_account(&account) {
        return Err(
            "A GitHub account name has letters, digits and hyphens only, up to 39 characters."
                .into(),
        );
    }
    let mut settings = store.get_settings();
    if account.is_empty() {
        settings.github_accounts.remove(&key);
    } else {
        settings.github_accounts.insert(key, account);
    }
    Ok(store.save_settings(settings)?.github_accounts)
}

#[tauri::command]
pub fn build_pr_draft(github: State<'_, GitHub>, job_id: String) -> Result<PrDraft, String> {
    github.draft(&job_id)
}

#[tauri::command]
pub fn create_pr(
    github: State<'_, GitHub>,
    job_id: String,
    title: String,
    body: String,
) -> Result<Job, String> {
    github.create_pr(&job_id, &title, &body)
}

#[tauri::command]
pub fn refresh_pr_checks(github: State<'_, GitHub>, job_id: String) -> Result<Job, String> {
    github.refresh(&job_id)
}

/// Hides an unreadable pull request from Home, Needs you and the poller (T-166).
/// Refused while the pull request is readable; cleared by a successful manual refresh.
#[tauri::command]
pub fn dismiss_unreadable_pr(github: State<'_, GitHub>, job_id: String) -> Result<Job, String> {
    github.dismiss_unreadable(&job_id)
}

#[tauri::command]
pub fn pr_check_log(
    github: State<'_, GitHub>,
    job_id: String,
    check: String,
) -> Result<String, String> {
    github.check_log(&job_id, &check)
}

#[tauri::command]
pub fn send_ci_failure_to_worker(
    github: State<'_, GitHub>,
    job_id: String,
    check_name: String,
) -> Result<Sent, String> {
    github.send_ci_failure(&job_id, &check_name)
}

#[tauri::command]
pub fn send_diff_comments_to_worker(
    github: State<'_, GitHub>,
    job_id: String,
    comments: Vec<DiffComment>,
) -> Result<Sent, String> {
    github.send_diff_comments(&job_id, &comments)
}

/// Merges the job's pull request. Owner only: not a hub tool, and it refuses unless the
/// checks read now are all green.
#[tauri::command]
pub fn merge_pr(github: State<'_, GitHub>, job_id: String) -> Result<Job, String> {
    github.merge(&job_id)
}

#[tauri::command]
pub fn job_diff(github: State<'_, GitHub>, job_id: String) -> Result<DiffResult, String> {
    github.job_diff(&job_id)
}
