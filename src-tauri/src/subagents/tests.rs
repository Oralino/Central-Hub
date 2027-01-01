//! Subagents registry tests (T-130): the owner's limits, queueing, the budget, stopping, and
//! what goes back to the parent, with a scripted launcher in place of the real CLIs.

use std::sync::mpsc::{Sender, channel};

use super::*;
use crate::store::model::{AgentSpec, HarnessKind, ProviderKind, RoleKind};
use crate::usage::{BillingKind, RunMeter};

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

type Senders = Arc<Mutex<HashMap<String, Sender<ProviderEvent>>>>;

type Resumes = Arc<Mutex<Vec<(Option<String>, Option<Effort>)>>>;

struct Harness {
    subs: Subagents,
    launches: Arc<Mutex<Vec<(String, PathBuf, bool)>>>,
    prompts: Arc<Mutex<Vec<String>>>,
    /// The session and effort of each launch.
    resumes: Resumes,
    /// The tokens each launch's session already held.
    histories: Arc<Mutex<Vec<u64>>>,
    worktrees: Arc<Mutex<Vec<String>>>,
    discarded: Arc<Mutex<Vec<PathBuf>>>,
    merges: Arc<Mutex<Vec<(String, PathBuf, String)>>>,
    /// Branches whose merge the owner has undone in the folder.
    undone: Arc<Mutex<Vec<String>>>,
    /// Live runs by model key + count, so a test can feed each one.
    runs: Senders,
    emitted: Arc<Mutex<Vec<(String, Value)>>>,
    settings: Arc<Mutex<SubagentSettings>>,
    team: Arc<Mutex<RosterPreset>>,
    /// Messages put into running members: (session, text).
    steered: Arc<Mutex<Vec<(String, String)>>>,
    /// Whether the fake tools take such a message.
    steerable: Arc<AtomicBool>,
    quotas: Arc<Mutex<Vec<crate::usage::model::ProviderQuota>>>,
    /// When false, `worktree` returns `WorktreeError::NotGitRepo` to test non-git fallback.
    is_git_repo: Arc<std::sync::atomic::AtomicBool>,
    /// What `inspect_worktree` returns for a failed writer's worktree.
    inspection: Arc<Mutex<WorktreeInspection>>,
    /// Merges the fake merge refuses before it works again.
    fail_merges: Arc<std::sync::atomic::AtomicUsize>,
    _dir: tempfile::TempDir,
}

fn model(key: &str) -> SubagentModel {
    SubagentModel {
        key: key.into(),
        label: format!("Label {key}"),
        provider: "p".into(),
        group: "g".into(),
        pays_from: "plan".into(),
        unavailable: None,
        running: true,
    }
}

/// A team with a writer, a reviewer and a QA member on every model of the fake catalog, named
/// `<model key>/<role>`; the paid ones are off for chats, as they are by default.
fn everyone() -> RosterPreset {
    let models = [
        (ProviderKind::ClaudeCode, "sonnet", "claude:sonnet"),
        (ProviderKind::Antigravity, "gemini", "agy:gemini"),
        (ProviderKind::Ollama, "a", "local:ollama:a"),
        (ProviderKind::Ollama, "b", "local:ollama:b"),
        (ProviderKind::AnthropicApi, "x", "api:anthropic:x"),
    ];
    let kinds = [
        (RoleKind::Writer, "writer"),
        (RoleKind::Reviewer, "reviewer"),
        (RoleKind::Qa, "qa"),
    ];
    RosterPreset {
        id: "everyone".into(),
        name: "Everyone".into(),
        built_in: false,
        agents: models
            .iter()
            .flat_map(|(provider, model, key)| {
                kinds.iter().map(move |(kind, word)| AgentSpec {
                    id: format!("{key}/{word}"),
                    role: format!("Name {key}/{word}"),
                    role_kind: Some(*kind),
                    provider: *provider,
                    model: model.to_string(),
                    effort: None,
                    harness: HarnessKind::Native,
                    count: 16,
                    use_in_chats: None,
                })
            })
            .collect(),
    }
}

fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    harness_in(dir)
}

fn harness_in(dir: tempfile::TempDir) -> Harness {
    let runs: Senders = Default::default();
    let emitted: Arc<Mutex<Vec<(String, Value)>>> = Default::default();
    let settings = Arc::new(Mutex::new(SubagentSettings {
        enabled: true,
        ..Default::default()
    }));
    let quotas: Arc<Mutex<Vec<crate::usage::model::ProviderQuota>>> = Default::default();
    let team = Arc::new(Mutex::new(everyone()));
    let tm = team.clone();
    let steered: Arc<Mutex<Vec<(String, String)>>> = Default::default();
    let steerable = Arc::new(AtomicBool::new(true));
    let (sd, sb) = (steered.clone(), steerable.clone());
    let is_git_repo = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let inspection = Arc::new(Mutex::new(WorktreeInspection {
        has_changes: true,
        summary: " M src/a.ts\n 1 file changed, 3 insertions(+)".into(),
    }));
    let (r, e, s, q) = (
        runs.clone(),
        emitted.clone(),
        settings.clone(),
        quotas.clone(),
    );
    let launches: Arc<Mutex<Vec<(String, PathBuf, bool)>>> = Default::default();
    let prompts: Arc<Mutex<Vec<String>>> = Default::default();
    let resumes: Resumes = Default::default();
    let rs = resumes.clone();
    let histories: Arc<Mutex<Vec<u64>>> = Default::default();
    let hs = histories.clone();
    let worktrees: Arc<Mutex<Vec<String>>> = Default::default();
    let discarded: Arc<Mutex<Vec<PathBuf>>> = Default::default();
    let merges: Arc<Mutex<Vec<(String, PathBuf, String)>>> = Default::default();
    let fail_merges: Arc<std::sync::atomic::AtomicUsize> = Default::default();
    let undone: Arc<Mutex<Vec<String>>> = Default::default();
    let un = undone.clone();
    let (l, pr, w, dc, mg, fm, git, insp) = (
        launches.clone(),
        prompts.clone(),
        worktrees.clone(),
        discarded.clone(),
        merges.clone(),
        fail_merges.clone(),
        is_git_repo.clone(),
        inspection.clone(),
    );
    let subs = Subagents::with(
        dir.path().to_path_buf(),
        Box::new(move || s.lock().unwrap().clone()),
        Box::new(move |id| (id != Some(team::NO_TEAM)).then(|| tm.lock().unwrap().clone())),
        Box::new(|| {
            [
                "claude:sonnet",
                "agy:gemini",
                "local:ollama:a",
                "local:ollama:b",
                "api:anthropic:x",
            ]
            .into_iter()
            .map(model)
            .collect()
        }),
        Box::new(move || q.lock().unwrap().clone()),
        Box::new(move |spec| {
            let m = &spec.model;
            let write = spec.job == Job::Write;
            assert_eq!(write, !spec.prompt.contains("read only"));
            l.lock()
                .unwrap()
                .push((m.key.clone(), spec.cwd.clone(), write));
            pr.lock().unwrap().push(spec.prompt.clone());
            rs.lock().unwrap().push((spec.resume.clone(), spec.effort));
            hs.lock().unwrap().push(spec.history);
            let (tx, rx) = channel();
            let mut map = r.lock().unwrap();
            let name = format!(
                "{}#{}",
                m.key,
                NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            );
            // The map holds the only sender, so the stream closes when the test or a cancel
            // takes it out, as a real run's does when its process tree ends.
            map.insert(name.clone(), tx);
            let r2 = r.clone();
            Ok(Launched {
                task: RunningTask::new(
                    rx,
                    Box::new(move || {
                        if let Some(tx) = r2.lock().unwrap().remove(&name) {
                            let _ = tx.send(ProviderEvent::Cancelled);
                        }
                    }),
                ),
                meter: RunMeter::new("p", "m", BillingKind::Plan, false),
                hold: None,
                rules: Vec::new(),
                steer: Some(Arc::new({
                    let (sd, sb) = (sd.clone(), sb.clone());
                    move |session: &str, text: &str| {
                        let ok = sb.load(Ordering::SeqCst);
                        if ok {
                            sd.lock().unwrap().push((session.into(), text.into()));
                        }
                        ok
                    }
                })),
            })
        }),
        Box::new(move |name, payload| e.lock().unwrap().push((name.into(), payload))),
        Box::new(|_, _| {}),
        Box::new(move |_folder, title| {
            if !git.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(WorktreeError::NotGitRepo);
            }
            let n = w.lock().unwrap().len();
            w.lock().unwrap().push(title.to_string());
            Ok((
                PathBuf::from(format!("C:/wt/{n}")),
                format!("hub/w{n}"),
                "a".repeat(40),
            ))
        }),
        Box::new(move |_path, _start| insp.lock().unwrap().clone()),
        Box::new(move |path, folder, start| {
            if fm.load(std::sync::atomic::Ordering::SeqCst) > 0 {
                fm.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                return Err("the patch doesn't apply".into());
            }
            mg.lock()
                .unwrap()
                .push((path.to_string(), folder.to_path_buf(), start.to_string()));
            Ok("merged".into())
        }),
        Box::new(move |_folder, _start, branch| un.lock().unwrap().iter().any(|b| b == branch)),
        Box::new(move |path| dc.lock().unwrap().push(path.to_path_buf())),
    );
    Harness {
        subs,
        launches,
        prompts,
        resumes,
        histories,
        worktrees,
        discarded,
        merges,
        undone,
        runs,
        emitted,
        settings,
        team,
        steered,
        steerable,
        quotas,
        is_git_repo,
        inspection,
        fail_merges,
        _dir: dir,
    }
}

