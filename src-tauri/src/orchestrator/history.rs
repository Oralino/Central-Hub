//! Job history on disk (T-043): one JSON snapshot per build job in `<app data>/jobs/<id>.json`,
//! so the Jobs list, timeline and results survive a restart. Snapshots are written atomically
//! (temp file, rename, read back) whenever a job, task or agent changes. A job that was still
//! running when the hub closed is loaded as failed: its processes died with their Job Objects,
//! so nothing is resumed. Worktrees and branches are never touched here.

use std::path::{Path, PathBuf};

use super::model::{AgentStatus, Job, JobStatus, TaskStatus};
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

/// Turns a job that was still running into a failed one. Returns whether it changed.
pub fn mark_interrupted(job: &mut Job, now: u64) -> bool {
    if job.status.is_terminal() {
        return false;
    }
    job.status = JobStatus::Failed;
    job.error = Some(INTERRUPTED.into());
    job.updated_at = now;
    for task in &mut job.tasks {
        if matches!(task.status, TaskStatus::Queued | TaskStatus::Running) {
            task.status = TaskStatus::Failed;
            task.summary = Some("Stopped when the hub closed".into());
            task.updated_at = now;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrator::model::{AgentState, Task};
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
            created_at,
            updated_at: created_at,
        }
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
        assert_eq!(interrupted.agents[0].status, AgentStatus::Cancelled);
        assert_eq!(interrupted.agents[0].current_task_id, None);
        assert_eq!(history.load().jobs[0], *interrupted);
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
