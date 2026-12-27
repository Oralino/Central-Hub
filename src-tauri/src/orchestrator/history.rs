//! Job history on disk (T-043): one JSON snapshot per build job in `<app data>/jobs/<id>.json`,
//! so the Jobs list, timeline and results survive a restart. Snapshots are written atomically
//! (temp file, rename, read back) whenever a job, task or agent changes. A job that was still
//! running when the hub closed is loaded as failed: its processes died with their Job Objects,
//! so nothing is resumed. A job that was blocked on the owner (T-090) stays blocked, so the
//! question isn't lost, and can be cancelled. Worktrees and branches are never touched here.

use std::path::{Path, PathBuf};

use super::model::{AgentStatus, Blocked, Job, JobStatus, TaskStatus};
use super::review::gate_block;
use crate::store::io::{quarantine_corrupt, write_atomic_verified};

/// How many finished jobs are kept; older snapshots are deleted at startup.
pub const KEEP_JOBS: usize = 200;

/// Shown on a job that was running when the hub closed.
pub const INTERRUPTED: &str = "The hub closed while this job was running. Its job branch and any merged work are kept; start a new job to continue.";

pub struct JobHistory {
    dir: PathBuf,
}

/// What `load` found: jobs newest first, and one line per file it couldn't read.
pub struct LoadedJobs {
    pub jobs: Vec<Job>,
    pub warnings: Vec<String>,
}

impl JobHistory {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn path_for(&self, job_id: &str) -> Option<PathBuf> {
        valid_job_id(job_id).then(|| self.dir.join(format!("{job_id}.json")))
    }

    /// Writes the job's snapshot. A failure is returned for logging; the job goes on.
    pub fn save(&self, job: &Job) -> Result<(), String> {
        let path = self
            .path_for(&job.id)
            .ok_or_else(|| format!("unexpected job id '{}'", job.id))?;
        let bytes = serde_json::to_vec_pretty(job).map_err(|e| format!("encode job: {e}"))?;
        write_atomic_verified(&path, &bytes)
    }

    /// Reads every snapshot, newest first. Running jobs come back failed (see `INTERRUPTED`)
    /// and are saved that way; jobs past `KEEP_JOBS` are deleted. A file that doesn't parse
    /// is moved aside as `.bad` and reported, never shown as a job.
    pub fn load(&self) -> LoadedJobs {
        let mut jobs = Vec::new();
        let mut warnings = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return LoadedJobs { jobs, warnings };
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(stem) = json_stem(&path) else {
                continue;
            };
            match std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| serde_json::from_slice::<Job>(&b).map_err(|e| e.to_string()))
            {
                Ok(job) if job.id == stem => jobs.push(job),
                Ok(_) | Err(_) => {
                    quarantine_corrupt(&path);
                    warnings.push(format!(
                        "A saved job couldn't be read and was set aside: {stem}.json"
                    ));
                }
            }
        }
        jobs.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.id.cmp(&a.id))
        });

        for old in jobs.split_off(jobs.len().min(KEEP_JOBS)) {
            if let Some(path) = self.path_for(&old.id) {
                let _ = std::fs::remove_file(path);
            }
        }
        for job in &mut jobs {
            if mark_interrupted(job, crate::orchestrator::model::now_secs())
                && let Err(e) = self.save(job)
            {
                warnings.push(format!("Couldn't update saved job {}: {e}", job.id));
            }
        }
        LoadedJobs { jobs, warnings }
    }
}

/// Job ids are `<unix secs>-<counter>`; anything else is never used as a file name.
fn valid_job_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_digit() || c == '-')
}