impl Harness {
    fn parent(&self, run: &str, token: &str) {
        self.parent_in(run, token, PermissionMode::AcceptEdits, Tool::ClaudeCode);
    }

    fn parent_in(&self, run: &str, token: &str, mode: PermissionMode, tool: Tool) {
        self.subs.open_parent(
            run,
            token,
            PathBuf::from("C:/repo"),
            tool,
            mode,
            Some(format!("chat-{run}")),
            vec![format!("chat-{run}")],
            None,
        );
    }

    fn parent_chat(&self, run: &str, token: &str, chat_id: Option<&str>, budget_ids: Vec<String>) {
        self.subs.open_parent(
            run,
            token,
            PathBuf::from("C:/repo"),
            Tool::ClaudeCode,
            PermissionMode::AcceptEdits,
            chat_id.map(str::to_string),
            budget_ids,
            None,
        );
    }

    fn start(&self, token: &str, model: &str) -> Result<String, String> {
        self.subs.call(
            token,
            "hub_start_subagent",
            &json!({ "member": format!("{model}/reviewer"), "task": "Review src/a.ts" }),
        )
    }

    fn id_of(text: &str) -> String {
        text.split_whitespace()
            .find(|w| w.starts_with("hub-"))
            .unwrap()
            .to_string()
    }

    /// Sends events to the live run whose name starts with `prefix`, then closes it.
    fn finish(&self, prefix: &str, events: Vec<ProviderEvent>) {
        let tx = {
            let mut map = self.runs.lock().unwrap();
            let name = map.keys().find(|k| k.starts_with(prefix)).cloned().unwrap();
            map.remove(&name).unwrap()
        };
        for e in events {
            tx.send(e).unwrap();
        }
    }

    fn live(&self) -> usize {
        self.runs.lock().unwrap().len()
    }

    fn wait(&self, token: &str, id: &str, secs: u64) -> String {
        self.subs
            .call(
                token,
                "hub_wait_subagent",
                &json!({ "id": id, "timeout_seconds": secs }),
            )
            .unwrap()
    }
}

fn done(text: &str) -> Vec<ProviderEvent> {
    vec![
        ProviderEvent::Started {
            model: "m".into(),
            session_id: "s".into(),
        },
        ProviderEvent::ToolUse {
            tool: "Read".into(),
            detail: "src/a.ts".into(),
            summary: None,
        },
        ProviderEvent::TextDelta {
            text: "Found ".into(),
        },
        ProviderEvent::TextDelta {
            text: "two bugs".into(),
        },
        ProviderEvent::Done {
            response: text.into(),
        },
    ]
}

#[test]
fn a_reviewer_runs_and_its_answer_goes_back_to_the_parent() {
    let h = harness();
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    assert!(valid_sub_id(&id));
    h.finish("agy:gemini", done("Found two bugs: a.ts:3 and a.ts:9"));
    let answer = h.wait("t1", &id, 5);
    assert!(answer.contains("finished"), "{answer}");
    assert!(answer.contains("a.ts:3 and a.ts:9"));
    // The parent's chat got the row, ending as done with the model and role.
    let rows: Vec<Value> = h
        .emitted
        .lock()
        .unwrap()
        .iter()
        .filter(|(n, p)| n == "chat-event" && p["runId"] == "run-1")
        .map(|(_, p)| p["event"].clone())
        .collect();
    let last = rows.last().unwrap();
    assert_eq!(last["kind"], "subagent");
    assert_eq!(last["status"], "done");
    assert_eq!(last["hub"]["role"], "reviewer");
    assert_eq!(last["hub"]["access"], "read");
    assert_eq!(last["activity"], "Read src/a.ts");
    // The tab's log: merged text, seq counts every event, and it was saved.
    let log = h.subs.log(&id).unwrap();
    // 5 events plus 4 row updates (start, Started, ToolUse, end) on the subagent's own stream.
    assert_eq!(log.seq, 9);
    assert!(log.events.iter().any(|e| e["text"] == "Found two bugs"));
    // Saved off the lock, on its own thread.
    let saved = h._dir.path().join(format!("{id}.json"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !saved.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(saved.exists());
}

#[test]
fn an_answer_is_kept_when_the_budget_runs_out_after_it() {
    let h = harness();
    h.settings.lock().unwrap().budget_tokens = 10_000;
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let mut events = done("the answer");
    events.push(ProviderEvent::Usage(crate::providers::Usage {
        input_tokens: 20_000,
        ..Default::default()
    }));
    h.finish("agy:gemini", events);
    let out = h.wait("t1", &id, 5);
    assert!(
        out.contains("finished") && out.contains("the answer"),
        "{out}"
    );
}

#[test]
fn the_team_decides_what_may_start() {
    let h = harness();
    h.parent("run-1", "t1");
    for a in &mut h.team.lock().unwrap().agents {
        match a.id.as_str() {
            "claude:sonnet/reviewer" => a.use_in_chats = Some(false),
            "claude:sonnet/qa" => a.model = "gone".into(),
            _ => {}
        }
    }
    let list = h.subs.call("t1", "hub_list_models", &json!({})).unwrap();
    assert!(list.contains("agy:gemini/reviewer : Name agy:gemini/reviewer, reviewer on Label"));
    assert!(
        !list.contains("claude:sonnet/reviewer"),
        "switched off is hidden"
    );
    assert!(
        !list.contains("api:anthropic:x"),
        "billed members start off"
    );
    // One whose model is gone is named with the reason, apart from those who can work.
    let away = list.split("Can't work right now").nth(1).unwrap();
    assert!(away.contains("Claude Code doesn't list \"gone\""), "{list}");
    for refused in ["claude:sonnet", "api:anthropic:x", "nope"] {
        let e = h.start("t1", refused).unwrap_err();
        assert!(e.contains("no member") && e.contains("hub_list_models"));
    }
    let gone = begin(&h, json!({ "member": "claude:sonnet/qa", "task": "x" })).unwrap_err();
    assert!(gone.contains("can't work right now"), "{gone}");
    h.team
        .lock()
        .unwrap()
        .agents
        .iter_mut()
        .for_each(|a| a.use_in_chats = Some(true));
    assert!(h.start("t1", "api:anthropic:x").is_ok(), "allowed by hand");
    h.finish("api:anthropic:x", done("ok"));
    let writer = h.subs.call(
        "t1",
        "hub_start_subagent",
        &json!({ "member": "agy:gemini/writer", "task": "x" }),
    );
    assert!(writer.is_ok());
    h.settings.lock().unwrap().enabled = false;
    assert!(
        h.start("t1", "agy:gemini")
            .unwrap_err()
            .contains("turned off")
    );
    assert_eq!(h.live(), 1, "only the writer started while it was on");
}

#[test]
fn more_than_the_limit_wait_their_turn() {
    let h = harness();
    h.settings.lock().unwrap().max_running = 1;
    h.parent("run-1", "t1");
    let a = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let second = h.start("t1", "claude:sonnet").unwrap();
    assert!(
        second.contains("is queued") && second.contains("1 of this chat"),
        "{second}"
    );
    let b = Harness::id_of(&second);
    assert_eq!(h.live(), 1);
    assert!(h.wait("t1", &b, 1).contains("waiting for a free slot"));
    h.finish("agy:gemini", done("ok"));
    h.wait("t1", &a, 5);
    // The queued one starts once the first has ended.
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.live() == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.live(), 1);
    h.finish("claude:sonnet", done("ok 2"));
    assert!(h.wait("t1", &b, 5).contains("ok 2"));
}

#[test]
fn only_one_gpu_model_runs_at_a_time_across_chats() {
    let h = harness();
    h.parent("run-1", "t1");
    h.parent("run-2", "t2");
    h.start("t1", "local:ollama:a").unwrap();
    assert!(h.start("t2", "local:ollama:b").unwrap().contains("GPU"));
    h.start("t2", "agy:gemini").unwrap();
    assert_eq!(h.live(), 2, "a cloud model isn't held back by the GPU one");
}

#[test]
fn the_token_budget_stops_running_subagents_and_refuses_new_ones() {
    let h = harness();
    h.settings.lock().unwrap().budget_tokens = 10_000;
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    h.finish(
        "agy:gemini",
        vec![ProviderEvent::Usage(crate::providers::Usage {
            input_tokens: 9_000,
            output_tokens: 2_000,
            ..Default::default()
        })],
    );
    let out = h.wait("t1", &id, 5);
    assert!(out.contains(BUDGET_REASON), "{out}");
    assert!(h.start("t1", "agy:gemini").unwrap_err().contains("budget"));
}

#[test]
fn ending_the_parent_stops_its_subagents_and_its_token() {
    let h = harness();
    h.settings.lock().unwrap().max_running = 1;
    h.parent("run-1", "t1");
    let a = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let b = Harness::id_of(&h.start("t1", "claude:sonnet").unwrap());
    h.subs.parent_ended("run-1");
    assert!(!h.subs.is_parent("t1"));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let st = h.subs.state();
        if st.subs[&a].ended && st.subs[&b].ended {
            assert_eq!(st.subs[&a].info.status, "stopped");
            assert!(st.subs[&b].stop_reason.is_some());
            break;
        }
        drop(st);
        assert!(Instant::now() < deadline, "subagents didn't end");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(h.start("t1", "agy:gemini").is_err());
}

#[test]
fn a_chat_reaches_only_its_own_subagents() {
    let h = harness();
    h.parent("run-1", "t1");
    h.parent("run-2", "t2");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let other = h
        .subs
        .call("t2", "hub_wait_subagent", &json!({ "id": id }))
        .unwrap_err();
    assert!(other.contains("No subagent"));
    assert!(
        h.subs
            .call("t2", "hub_cancel_subagent", &json!({ "id": id }))
            .is_err()
    );
    assert!(h.wait("t1", &id, 1).contains("still running"));
}

#[test]
fn the_owner_can_stop_a_subagent_from_its_tab() {
    let h = harness();
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    assert!(h.subs.cancel_by_owner(&id));
    let out = h.wait("t1", &id, 5);
    assert!(out.contains("Stopped by the owner"), "{out}");
    assert_eq!(h.subs.log(&id).unwrap().subagent.status, "stopped");
    assert!(!h.subs.cancel_by_owner(&id), "already ended");
}

#[test]
fn the_server_lists_four_tools_and_refuses_others() {
    let h = harness();
    h.parent("run-1", "t1");
    let list = server::dispatch(&h.subs, "t1", json!(1), "tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, parent::TOOLS);
    let bad = server::dispatch(
        &h.subs,
        "t1",
        json!(2),
        "tools/call",
        json!({ "name": "rm", "arguments": {} }),
    );
    assert!(bad.get("error").is_some());
    let err = server::dispatch(
        &h.subs,
        "t1",
        json!(3),
        "tools/call",
        json!({ "name": "hub_start_subagent", "arguments": { "model": "x" } }),
    );
    assert_eq!(err["result"]["isError"], true);
}

/// The extension tools (T-211) come with or without the team's, and stop when switched off.
#[test]
fn a_chat_gets_the_extension_tools_by_the_switch() {
    let h = harness();
    let on = Arc::new(AtomicBool::new(true));
    let o = on.clone();
    let _ = h.subs.inner.extensions.set(super::ExtensionTools {
        enabled: Box::new(move || o.load(Ordering::SeqCst)),
        call: Box::new(|who, tool, _| Ok(format!("{tool} for {:?}", who.chat_id))),
    });
    h.parent("run-1", "t1");
    let names = |h: &Harness| -> Vec<String> {
        let l = server::dispatch(&h.subs, "t1", json!(1), "tools/list", json!({}));
        l["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    let call = |h: &Harness, name: &str| {
        let params = json!({ "name": name, "arguments": { "query": "x" } });
        server::dispatch(&h.subs, "t1", json!(2), "tools/call", params)
    };
    assert!(call(&h, "hub_find_extensions").get("error").is_some());
    if let Some(p) = h.subs.state().parents.get_mut("t1") {
        p.has = ToolSets {
            extensions: true,
            ..ToolSets::default()
        };
    }
    assert_eq!(names(&h), crate::extensions::suggest::TOOLS);
    assert!(call(&h, "hub_start_subagent").get("error").is_some());
    let ok = call(&h, "hub_find_extensions");
    assert!(ok.to_string().contains("chat-run-1"), "{ok}");
    on.store(false, Ordering::SeqCst);
    assert_eq!(call(&h, "hub_find_extensions")["result"]["isError"], true);
}

/// T-228: after `hub_use_branch` the reply's subagents start in the new folder, and none starts
/// while the move is under way. A failed move leaves everything as it was.
#[test]
fn a_reply_that_takes_its_own_branch_brings_its_subagents_along() {
    let h = harness();
    h.parent_in("run-1", "t1", PermissionMode::AcceptEdits, Tool::ClaudeCode);
    let subs = h.subs.clone();
    let _ = h.subs.inner.branch.set(BranchTool {
        offer: Box::new(|_| Some(false)),
        call: Box::new(move |who, args| {
            assert_eq!(who.run_id, "run-1");
            assert!(subs.state().parents["t1"].moving);
            match args["branch"].as_str() {
                Some("fix/x") => Ok(("C:/wt/fix-x".into(), "moved".into())),
                _ => Err("no".into()),
            }
        }),
    });
    let before = h.subs.state().parents["t1"].cwd.clone();
    assert!(
        h.subs
            .call("t1", "hub_use_branch", &json!({"branch": "bad"}))
            .is_err()
    );
    assert_eq!(h.subs.state().parents["t1"].cwd, before);
    let said = h
        .subs
        .call("t1", "hub_use_branch", &json!({"branch": "fix/x"}));
    assert_eq!(said.unwrap(), "moved");
    let st = h.subs.state();
    assert_eq!(st.parents["t1"].cwd, std::path::Path::new("C:/wt/fix-x"));
    assert!(!st.parents["t1"].moving);
}

/// Older Claude Code drops a call that sends nothing for 60 s, so its waits are streamed.
#[test]
fn only_a_claude_code_parents_wait_is_streamed() {
    use std::io::{Read, Write};
    let h = harness();
    h.parent_in("run-1", "t1", PermissionMode::AcceptEdits, Tool::ClaudeCode);
    h.parent_in("run-2", "t2", PermissionMode::AcceptEdits, Tool::Codex);
    let server = server::AgentsServer::start(h.subs.clone()).unwrap();
    let post = |token: &str, tool: &str, args: Value| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": tool, "arguments": args } })
        .to_string();
        let mut s = std::net::TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        write!(
            s,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    };
    for (token, streamed) in [("t1", true), ("t2", false)] {
        let id = Harness::id_of(&h.start(token, "agy:gemini").unwrap());
        let out = post(
            token,
            "hub_wait_subagent",
            json!({ "id": id, "timeout_seconds": 1 }),
        );
        assert_eq!(out.contains("text/event-stream"), streamed, "{out}");
        assert!(out.contains("still running"), "{out}");
    }
    let list = post("t1", "hub_list_models", json!({}));
    assert!(list.contains("application/json"), "{list}");
}

#[test]
fn ids_and_saved_logs_are_checked() {
    assert!(valid_sub_id("hub-0123456789ab"));
    assert!(!valid_sub_id("hub-../../x"));
    assert!(!valid_sub_id("run-1"));
    let h = harness();
    assert!(h.subs.log("hub-../x").is_err());
    assert!(h.subs.log("hub-0123456789ab").is_err());
}

#[test]
fn the_suggested_next_message_stays_out_of_the_answer() {
    let h = harness();
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    h.finish(
        "agy:gemini",
        done("Two bugs.\n\n<next-prompt>Fix them</next-prompt>"),
    );
    let out = h.wait("t1", &id, 5);
    assert!(out.ends_with("Two bugs."), "{out}");
}

#[test]
fn an_empty_reply_is_no_answer() {
    let h = harness();
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    h.finish(
        "agy:gemini",
        vec![
            ProviderEvent::Refused {
                tool: "run_command".into(),
                detail: "ls".into(),
            },
            ProviderEvent::Done {
                response: "  ".into(),
            },
        ],
    );
    let out = h.wait("t1", &id, 5);
    assert!(
        out.contains("without an answer") && out.contains("1 of its steps"),
        "{out}"
    );
    // Its tab follows the status on its own stream.
    let last = h
        .emitted
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(n, _)| n == "subagent-event")
        .map(|(_, p)| p.clone())
        .unwrap();
    assert_eq!(last["event"]["kind"], "subagent");
    assert_eq!(last["event"]["status"], "failed");
}

fn writer(h: &Harness, token: &str, model: &str) -> Result<String, String> {
    h.subs.call(
        token,
        "hub_start_subagent",
        &json!({ "member": format!("{model}/writer"), "task": "Fix the typo in a.ts" }),
    )
}

#[test]
fn writers_need_a_chat_that_may_edit() {
    let h = harness();
    h.parent_in("run-2", "t2", PermissionMode::Plan, Tool::ClaudeCode);
    assert!(
        writer(&h, "t2", "claude:sonnet")
            .unwrap_err()
            .contains("Plan mode")
    );
    h.parent_in("run-3", "t3", PermissionMode::Ask, Tool::Codex);
    assert!(
        writer(&h, "t3", "claude:sonnet")
            .unwrap_err()
            .contains("Accept edits")
    );
    // Claude Code in Ask: its own prompt already asked the owner; in git repos every writer
    // gets its own isolated worktree.
    h.parent_in("run-4", "t4", PermissionMode::Ask, Tool::ClaudeCode);
    assert!(writer(&h, "t4", "claude:sonnet").is_ok());
    let l = h.launches.lock().unwrap();
    assert_eq!(
        l.last().unwrap(),
        &("claude:sonnet".into(), PathBuf::from("C:/wt/0"), true)
    );
}

#[test]
fn every_writer_in_a_git_repo_gets_its_own_worktree_and_the_owner_merges_it() {
    let h = harness();
    h.settings.lock().unwrap().auto_merge = false;
    h.parent("run-1", "t1");
    let first = writer(&h, "t1", "claude:sonnet").unwrap();
    assert!(
        first.contains("own worktree") && first.contains("hub/w0"),
        "{first}"
    );
    // A reviewer doesn't get a worktree.
    h.start("t1", "local:ollama:a").unwrap();
    let second = writer(&h, "t1", "agy:gemini").unwrap();
    assert!(
        second.contains("own worktree") && second.contains("hub/w1"),
        "{second}"
    );
    let id = Harness::id_of(&second);
    assert_eq!(h.worktrees.lock().unwrap().len(), 2);
    assert!(
        h.launches
            .lock()
            .unwrap()
            .iter()
            .any(|(k, cwd, w)| k == "agy:gemini" && cwd == &PathBuf::from("C:/wt/1") && *w)
    );
    // Not mergeable until it has finished with an answer.
    assert!(h.subs.merge_into_chat(&id).is_err());
    h.finish("agy:gemini", done("Fixed the typo"));
    h.wait("t1", &id, 5);
    assert_eq!(
        h.subs.state().subs[&id].info.hub.as_ref().unwrap().merge,
        "ready"
    );
    // Because the first writer is also in its own worktree (not touching the chat folder),
    // the second writer can merge cleanly right away.
    assert_eq!(h.subs.merge_into_chat(&id).unwrap(), "merged");
    let m = h.merges.lock().unwrap();
    assert_eq!(
        m[0],
        ("C:/wt/1".into(), PathBuf::from("C:/repo"), "a".repeat(40))
    );
    drop(m);
    assert!(
        h.subs
            .merge_into_chat(&id)
            .unwrap_err()
            .contains("already merged")
    );
}

#[test]
fn non_git_folders_fall_back_to_single_writer_in_the_chat_folder() {
    let h = harness();
    h.is_git_repo
        .store(false, std::sync::atomic::Ordering::SeqCst);
    h.parent("run-1", "t1");
    let first = writer(&h, "t1", "claude:sonnet").unwrap();
    assert!(first.contains("not a git repository"), "{first}");
    assert!(
        writer(&h, "t1", "agy:gemini")
            .unwrap_err()
            .contains("already editing this non-git folder")
    );
    h.finish("claude:sonnet", done("ok"));
    let id = Harness::id_of(&first);
    h.wait("t1", &id, 5);
    assert!(writer(&h, "t1", "agy:gemini").is_ok());
}

#[test]
fn session_labels_keep_the_newest() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..(MAX_SESSION_LABELS + 5) {
        label_session(dir.path(), &format!("t130-label-{n}"), "subagent: qa, M");
    }
    let labels = session_labels();
    assert!(!labels.contains_key("t130-label-0"), "the oldest went");
    assert!(labels.contains_key(&format!("t130-label-{}", MAX_SESSION_LABELS + 4)));
    assert!(labels.len() <= MAX_SESSION_LABELS);
}

#[test]
fn session_labels_keep_what_another_central_saved() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sessions.json");
    std::fs::write(&file, r#"[["t168-other","subagent: qa, M"]]"#).unwrap();
    label_session(dir.path(), "t168-mine", "subagent: qa, M");
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(
        saved.contains("t168-other") && saved.contains("t168-mine"),
        "{saved}"
    );
}

#[test]
fn lost_session_labels_come_back_from_the_saved_logs() {
    let dir = tempfile::tempdir().unwrap();
    let log = json!({
        "subagent": { "hub": { "role": "writer", "model": "M" } },
        "events": [
            { "kind": "started", "model": "m", "session_id": "t168-lost" },
            { "kind": "started", "model": "m", "session_id": "" },
        ],
    });
    std::fs::write(dir.path().join("hub-0123456789ab.json"), log.to_string()).unwrap();
    std::fs::write(dir.path().join("hub-0123456789ac.json"), "not json").unwrap();
    restore_labels(dir.path());
    let saved = std::fs::read_to_string(dir.path().join("sessions.json")).unwrap();
    assert!(
        saved.contains(r#"["t168-lost","subagent: writer, M"]"#),
        "{saved}"
    );
    assert!(!saved.contains(r#"["","#), "{saved}");
}

#[test]
fn auto_merge_applies_finished_worktree_writers_automatically() {
    let h = harness();
    h.parent("run-1", "t1");
    let id = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    h.finish("agy:gemini", done("Fixed it"));
    h.wait("t1", &id, 5);
    let hub = |h: &Harness| {
        h.subs.state().subs[&id]
            .info
            .hub
            .as_deref()
            .cloned()
            .unwrap()
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while hub(&h).merge != "merged" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(hub(&h).merge, "merged");
    let deadline = Instant::now() + Duration::from_secs(5);
    while hub(&h).merge_note.is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        hub(&h).merge_note.as_deref(),
        Some("Merged automatically — combined folder needs a fresh check.")
    );
    assert_eq!(h.merges.lock().unwrap().len(), 1, "merged once");
}

#[test]
fn a_failed_auto_merge_says_so_and_a_later_manual_merge_clears_it() {
    let h = harness();
    h.parent("run-1", "t1");
    let id = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    h.fail_merges.store(1, std::sync::atomic::Ordering::SeqCst);
    h.finish("agy:gemini", done("Fixed it"));
    let hub = |h: &Harness| {
        h.subs.state().subs[&id]
            .info
            .hub
            .as_deref()
            .cloned()
            .unwrap()
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !hub(&h).merge_failed && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let failed = hub(&h);
    assert!(failed.merge_failed);
    assert_eq!(failed.merge, "ready", "the button stays");
    assert!(
        failed
            .merge_note
            .unwrap()
            .starts_with("Not merged automatically")
    );
    // The owner merges by hand: the old failure note goes.
    assert_eq!(h.subs.merge_into_chat(&id).unwrap(), "merged");
    let after = hub(&h);
    assert_eq!(after.merge, "merged");
    assert!(after.merge_note.is_none() && !after.merge_failed);
}

#[test]
fn auto_merge_applies_two_writers_one_after_the_other() {
    let h = harness();
    h.parent("run-1", "t1");
    let a = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    let b = Harness::id_of(&writer(&h, "t1", "local:ollama:a").unwrap());
    h.finish("agy:gemini", done("A"));
    h.finish("local:ollama:a", done("B"));
    h.wait("t1", &a, 5);
    h.wait("t1", &b, 5);
    let merged = |id: &str| {
        h.subs.state().subs[id]
            .info
            .hub
            .as_deref()
            .is_some_and(|x| x.merge == "merged")
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !(merged(&a) && merged(&b)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(merged(&a) && merged(&b));
    assert_eq!(h.merges.lock().unwrap().len(), 2, "each merged once");
}

#[test]
fn writers_in_another_chat_on_the_same_folder_get_separate_worktrees() {
    let h = harness();
    h.parent("run-1", "t1");
    h.parent("run-2", "t2");
    let first = writer(&h, "t1", "claude:sonnet").unwrap();
    let second = writer(&h, "t2", "agy:gemini").unwrap();
    assert!(first.contains("in its own worktree"), "{first}");
    assert!(second.contains("in its own worktree"), "{second}");
    let id = Harness::id_of(&second);
    h.finish("agy:gemini", done("Done"));
    h.wait("t2", &id, 5);
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.subs.state().subs[&id]
        .info
        .hub
        .as_deref()
        .is_none_or(|x| x.merge != "merged")
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        h.subs.state().subs[&id].info.hub.as_deref().unwrap().merge,
        "merged"
    );
}

#[test]
fn evict_ended_keeps_unmerged_writers_and_saved_log_records_auto_merge() {
    let h = harness();
    h.settings.lock().unwrap().auto_merge = false;
    h.parent("run-1", "t1");
    let ready_id = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    h.finish("agy:gemini", done("Ready"));
    h.wait("t1", &ready_id, 5);
    // Fill past MAX_ENDED_IN_MEMORY with read-only reviewers.
    for i in 0..(MAX_ENDED_IN_MEMORY + 5) {
        let out = h
            .subs
            .call(
                "t1",
                "hub_start_subagent",
                &json!({ "member": "claude:sonnet/reviewer", "task": format!("r{i}") }),
            )
            .unwrap();
        let rid = Harness::id_of(&out);
        h.finish("claude:sonnet", done("ok"));
        h.wait("t1", &rid, 5);
    }
    assert!(
        h.subs.state().subs.contains_key(&ready_id),
        "ready worktree writer must not be evicted before it merges"
    );
    // Turning auto-merge back on and finishing one more subagent merges it and updates the saved log.
    h.settings.lock().unwrap().auto_merge = true;
    let out = h
        .subs
        .call(
            "t1",
            "hub_start_subagent",
            &json!({ "member": "claude:sonnet/reviewer", "task": "trigger" }),
        )
        .unwrap();
    let tid = Harness::id_of(&out);
    h.finish("claude:sonnet", done("ok"));
    h.wait("t1", &tid, 5);
    let path = h._dir.path().join(format!("{ready_id}.json"));
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut persisted_merged = false;
    while Instant::now() < deadline {
        if let Ok(bytes) = std::fs::read(&path)
            && let Ok(v) = serde_json::from_slice::<Value>(&bytes)
            && let Some(log) = saved_log(v)
            && log.subagent.hub.as_deref().is_some_and(|x| {
                x.merge == "merged"
                    && x.merge_note.as_deref()
                        == Some("Merged automatically — combined folder needs a fresh check.")
            })
        {
            persisted_merged = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(
        persisted_merged,
        "saved log should record merged state and mergeNote"
    );
}

#[test]
fn stopping_a_queued_writer_discards_its_untouched_worktree() {
    let h = harness();
    h.parent("run-1", "t1");
    // A GPU reviewer holds the single GPU slot; a GPU writer queues behind it.
    h.subs
        .call(
            "t1",
            "hub_start_subagent",
            &json!({ "member": "local:ollama:a/reviewer", "task": "hold gpu" }),
        )
        .unwrap();
    let queued_w = Harness::id_of(&writer(&h, "t1", "local:ollama:b").unwrap());
    assert!(!h.subs.state().subs[&queued_w].launched, "waiting on GPU");
    assert!(h.subs.cancel_by_owner(&queued_w));
    assert_eq!(h.discarded.lock().unwrap().len(), 1);
    assert!(h.subs.state().subs[&queued_w].worktree_cleaned);
}

fn provider_quota(
    provider: &str,
    pool_name: &str,
    pct: f64,
    resets: Option<&str>,
) -> crate::usage::model::ProviderQuota {
    crate::usage::model::ProviderQuota {
        provider: provider.into(),
        status: crate::usage::model::QuotaStatus::Available,
        pools: vec![crate::usage::model::QuotaPool {
            name: pool_name.into(),
            five_hour_remaining_pct: Some(pct),
            five_hour_resets: resets.map(str::to_string),
            ..Default::default()
        }],
        message: None,
        as_of_ms: None,
    }
}

#[test]
fn quota_aware_listing_blocks_exhausted_pools_and_suggests_alternatives() {
    let h = harness();
    *h.quotas.lock().unwrap() = vec![
        provider_quota("claude_code", "Claude", 0.0, Some("in 1h")),
        provider_quota("antigravity", "Gemini", 85.0, None),
    ];
    h.parent("run-1", "t1");
    let list = h.subs.call("t1", "hub_list_models", &json!({})).unwrap();
    assert!(list.contains("85% 5-hour quota left"), "{list}");
    assert!(list.contains("Can't work right now"), "{list}");
    assert!(
        list.contains("claude:sonnet") && list.contains("OUT OF QUOTA"),
        "{list}"
    );
    let err = h.start("t1", "claude:sonnet").unwrap_err();
    assert!(
        err.contains("out of quota") && err.contains("in 1h"),
        "{err}"
    );
    assert!(
        err.contains("agy:gemini"),
        "suggests an available model: {err}"
    );
    // Gemini still launches cleanly.
    assert!(h.start("t1", "agy:gemini").is_ok());
}

#[test]
fn quota_failure_sets_cooldown_keeps_partial_worktree_and_supports_continue_from() {
    let h = harness();
    h.settings.lock().unwrap().auto_merge = false;
    *h.quotas.lock().unwrap() = vec![
        provider_quota("claude_code", "Claude", 50.0, None),
        provider_quota("antigravity", "Gemini", 92.0, None),
    ];
    h.parent("run-1", "t1");
    let first_id = Harness::id_of(&writer(&h, "t1", "claude:sonnet").unwrap());
    h.finish(
        "claude:sonnet",
        vec![
            ProviderEvent::Started {
                model: "sonnet".into(),
                session_id: "s1".into(),
            },
            ProviderEvent::ToolUse {
                tool: "Edit".into(),
                detail: "src/a.ts".into(),
                summary: None,
            },
            ProviderEvent::TextDelta {
                text: "Updated the parser, still need tests.".into(),
            },
            ProviderEvent::Failed {
                error: "Rate limit exceeded (429)".into(),
            },
        ],
    );
    let out = h.wait("t1", &first_id, 5);
    assert!(out.contains("Quota/rate limit reached"), "{out}");
    assert!(
        out.contains("agy:gemini"),
        "suggests Gemini fallback: {out}"
    );
    assert!(
        out.contains("C:/wt/0") && out.contains("hub/w0"),
        "names worktree: {out}"
    );
    assert!(out.contains("src/a.ts"), "lists partial edits: {out}");
    assert!(
        out.contains(&format!("continue_from: \"{first_id}\"")),
        "{out}"
    );
    assert!(
        h.discarded.lock().unwrap().is_empty(),
        "non-empty worktree kept"
    );
    // Claude pool is now in cooldown and blocked from immediate retries.
    assert!(
        h.start("t1", "claude:sonnet")
            .unwrap_err()
            .contains("out of quota")
    );
    // Hand off to Gemini using `continue_from`: reuses C:/wt/0 and injects the handoff!
    let cont = h
        .subs
        .call(
            "t1",
            "hub_start_subagent",
            &json!({
                "member": "agy:gemini/writer",
                "task": "Finish the unit tests in src/a.ts",
                "continue_from": first_id
            }),
        )
        .unwrap();
    assert!(
        cont.contains("existing worktree") && cont.contains("hub/w0"),
        "{cont}"
    );
    let cont_id = Harness::id_of(&cont);
    assert_eq!(
        h.worktrees.lock().unwrap().len(),
        1,
        "reused existing worktree"
    );
    assert_eq!(
        h.launches.lock().unwrap().last().unwrap(),
        &("agy:gemini".into(), PathBuf::from("C:/wt/0"), true)
    );
    let prompt = h.prompts.lock().unwrap().last().unwrap().clone();
    assert!(
        prompt.contains("Handoff from the earlier attempt"),
        "{prompt}"
    );
    assert!(prompt.contains("Updated the parser"), "{prompt}");
    // A second attempt to continue the same failed subagent is refused.
    assert!(
        h.subs
            .call(
                "t1",
                "hub_start_subagent",
                &json!({
                    "member": "local:ollama:a/writer",
                    "task": "dup",
                    "continue_from": first_id
                }),
            )
            .unwrap_err()
            .contains("already continued")
    );
    // When Gemini finishes, its merge uses the original start commit and worktree path.
    h.finish("agy:gemini", done("Added tests"));
    h.wait("t1", &cont_id, 5);
    assert_eq!(h.subs.merge_into_chat(&cont_id).unwrap(), "merged");
    assert_eq!(
        h.merges.lock().unwrap()[0],
        ("C:/wt/0".into(), PathBuf::from("C:/repo"), "a".repeat(40))
    );
}

#[test]
fn failed_writer_with_no_changes_auto_cleans_its_empty_worktree() {
    let h = harness();
    *h.inspection.lock().unwrap() = WorktreeInspection {
        has_changes: false,
        summary: String::new(),
    };
    h.parent("run-1", "t1");
    let id = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    h.finish(
        "agy:gemini",
        vec![ProviderEvent::Failed {
            error: "network error".into(),
        }],
    );
    let out = h.wait("t1", &id, 5);
    assert!(out.contains("empty worktree was removed"), "{out}");
    assert_eq!(
        h.discarded.lock().unwrap().as_slice(),
        &[PathBuf::from("C:/wt/0")]
    );
}

#[test]
fn context_limit_failure_auto_builds_handoff_and_resets_subagent_session() {
    let h = harness();
    h.parent("run-1", "t1");
    let id = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    h.finish(
        "agy:gemini",
        vec![
            ProviderEvent::Started {
                model: "g".into(),
                session_id: "s1".into(),
            },
            ProviderEvent::ToolUse {
                tool: "Edit".into(),
                detail: "src/a.ts".into(),
                summary: None,
            },
            ProviderEvent::TextDelta {
                text: "Halfway through refactoring.".into(),
            },
            ProviderEvent::Failed {
                error: "maximum context length exceeded".into(),
            },
        ],
    );
    // Wait until the automatic reset launches a second session on the same worktree.
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.launches.lock().unwrap().len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.launches.lock().unwrap().len(), 2);
    assert_eq!(h.launches.lock().unwrap()[1].1, PathBuf::from("C:/wt/0"));
    assert!(
        h.prompts.lock().unwrap()[1].contains("Halfway through refactoring"),
        "relaunch carries handoff"
    );
    h.finish("agy:gemini", done("Finished refactoring"));
    let out = h.wait("t1", &id, 5);
    assert!(
        out.contains("finished") && out.contains("automatic context handoff reset"),
        "{out}"
    );
    assert!(out.contains("Finished refactoring"), "{out}");
}

#[test]
fn per_chat_token_budget_persists_across_replies_and_resets_on_new_reset_segment() {
    let dir = tempfile::tempdir().unwrap();
    let h = harness_in(dir);
    h.settings.lock().unwrap().budget_tokens = 10_000;
    // Reply 1 spends 6,000 tokens on chat-A.
    h.parent_chat("run-1", "t1", Some("chat-A"), vec!["chat-A".into()]);
    let a = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let mut evs = done("part 1");
    evs.push(ProviderEvent::Usage(crate::providers::Usage {
        input_tokens: 6_000,
        ..Default::default()
    }));
    h.finish("agy:gemini", evs);
    h.wait("t1", &a, 5);
    h.subs.parent_ended("run-1");

    // Reply 2 on the same chat starts with only 4,000 left (not reset to 10,000!).
    h.parent_chat("run-2", "t2", Some("chat-A"), vec!["chat-A".into()]);
    let list = h.subs.call("t2", "hub_list_models", &json!({})).unwrap();
    assert!(list.contains("4000 of 10000 tokens left"), "{list}");
    let b = Harness::id_of(&h.start("t2", "agy:gemini").unwrap());
    h.finish(
        "agy:gemini",
        vec![ProviderEvent::Usage(crate::providers::Usage {
            input_tokens: 5_000,
            ..Default::default()
        })],
    );
    let out = h.wait("t2", &b, 5);
    assert!(out.contains("Central shows the user the handoffs"), "{out}");
    assert!(
        h.start("t2", "agy:gemini")
            .unwrap_err()
            .contains("budget for this chat is used up")
    );

    // After "Reset with handoff", the new segment (chat-B only) has a fresh 10,000 budget.
    h.parent_chat("run-3", "t3", Some("chat-B"), vec!["chat-B".into()]);
    let list3 = h.subs.call("t3", "hub_list_models", &json!({})).unwrap();
    assert!(list3.contains("10000 of 10000 tokens left"), "{list3}");
}

#[test]
fn new_chat_binds_unbound_tokens_on_started_and_persists_to_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let h = harness_in(dir);
    h.settings.lock().unwrap().budget_tokens = 20_000;
    // Brand-new chat: no chat_id yet when armed.
    h.parent_chat("run-new", "t-new", None, vec![]);
    let id = Harness::id_of(&h.start("t-new", "agy:gemini").unwrap());
    let mut evs = done("done");
    evs.push(ProviderEvent::Usage(crate::providers::Usage {
        input_tokens: 7_500,
        ..Default::default()
    }));
    h.finish("agy:gemini", evs);
    h.wait("t-new", &id, 5);
    h.subs.bind_parent_chat("run-new", "sess-new-1");
    // Wait for budgets.json to flush asynchronously.
    let budget_file = path.join("budgets.json");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !budget_file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let loaded = load_budgets(&path);
    assert_eq!(loaded, vec![("sess-new-1".into(), 7_500)]);
}

#[test]
fn cancelling_a_queued_continue_from_writer_preserves_the_adopted_worktree() {
    let h = harness();
    h.settings.lock().unwrap().max_running = 1;
    h.parent("run-1", "t1");
    let first_id = Harness::id_of(&writer(&h, "t1", "claude:sonnet").unwrap());
    h.finish(
        "claude:sonnet",
        vec![ProviderEvent::Failed {
            error: "network error".into(),
        }],
    );
    h.wait("t1", &first_id, 5);
    // Hold the single slot with a reviewer so the `continue_from` writer stays queued.
    h.start("t1", "local:ollama:a").unwrap();
    let cont_id = Harness::id_of(
        &h.subs
            .call(
                "t1",
                "hub_start_subagent",
                &json!({
                    "member": "agy:gemini/writer",
                    "task": "Finish work",
                    "continue_from": first_id
                }),
            )
            .unwrap(),
    );
    assert!(!h.subs.state().subs[&cont_id].launched);
    assert!(h.subs.cancel_by_owner(&cont_id));
    assert!(
        h.discarded.lock().unwrap().is_empty(),
        "adopted dirty worktree must NOT be discarded when queued continuation is cancelled"
    );
    assert!(!h.subs.state().subs[&cont_id].worktree_cleaned);
}

#[test]
fn read_only_continue_from_does_not_lock_a_failed_writers_worktree() {
    let h = harness();
    h.parent("run-1", "t1");
    let failed_id = Harness::id_of(&writer(&h, "t1", "claude:sonnet").unwrap());
    h.finish(
        "claude:sonnet",
        vec![ProviderEvent::Failed {
            error: "error".into(),
        }],
    );
    h.wait("t1", &failed_id, 5);
    // A reviewer reads the handoff, leaving the failed writer's worktree free for a coder.
    let rev = h
        .subs
        .call(
            "t1",
            "hub_start_subagent",
            &json!({
                "member": "agy:gemini/reviewer",
                "task": "Check what remains",
                "continue_from": failed_id
            }),
        )
        .unwrap();
    assert!(!rev.contains("existing worktree"));
    // A coder can still adopt the failed writer's worktree afterwards.
    let coder = h
        .subs
        .call(
            "t1",
            "hub_start_subagent",
            &json!({
                "member": "local:ollama:a/writer",
                "task": "Finish the edit",
                "continue_from": failed_id
            }),
        )
        .unwrap();
    assert!(coder.contains("existing worktree") && coder.contains("hub/w0"));
}

#[test]
fn auto_merge_marks_chat_folder_needing_fresh_check_until_qa_finishes() {
    let h = harness();
    h.parent("run-1", "t1");
    let a = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    let b = Harness::id_of(&writer(&h, "t1", "claude:sonnet").unwrap());
    h.finish("agy:gemini", done("Changed default to 20"));
    h.finish("claude:sonnet", done("Added test for default"));
    let out_a = h.wait("t1", &a, 5);
    let out_b = h.wait("t1", &b, 5);
    assert!(
        out_a.contains("isolated checkout (hub/w0)") && out_a.contains("needs a fresh check"),
        "{out_a}"
    );
    assert!(
        out_b.contains("isolated checkout (hub/w1)") && out_b.contains("needs a fresh check"),
        "{out_b}"
    );
    let merged = |id: &str| {
        h.subs.state().subs[id]
            .info
            .hub
            .as_deref()
            .is_some_and(|x| x.merge == "merged")
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !(merged(&a) && merged(&b)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(merged(&a) && merged(&b));
    let list = h.subs.call("t1", "hub_list_models", &json!({})).unwrap();
    assert!(
        list.contains("Combined folder needs a fresh check")
            && list.contains("hub/w0")
            && list.contains("hub/w1"),
        "{list}"
    );
    // A qa subagent finishing in the chat's folder clears the unchecked-merge marker for
    // merges that had already landed before QA launched.
    let qa = Harness::id_of(
        &h.subs
            .call(
                "t1",
                "hub_start_subagent",
                &json!({ "member": "agy:gemini/qa", "task": "Run combined tests" }),
            )
            .unwrap(),
    );
    // A third writer merges AFTER QA launched: finishing QA must NOT wipe hub/w2!
    let c = Harness::id_of(&writer(&h, "t1", "local:ollama:a").unwrap());
    h.finish("local:ollama:a", done("Third change"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !merged(&c) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(merged(&c));
    h.finish("agy:gemini", done("Checked w0 and w1"));
    h.wait("t1", &qa, 5);
    let list_after = h.subs.call("t1", "hub_list_models", &json!({})).unwrap();
    assert!(
        !list_after.contains("hub/w0")
            && !list_after.contains("hub/w1")
            && list_after.contains("hub/w2"),
        "QA clears only merges that landed before it started: {list_after}"
    );
    // A second QA subagent launched after hub/w2 merged clears it cleanly.
    let qa2 = Harness::id_of(
        &h.subs
            .call(
                "t1",
                "hub_start_subagent",
                &json!({ "member": "agy:gemini/qa", "task": "Check w2" }),
            )
            .unwrap(),
    );
    h.finish("agy:gemini", done("Checked w2"));
    h.wait("t1", &qa2, 5);
    let list_final = h.subs.call("t1", "hub_list_models", &json!({})).unwrap();
    assert!(
        !list_final.contains("Combined folder needs a fresh check"),
        "{list_final}"
    );
}

#[test]
fn a_merge_the_owner_undid_no_longer_asks_for_a_fresh_check() {
    let h = harness();
    h.parent("run-1", "t1");
    for m in ["agy:gemini", "claude:sonnet"] {
        let id = Harness::id_of(&writer(&h, "t1", m).unwrap());
        h.finish(m, done("Changed it"));
        h.wait("t1", &id, 5);
    }
    let list = || h.subs.call("t1", "hub_list_models", &json!({})).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !(list().contains("hub/w0") && list().contains("hub/w1")) {
        assert!(Instant::now() < deadline, "{}", list());
        std::thread::sleep(Duration::from_millis(10));
    }
    h.undone.lock().unwrap().push("hub/w0".into());
    assert!(!list().contains("hub/w0") && list().contains("hub/w1"));
    h.undone.lock().unwrap().push("hub/w1".into());
    assert!(!list().contains("needs a fresh check:"), "{}", list());
    // Brought back (a stash, a branch switch), it needs the check again.
    h.undone.lock().unwrap().clear();
    assert!(list().contains("hub/w0") && list().contains("hub/w1"));
}

#[test]
fn qa_waits_for_active_merge_before_launching_in_the_chat_folder() {
    let h = harness();
    h.settings.lock().unwrap().auto_merge = false;
    h.parent("run-1", "t1");
    let w = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    h.finish("agy:gemini", done("Edited config"));
    h.wait("t1", &w, 5);
    // Simulate a merge actively in flight for this chat folder.
    h.subs
        .state()
        .subs
        .get_mut(&w)
        .unwrap()
        .info
        .hub
        .as_mut()
        .unwrap()
        .merge = "merging".into();
    let qa = Harness::id_of(
        &h.subs
            .call(
                "t1",
                "hub_start_subagent",
                &json!({ "member": "claude:sonnet/qa", "task": "Run checks" }),
            )
            .unwrap(),
    );
    assert!(
        !h.subs.state().subs[&qa].launched,
        "qa must stay queued while a merge into the chat folder is running"
    );
    // Once the merge settles back to ready and completes, merge_into_chat calls pump() and launches QA.
    h.subs
        .state()
        .subs
        .get_mut(&w)
        .unwrap()
        .info
        .hub
        .as_mut()
        .unwrap()
        .merge = "ready".into();
    assert_eq!(h.subs.merge_into_chat(&w).unwrap(), "merged");
    assert!(
        h.subs.state().subs[&qa].launched,
        "qa launches once the merge finishes"
    );
    h.finish("claude:sonnet", done("Checked merged folder"));
    h.wait("t1", &qa, 5);
    let list = h.subs.call("t1", "hub_list_models", &json!({})).unwrap();
    assert!(
        !list.contains("Combined folder needs a fresh check"),
        "{list}"
    );
}

fn begin(h: &Harness, args: Value) -> Result<String, String> {
    h.subs.call("t1", "hub_start_subagent", &args)
}

#[test]
fn a_finished_reviewer_answers_a_follow_up_in_its_own_session() {
    let h = harness();
    h.parent("run-1", "t1");
    let ask = |model: &str, role: &str, from: &str| {
        begin(
            &h,
            json!({"member": format!("{model}/{role}"), "task": "Check my fix", "continue_from": from}),
        )
    };
    // The member's own thinking level is used.
    for a in &mut h.team.lock().unwrap().agents {
        a.effort = Some(Effort::Medium);
    }
    let first = Harness::id_of(
        &begin(
            &h,
            json!({"member": "agy:gemini/reviewer", "task": "Review"}),
        )
        .unwrap(),
    );
    assert!(
        ask("agy:gemini", "reviewer", &first)
            .unwrap_err()
            .contains("still running")
    );
    h.finish("agy:gemini", done("a.ts:3 is wrong"));
    h.wait("t1", &first, 5);
    // It stays on its model, and only for read-only work.
    let e = ask("claude:sonnet", "reviewer", &first).unwrap_err();
    assert!(e.contains("agy:gemini"), "{e}");
    assert!(
        ask("agy:gemini", "writer", &first)
            .unwrap_err()
            .contains("only reviewers and QA")
    );
    let out = ask("agy:gemini", "reviewer", &first).unwrap();
    assert!(out.contains(&format!("following up on {first}")), "{out}");
    assert_eq!(
        *h.resumes.lock().unwrap(),
        [
            (None, Some(Effort::Medium)),
            (Some("s".into()), Some(Effort::Medium))
        ]
    );
    let prompt = h.prompts.lock().unwrap()[1].clone();
    assert!(prompt.starts_with("Check my fix") && !prompt.contains("a.ts:3"));
    // One follow-up per answer: two at once would write to the same session.
    assert!(
        ask("agy:gemini", "reviewer", &first)
            .unwrap_err()
            .contains("continue from that one")
    );
    // With its context full it starts over, knowing what it said before.
    h.finish(
        "agy:gemini",
        vec![ProviderEvent::Failed {
            error: "prompt is too long: context window exceeded".into(),
        }],
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.prompts.lock().unwrap().len() < 3 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.resumes.lock().unwrap()[2], (None, Some(Effort::Medium)));
    assert!(h.prompts.lock().unwrap()[2].contains("a.ts:3 is wrong"));
}

#[test]
fn a_follow_up_that_never_started_can_be_asked_again() {
    let h = harness();
    h.settings.lock().unwrap().max_running = 1;
    h.parent("run-1", "t1");
    let first = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    h.finish("agy:gemini", done("ok"));
    h.wait("t1", &first, 5);
    // Takes the only slot, so the follow-up waits and is stopped there.
    h.start("t1", "claude:sonnet").unwrap();
    let args = json!({"member": "agy:gemini/reviewer", "task": "Again", "continue_from": first});
    let queued = Harness::id_of(&begin(&h, args.clone()).unwrap());
    assert!(begin(&h, args.clone()).is_err());
    h.subs
        .call("t1", "hub_cancel_subagent", &json!({ "id": queued }))
        .unwrap();
    assert!(begin(&h, args).is_ok());
}

#[test]
fn a_finished_writer_takes_no_follow_up() {
    let h = harness();
    h.parent("run-1", "t1");
    let args = |from: Option<&str>| json!({"member": "agy:gemini/writer", "task": "x", "continue_from": from});
    let id = Harness::id_of(&begin(&h, args(None)).unwrap());
    h.finish("agy:gemini", done("done"));
    h.wait("t1", &id, 5);
    assert!(
        begin(&h, args(Some(&id)))
            .unwrap_err()
            .contains("Start a new one")
    );
    assert_eq!(h.worktrees.lock().unwrap().len(), 1);
}

#[test]
fn a_member_without_an_effort_thinks_as_hard_as_its_role_needs() {
    assert_eq!(default_effort("reviewer"), Some(Effort::High));
    assert_eq!(default_effort("qa"), Some(Effort::Low));
    assert_eq!(default_effort("writer"), None);
}

#[test]
fn a_chat_knows_the_subagents_it_started_after_a_restart_too() {
    let h = harness();
    h.parent("run-1", "t1");
    h.parent_chat("run-2", "t2", None, Vec::new());
    let a = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let b = Harness::id_of(&h.start("t2", "claude:sonnet").unwrap());
    let chat = |id: &str| h.subs.started_by(&[id.to_string()]);
    assert_eq!(chat("chat-run-1"), std::slice::from_ref(&a));
    assert!(chat("new-chat").is_empty());
    // A new chat gets its id during its first reply.
    h.subs.bind_parent_chat("run-2", "new-chat");
    assert_eq!(chat("new-chat"), std::slice::from_ref(&b));
    let deadline = Instant::now() + Duration::from_secs(5);
    while load_chat_links(h._dir.path()).len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let saved = load_chat_links(h._dir.path());
    assert!(saved.contains(&(a, "chat-run-1".into())) && saved.contains(&(b, "new-chat".into())));
}

#[test]
fn the_answer_says_what_it_cost() {
    let h = harness();
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let mut events = done("ok");
    events.insert(
        1,
        ProviderEvent::Usage(Usage {
            input_tokens: 900,
            output_tokens: 50,
            cache_read_tokens: 4000,
            cache_write_tokens: 0,
        }),
    );
    h.finish("agy:gemini", events);
    let out = h.wait("t1", &id, 5);
    assert!(
        out.contains("900 new input, 4000 from cache, 50 output; 1 tool steps"),
        "{out}"
    );
}

#[test]
fn a_follow_up_knows_how_much_its_session_holds() {
    let h = harness();
    h.parent("run-1", "t1");
    let first = Harness::id_of(&h.start("t1", "local:ollama:a").unwrap());
    let total = |input_tokens, output_tokens, cache_read_tokens| {
        ProviderEvent::Usage(Usage {
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_write_tokens: 0,
        })
    };
    // Running totals of two calls: the second read 9000 from the cache and added 500 + 100.
    let mut events = done("ok");
    events.splice(1..1, [total(9000, 50, 0), total(9500, 150, 9000)]);
    h.finish("local:ollama:a", events);
    h.wait("t1", &first, 5);
    begin(
        &h,
        json!({"member": "local:ollama:a/reviewer", "task": "And?", "continue_from": first}),
    )
    .unwrap();
    assert_eq!(*h.histories.lock().unwrap(), [0, 9600]);
}

#[test]
fn too_little_context_is_no_quota_error() {
    let h = harness();
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "local:ollama:a").unwrap());
    let error = format!(
        "Ollama runs a with 8192 {} (it needs at least 42900)",
        context_guard::TOO_SMALL
    );
    h.finish("local:ollama:a", vec![ProviderEvent::Failed { error }]);
    let out = h.wait("t1", &id, 5);
    assert!(
        out.contains("42900") && !out.contains("Quota/rate limit"),
        "{out}"
    );
}

/// Claude Code asks here before it starts an agent of its own (T-139).
#[test]
fn the_agent_check_answers_over_http_for_a_known_run_only() {
    use std::io::{Read, Write};
    let h = harness();
    h.parent("run-1", "t1");
    let server = server::AgentsServer::start(h.subs.clone()).unwrap();
    let post = |token: &str, path: &str, agent: &str| {
        let body = json!({ "tool_name": "Agent", "tool_input": { "subagent_type": agent } });
        let body = body.to_string();
        let mut s = std::net::TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        write!(
            s,
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    };
    let path = own_agents::HOOK_PATH;
    let denied = post("t1", path, "code-reviewer");
    assert!(denied.starts_with("HTTP/1.1 200") && denied.contains("\"deny\""));
    let kept = post("t1", path, "Explore");
    assert!(kept.starts_with("HTTP/1.1 200") && !kept.contains("deny"));
    assert!(post("other", path, "Explore").starts_with("HTTP/1.1 401"));
    assert!(post("t1", "/hooks/other", "Explore").starts_with("HTTP/1.1 404"));
    // Turned off while the chat's process still runs.
    h.settings.lock().unwrap().enabled = false;
    let off = post("t1", path, "code-reviewer");
    assert!(
        off.starts_with("HTTP/1.1 200") && off.ends_with("{}"),
        "{off}"
    );
}

fn used(tokens: u64) -> ProviderEvent {
    ProviderEvent::Usage(crate::providers::Usage {
        input_tokens: tokens,
        ..Default::default()
    })
}

/// Sends events to a live run without ending it.
fn feed(h: &Harness, prefix: &str, events: Vec<ProviderEvent>) {
    let map = h.runs.lock().unwrap();
    let tx = map.iter().find(|(k, _)| k.starts_with(prefix)).unwrap().1;
    for e in events {
        tx.send(e).unwrap();
    }
}

fn until(what: &str, ok: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ok() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn near_the_budget_members_write_a_handoff_and_the_owner_decides() {
    let h = harness();
    {
        let mut s = h.settings.lock().unwrap();
        s.budget_tokens = 10_000;
        s.max_running = 1;
    }
    h.parent("run-1", "t1");
    let ids = ["chat-run-1".to_string()];
    let working = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    let waiting = Harness::id_of(&h.start("t1", "claude:sonnet").unwrap());
    let started = |id: &str| ProviderEvent::Started {
        model: "m".into(),
        session_id: id.into(),
    };
    feed(&h, "agy:gemini", vec![started("sess-1"), used(9_200)]);
    until("asked to wrap up", || !h.steered.lock().unwrap().is_empty());
    assert_eq!(h.steered.lock().unwrap()[0].0, "sess-1");
    // One still in the queue ends without starting, and nothing new may start.
    assert!(h.wait("t1", &waiting, 5).contains("didn't finish"));
    let e = h.start("t1", "claude:sonnet").unwrap_err();
    assert!(e.contains("Don't do the remaining work yourself"), "{e}");
    h.finish(
        "agy:gemini",
        vec![
            used(9_500),
            ProviderEvent::Done {
                response: "Looking at a.ts\n**HANDOFF**\nDone: the fix. Left: a test.".into(),
            },
        ],
    );
    let out = h.wait("t1", &working, 5);
    assert!(
        out.contains("didn't finish") && out.contains("Left: a test."),
        "{out}"
    );
    assert!(!out.contains("Looking at a.ts"), "only what it handed over");
    assert_eq!(h.steered.lock().unwrap().len(), 1, "asked once");
    assert!(h.merges.lock().unwrap().is_empty(), "unfinished work waits");

    let status = h.subs.chat_team_status(&ids, &ids);
    assert_eq!((status.used_tokens, status.limit_tokens), (9_500, 10_000));
    let pending: Vec<_> = status
        .pending
        .iter()
        .map(|p| (p.member_id.as_str(), p.started))
        .collect();
    assert_eq!(
        pending,
        [
            ("claude:sonnet/reviewer", false),
            ("agy:gemini/writer", true)
        ]
    );
    h.subs.parent_ended("run-1");

    // "Add 500k and continue": the next reply may start members again, on the same branch.
    let text = h.subs.budget_choice(&ids, BudgetChoice::Add).unwrap();
    assert!(
        text.contains(&format!("continue_from \"{working}\"")),
        "{text}"
    );
    assert!(text.contains("never started"));
    let after = h.subs.chat_team_status(&ids, &ids);
    assert!(after.pending.is_empty() && after.limit_tokens == 510_000);
    assert!(
        h.subs.budget_choice(&ids, BudgetChoice::Add).is_err(),
        "a second click adds nothing"
    );
    h.parent_chat("run-2", "t1", Some("chat-run-1"), ids.to_vec());
    let again = begin(
        &h,
        json!({ "member": "agy:gemini/writer", "task": "Finish it", "continue_from": working }),
    )
    .unwrap();
    assert!(again.contains("in its existing worktree"), "{again}");
    assert!(
        h.prompts
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .contains("Left: a test.")
    );
}

#[test]
fn a_member_that_finishes_while_asked_to_wrap_up_counts_as_done() {
    let h = harness();
    h.settings.lock().unwrap().budget_tokens = 10_000;
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let mut events = done("No handoff needed: all fine");
    events.insert(1, used(9_100));
    h.finish("agy:gemini", events);
    let out = h.wait("t1", &id, 5);
    assert!(
        out.contains("finished") && out.contains("all fine"),
        "{out}"
    );
    let ids = ["chat-run-1".to_string()];
    assert!(h.subs.chat_team_status(&ids, &ids).pending.is_empty());
}

#[test]
fn a_member_that_cant_be_reached_is_stopped_at_the_limit_with_centrals_handoff() {
    let h = harness();
    {
        let mut s = h.settings.lock().unwrap();
        s.budget_tokens = 10_000;
        s.on_budget_out = BudgetOut::Lead;
    }
    h.steerable.store(false, Ordering::SeqCst);
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let mut events = done("x");
    events.truncate(2);
    events.extend([used(9_100), used(10_100)]);
    feed(&h, "agy:gemini", events);
    let out = h.wait("t1", &id, 5);
    assert!(out.contains("Read src/a.ts"), "its steps: {out}");
    // The chat's model was told to finish, so nothing waits for the owner.
    assert!(out.contains("finish the remaining work yourself"), "{out}");
    let ids = ["chat-run-1".to_string()];
    assert!(h.subs.chat_team_status(&ids, &ids).pending.is_empty());
    assert!(h.subs.budget_choice(&ids, BudgetChoice::Lead).is_err());
}

#[test]
fn a_member_works_on_as_many_tasks_at_once_as_its_count() {
    let h = harness();
    for a in &mut h.team.lock().unwrap().agents {
        a.count = 1;
    }
    h.parent("run-1", "t1");
    h.start("t1", "agy:gemini").unwrap();
    let second = h.start("t1", "agy:gemini").unwrap();
    assert!(second.contains("queued"), "{second}");
    h.start("t1", "claude:sonnet").unwrap();
    assert_eq!(h.live(), 2, "another member has its own places");
    h.finish("agy:gemini", done("ok"));
    until("the second one starts", || {
        h.launches.lock().unwrap().len() == 3
    });
}

#[test]
fn a_new_chats_team_is_remembered_once_it_has_an_id() {
    let h = harness();
    let arm = |run: &str, chat: Option<&str>, team: Option<&str>| {
        let mut cmd = CliCommand {
            program: "x".into(),
            args: Vec::new(),
            cwd: PathBuf::from("C:/repo"),
            env: Vec::new(),
            stdin: Vec::new(),
            env_remove: Vec::new(),
        };
        let _ = h.subs.arm_parent(
            Tool::ClaudeCode,
            run,
            PermissionMode::AcceptEdits,
            chat.map(str::to_string),
            Vec::new(),
            team.map(str::to_string),
            &mut cmd,
            Box::new(|_: &str| Vec::new()),
        );
        !cmd.env.is_empty()
    };
    assert!(!arm("run-1", None, Some(team::NO_TEAM)), "no tools");
    h.subs.bind_parent_chat("run-1", "s1");
    let of = |id: &str| h.subs.team_of_chat(&[id.to_string()]);
    assert_eq!(of("s1").as_deref(), Some(team::NO_TEAM));
    assert!(arm("run-2", None, Some("everyone")));
    h.subs.bind_parent_chat("run-2", "s2");
    assert_eq!(of("s2").as_deref(), Some("everyone"));
    assert_eq!(of("s3"), None);
    // A team with nobody for chats leaves the chat as it is without one.
    h.team
        .lock()
        .unwrap()
        .agents
        .iter_mut()
        .for_each(|a| a.use_in_chats = Some(false));
    assert!(!arm("run-3", Some("s2"), Some("everyone")));
}

#[test]
fn the_roster_shows_who_can_work_and_why_not() {
    let mut t = everyone();
    t.agents[1].model = "gone".into();
    t.agents.push(AgentSpec {
        id: "orchestrator".into(),
        ..t.agents[0].clone()
    });
    let list = member_statuses(&t, &[model("claude:sonnet"), model("api:anthropic:x")], &[]);
    let of = |id: &str| list.iter().find(|m| m.agent_id == id);
    assert_eq!(of("claude:sonnet/writer").unwrap().state, "ready");
    assert_eq!(of("claude:sonnet/reviewer").unwrap().state, "notFound");
    assert_eq!(of("agy:gemini/qa").unwrap().state, "unavailable");
    let paid = of("api:anthropic:x/qa").unwrap();
    assert!(paid.paid && !paid.in_chats && paid.state == "ready");
    assert!(of("orchestrator").is_none(), "the lead isn't a member");
}

#[test]
fn a_jump_past_the_budget_still_leaves_time_for_a_handoff_but_not_forever() {
    let h = harness();
    h.settings.lock().unwrap().budget_tokens = 10_000;
    h.parent("run-1", "t1");
    let slow = Harness::id_of(&h.start("t1", "claude:sonnet").unwrap());
    let started = ProviderEvent::Started {
        model: "m".into(),
        session_id: "slow".into(),
    };
    feed(&h, "claude:sonnet", vec![started, used(100)]);
    until("it runs", || h.subs.state().subs[&slow].session.is_some());
    // Another member reports its whole reply at once, far over the limit.
    let quick = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let mut events = done("ok");
    events.push(used(20_000));
    h.finish("agy:gemini", events);
    assert!(h.wait("t1", &quick, 5).contains("finished"));
    until("the other is asked", || {
        !h.steered.lock().unwrap().is_empty()
    });
    assert!(!h.subs.state().subs[&slow].ended, "it may still answer");
    // Going on instead of answering ends it once the room for a handoff is used too.
    feed(&h, "claude:sonnet", vec![used(10_200)]);
    let out = h.wait("t1", &slow, 5);
    assert!(out.contains(BUDGET_REASON), "{out}");
}

#[test]
fn an_answer_given_before_the_request_to_wrap_up_stays_the_answer() {
    let h = harness();
    h.settings.lock().unwrap().budget_tokens = 10_000;
    h.parent("run-1", "t1");
    let id = Harness::id_of(&h.start("t1", "agy:gemini").unwrap());
    let started = ProviderEvent::Started {
        model: "m".into(),
        session_id: "s".into(),
    };
    let done = |text: &str| ProviderEvent::Done {
        response: text.into(),
    };
    feed(&h, "agy:gemini", vec![started, used(9_500)]);
    until("asked", || !h.steered.lock().unwrap().is_empty());
    let late = done("HANDOFF\nNothing is left.");
    h.finish("agy:gemini", vec![done("The full review."), late]);
    let out = h.wait("t1", &id, 5);
    assert!(
        out.contains("finished") && out.contains("The full review."),
        "{out}"
    );
}

#[test]
fn writers_follow_the_chat_unless_the_roster_says_otherwise() {
    use crate::providers::PermissionMode::{AcceptEdits, Ask, Auto, FullAccess, Plan};
    use crate::store::model::MemberPermissions as Set;
    for chat in [Auto, FullAccess, AcceptEdits, Ask] {
        for set in [Set::Chat, Set::Auto, Set::AcceptEdits] {
            assert_eq!(member_mode(false, chat, set), Plan, "readers never write");
        }
        assert_eq!(member_mode(true, chat, Set::Auto), Auto);
        assert_eq!(member_mode(true, chat, Set::AcceptEdits), AcceptEdits);
    }
    assert_eq!(member_mode(true, Auto, Set::Chat), Auto);
    assert_eq!(member_mode(true, FullAccess, Set::Chat), FullAccess);
    assert_eq!(member_mode(true, AcceptEdits, Set::Chat), AcceptEdits);
    assert_eq!(member_mode(true, Ask, Set::Chat), AcceptEdits);
}