fn json_stem(path: &Path) -> Option<String> {
    if path.extension()? != "json" {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    valid_job_id(stem).then(|| stem.to_string())
}

/// Added once to the reason of a blocked job (and its blocked tasks) that was loaded after
/// the hub closed: the question is still the owner's, but the agent that asked is gone.
pub const BLOCKED_RESTART_NOTE: &str =
    " The hub closed, so the agent stopped; cancel the job or start a new one.";

/// Turns a job that was still running into a failed one. A blocked job (T-090) stays blocked
/// with its reason, so the owner still sees what it waits for; its agents stop and its
/// running or queued tasks fail as for any interrupted job. Returns whether it changed.
pub fn mark_interrupted(job: &mut Job, now: u64) -> bool {
    if job.status.is_terminal() {
        return false;
    }
    if job.status == JobStatus::Blocked {
        return keep_blocked(job, now);
    }
    // A job saved before review and QA prompted the owner (or while it was running) that idles
    // on the gate with a task in Review: it waits for the owner too, so it is not failed.
    if let Some((kind, reason)) = gate_block(job) {
        job.status = JobStatus::Blocked;
        job.blocked = Some(Blocked {
            kind,
            reason,
            since: now,
        });
        job.updated_at = now;
        keep_blocked(job, now);
        return true;
    }
    job.blocked = None;
    job.status = JobStatus::Failed;
    job.error = Some(INTERRUPTED.into());
    job.updated_at = now;
    for task in &mut job.tasks {
        if matches!(task.status, TaskStatus::Queued | TaskStatus::Running) {
            task.status = TaskStatus::Failed;
            task.summary = Some("Stopped when the hub closed".into());
            task.updated_at = now;
            task.end_run(now);
        }
    }
    for agent in &mut job.agents {
        if matches!(agent.status, AgentStatus::Idle | AgentStatus::Running) {
            agent.status = AgentStatus::Cancelled;
            agent.current_task_id = None;
        }
    }
    true
}

/// Loads a job that was blocked when the hub closed: stays blocked, agents stop, tasks that
/// were not waiting for the owner fail, and the reasons say the agent is gone (once).
fn keep_blocked(job: &mut Job, now: u64) -> bool {
    let mut changed = false;
    let mut note = |blocked: &mut Option<crate::orchestrator::model::Blocked>| {
        if let Some(b) = blocked
            && !b.reason.ends_with(BLOCKED_RESTART_NOTE)
        {
            b.reason.push_str(BLOCKED_RESTART_NOTE);
            changed = true;
        }
    };
    note(&mut job.blocked);
    for task in &mut job.tasks {
        if task.status == TaskStatus::Blocked {
            note(&mut task.blocked);
        }
    }
    for task in &mut job.tasks {
        if matches!(task.status, TaskStatus::Queued | TaskStatus::Running) {
            task.status = TaskStatus::Failed;
            task.summary = Some("Stopped when the hub closed".into());
            task.updated_at = now;
            task.end_run(now);
            changed = true;
        }
    }
    for agent in &mut job.agents {
        if matches!(agent.status, AgentStatus::Idle | AgentStatus::Running) {
            agent.status = AgentStatus::Cancelled;
            agent.current_task_id = None;
            changed = true;
        }
    }
    if changed {
        job.updated_at = now;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrator::model::{AgentState, BlockKind, Blocked, Task};
    use crate::providers::Usage;

    fn job(id: &str, created_at: u64, status: JobStatus) -> Job {
        Job {
            id: id.into(),
            title: "t".into(),
            goal: "g".into(),
            repo_path: "C:/repo".into(),
            job_branch: format!("hub/job-{id}"),
            status,
            roster_name: None,
            orchestrator_model: "m".into(),
            tasks: vec![Task {
                id: "task-1".into(),
                title: "a".into(),
                description: "b".into(),
                assignee_id: "w1".into(),
                assignee_role: "Builder".into(),
                status: TaskStatus::Running,
                branch: None,
                worktree_path: None,
                summary: None,
                review_note: None,
                merged_commit: None,
                usage: Usage::default(),
                api_cost_usd: 0.0,
                blocked: None,
                routed_by: None,
                held: false,
                takeoverable: false,
                ended_at: None,
                created_at,
                updated_at: created_at,
            }],
            agents: vec![AgentState {
                id: "w1".into(),
                role: "Builder".into(),
                provider: "mock".into(),
                model: "m".into(),
                status: AgentStatus::Running,
                current_task_id: Some("task-1".into()),
                usage: Usage::default(),
                api_cost_usd: 0.0,
            }],
            total_usage: Usage::default(),
            api_cost_usd: 0.0,
            summary: None,
            error: None,
            chat_id: None,
            blocked: None,
            pr: None,
            ci: None,
            review: None,
            created_at,
            updated_at: created_at,
        }
    }

    /// A job blocked on `task-1` (waiting for approval) with a second, running task.
    fn blocked_job(id: &str, created_at: u64) -> Job {
        let mut j = job(id, created_at, JobStatus::Blocked);
        let why = Blocked {
            kind: BlockKind::Approval,
            reason: "Run `git push`".into(),
            since: created_at + 5,
        };
        j.blocked = Some(why.clone());
        j.tasks[0].status = TaskStatus::Blocked;
        j.tasks[0].blocked = Some(why);
        let mut second = j.tasks[0].clone();
        second.id = "task-2".into();
        second.status = TaskStatus::Running;
        second.blocked = None;
        j.tasks.push(second);
        j
    }

    #[test]
    fn saves_and_loads_newest_first_and_fails_interrupted_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let history = JobHistory::new(dir.path().to_path_buf());
        let mut done = job("100-1", 100, JobStatus::Completed);
        done.tasks[0].status = TaskStatus::Done;
        history.save(&done).unwrap();
        history
            .save(&job("200-2", 200, JobStatus::Running))
            .unwrap();

        let loaded = history.load();
        assert!(loaded.warnings.is_empty());
        let ids: Vec<&str> = loaded.jobs.iter().map(|j| j.id.as_str()).collect();
        assert_eq!(ids, ["200-2", "100-1"]);
        assert_eq!(loaded.jobs[1], done);

        let interrupted = &loaded.jobs[0];
        assert_eq!(interrupted.status, JobStatus::Failed);
        assert_eq!(interrupted.error.as_deref(), Some(INTERRUPTED));
        assert_eq!(interrupted.tasks[0].status, TaskStatus::Failed);
        assert_eq!(
            interrupted.tasks[0].ended_at,
            Some(interrupted.tasks[0].updated_at)
        );
        assert_eq!(interrupted.agents[0].status, AgentStatus::Cancelled);
        assert_eq!(interrupted.agents[0].current_task_id, None);
        assert_eq!(history.load().jobs[0], *interrupted);
    }

    #[test]
    fn the_end_of_a_run_is_noted_once_and_old_snapshots_load_without_it() {
        let mut task = job("100-1", 100, JobStatus::Running).tasks.remove(0);
        let mut old = serde_json::to_value(&task).unwrap();
        old.as_object_mut().unwrap().remove("endedAt");
        assert_eq!(serde_json::from_value::<Task>(old).unwrap().ended_at, None);

        task.end_run(150);
        task.end_run(900);
        assert_eq!(task.ended_at, Some(150));
    }

    #[test]
    fn a_blocked_job_survives_a_restart_and_keeps_its_reason() {
        let dir = tempfile::tempdir().unwrap();
        let history = JobHistory::new(dir.path().to_path_buf());
        let original = blocked_job("100-1", 100);
        history.save(&original).unwrap();

        // The snapshot round-trips untouched.
        let bytes = std::fs::read(dir.path().join("100-1.json")).unwrap();
        assert_eq!(serde_json::from_slice::<Job>(&bytes).unwrap(), original);
        assert!(String::from_utf8_lossy(&bytes).contains(r#""status": "blocked""#));

        let loaded = history.load();
        assert!(loaded.warnings.is_empty());
        let job = &loaded.jobs[0];
        assert_eq!(job.status, JobStatus::Blocked);
        let why = job.blocked.as_ref().unwrap();
        assert_eq!(why.kind, BlockKind::Approval);
        assert_eq!(why.since, 105);
        assert_eq!(why.reason, format!("Run `git push`{BLOCKED_RESTART_NOTE}"));
        // The blocked task keeps its block; the one that was only running fails.
        assert_eq!(job.tasks[0].status, TaskStatus::Blocked);
        assert!(
            job.tasks[0]
                .blocked
                .as_ref()
                .unwrap()
                .reason
                .ends_with(BLOCKED_RESTART_NOTE)
        );
        assert_eq!(job.tasks[1].status, TaskStatus::Failed);
        assert_eq!(job.agents[0].status, AgentStatus::Cancelled);
        assert_eq!(job.agents[0].current_task_id, None);
    }

    #[test]
    fn loading_a_blocked_job_twice_adds_the_note_once() {
        let dir = tempfile::tempdir().unwrap();
        let history = JobHistory::new(dir.path().to_path_buf());
        history.save(&blocked_job("100-1", 100)).unwrap();
        let first = history.load().jobs.remove(0);
        let second = history.load().jobs.remove(0);
        assert_eq!(first, second);
        let reason = &second.blocked.as_ref().unwrap().reason;
        assert_eq!(reason.matches(BLOCKED_RESTART_NOTE).count(), 1);
        let mut again = second.clone();
        assert!(!mark_interrupted(&mut again, 999));
        assert_eq!(again, second);
    }

    #[test]
    fn a_snapshot_from_before_blocked_existed_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let history = JobHistory::new(dir.path().to_path_buf());
        history
            .save(&job("100-1", 100, JobStatus::Completed))
            .unwrap();
        // Remove the new fields, as an older hub wrote the file.
        let path = dir.path().join("100-1.json");
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        value.as_object_mut().unwrap().remove("blocked");
        value["tasks"][0].as_object_mut().unwrap().remove("blocked");
        std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();

        let loaded = history.load();
        assert!(loaded.warnings.is_empty());
        assert_eq!(loaded.jobs[0].blocked, None);
        assert_eq!(loaded.jobs[0].tasks[0].blocked, None);
    }

    #[test]
    fn a_corrupt_file_is_set_aside_and_odd_names_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let history = JobHistory::new(dir.path().to_path_buf());
        history
            .save(&job("100-1", 100, JobStatus::Completed))
            .unwrap();
        std::fs::write(dir.path().join("300-3.json"), b"{ not json").unwrap();
        std::fs::write(dir.path().join("notes.json"), b"{}").unwrap();
        std::fs::write(dir.path().join("400-4.txt"), b"{}").unwrap();

        let loaded = history.load();
        assert_eq!(loaded.jobs.len(), 1);
        assert_eq!(loaded.warnings.len(), 1);
        assert!(loaded.warnings[0].contains("300-3.json"));
        assert!(!dir.path().join("300-3.json").exists());
        assert!(dir.path().join("notes.json").exists());
        assert!(
            history
                .save(&job("../evil", 1, JobStatus::Completed))
                .is_err()
        );
    }

    #[test]
    fn only_the_newest_jobs_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let history = JobHistory::new(dir.path().to_path_buf());
        for i in 0..(KEEP_JOBS as u64 + 3) {
            history
                .save(&job(&format!("{i}-1"), i, JobStatus::Completed))
                .unwrap();
        }
        let loaded = history.load();
        assert_eq!(loaded.jobs.len(), KEEP_JOBS);
        assert_eq!(loaded.jobs.last().unwrap().id, "3-1");
        assert!(!dir.path().join("0-1.json").exists());
        assert!(dir.path().join("3-1.json").exists());
    }
}
