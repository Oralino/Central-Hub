//! Subagents registry tests (T-130): the owner's limits, queueing, the budget, stopping, and
//! what goes back to the parent, with a scripted launcher in place of the real CLIs.

use std::sync::mpsc::{Sender, channel};

use super::*;
use crate::usage::{BillingKind, RunMeter};

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

type Senders = Arc<Mutex<HashMap<String, Sender<ProviderEvent>>>>;

struct Harness {
    subs: Subagents,
    launches: Arc<Mutex<Vec<(String, PathBuf, bool)>>>,
    worktrees: Arc<Mutex<Vec<String>>>,
    merges: Arc<Mutex<Vec<(String, PathBuf, String)>>>,
    /// Live runs by model key + count, so a test can feed each one.
    runs: Senders,
    emitted: Arc<Mutex<Vec<(String, Value)>>>,
    settings: Arc<Mutex<SubagentSettings>>,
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
        paid: key.starts_with("api:"),
        default_access: if key.starts_with("api:") {
            SubagentAccess::Off
        } else {
            SubagentAccess::Write
        },
        unavailable: None,
    }
}

fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let runs: Senders = Default::default();
    let emitted: Arc<Mutex<Vec<(String, Value)>>> = Default::default();
    let settings = Arc::new(Mutex::new(SubagentSettings {
        enabled: true,
        ..Default::default()
    }));
    let (r, e, s) = (runs.clone(), emitted.clone(), settings.clone());
    let launches: Arc<Mutex<Vec<(String, PathBuf, bool)>>> = Default::default();
    let worktrees: Arc<Mutex<Vec<String>>> = Default::default();
    let merges: Arc<Mutex<Vec<(String, PathBuf, String)>>> = Default::default();
    let fail_merges: Arc<std::sync::atomic::AtomicUsize> = Default::default();
    let (l, w, mg, fm) = (
        launches.clone(),
        worktrees.clone(),
        merges.clone(),
        fail_merges.clone(),
    );
    let subs = Subagents::with(
        dir.path().to_path_buf(),
        Box::new(move || s.lock().unwrap().clone()),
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
        Box::new(move |m, cwd, prompt, write| {
            assert_eq!(write, !prompt.contains("read only"));
            l.lock()
                .unwrap()
                .push((m.key.clone(), cwd.to_path_buf(), write));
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
            })
        }),
        Box::new(move |name, payload| e.lock().unwrap().push((name.into(), payload))),
        Box::new(|_, _| {}),
        Box::new(move |_folder, title| {
            let n = w.lock().unwrap().len();
            w.lock().unwrap().push(title.to_string());
            Ok((
                PathBuf::from(format!("C:/wt/{n}")),
                format!("hub/w{n}"),
                "a".repeat(40),
            ))
        }),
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
        Box::new(|_path| {}),
    );
    Harness {
        subs,
        runs,
        launches,
        worktrees,
        merges,
        emitted,
        settings,
        fail_merges,
        _dir: dir,
    }
}

impl Harness {
    fn parent(&self, run: &str, token: &str) {
        self.parent_in(run, token, PermissionMode::AcceptEdits, Tool::ClaudeCode);
    }

    fn parent_in(&self, run: &str, token: &str, mode: PermissionMode, tool: Tool) {
        self.subs
            .open_parent(run, token, PathBuf::from("C:/repo"), tool, mode);
    }

    fn start(&self, token: &str, model: &str) -> Result<String, String> {
        self.subs.call(
            token,
            "hub_start_subagent",
            &json!({ "model": model, "role": "reviewer", "task": "Review src/a.ts" }),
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
fn the_owners_settings_decide_what_may_start() {
    let h = harness();
    h.parent("run-1", "t1");
    h.settings
        .lock()
        .unwrap()
        .models
        .insert("claude:sonnet".into(), SubagentAccess::Off);
    let list = h.subs.call("t1", "hub_list_models", &json!({})).unwrap();
    assert!(list.contains("agy:gemini"));
    assert!(!list.contains("claude:sonnet"), "an Off model is hidden");
    assert!(!list.contains("api:anthropic:x"), "paid APIs start off");
    assert!(
        h.start("t1", "claude:sonnet")
            .unwrap_err()
            .contains("hasn't allowed")
    );
    assert!(
        h.start("t1", "api:anthropic:x")
            .unwrap_err()
            .contains("hasn't allowed")
    );
    assert!(
        h.start("t1", "nope")
            .unwrap_err()
            .contains("hub_list_models")
    );
    let writer = h.subs.call(
        "t1",
        "hub_start_subagent",
        &json!({ "model": "agy:gemini", "role": "coder", "task": "x" }),
    );
    assert!(writer.is_ok(), "writers run on a read-and-write model");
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
    assert!(out.contains("budget is used up"), "{out}");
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
            assert_eq!(st.subs[&a].info.status, "failed");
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
        &json!({ "model": model, "role": "coder", "task": "Fix the typo in a.ts" }),
    )
}

#[test]
fn writers_need_write_access_and_a_chat_that_may_edit() {
    let h = harness();
    h.settings
        .lock()
        .unwrap()
        .models
        .insert("agy:gemini".into(), SubagentAccess::Read);
    h.parent("run-1", "t1");
    assert!(
        writer(&h, "t1", "agy:gemini")
            .unwrap_err()
            .contains("review only")
    );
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
    // Claude Code in Ask: its own prompt already asked the owner.
    h.parent_in("run-4", "t4", PermissionMode::Ask, Tool::ClaudeCode);
    assert!(writer(&h, "t4", "claude:sonnet").is_ok());
    let l = h.launches.lock().unwrap();
    assert_eq!(
        l.last().unwrap(),
        &("claude:sonnet".into(), PathBuf::from("C:/repo"), true)
    );
}

#[test]
fn a_second_writer_gets_its_own_worktree_and_the_owner_merges_it() {
    let h = harness();
    h.settings.lock().unwrap().auto_merge = false;
    h.parent("run-1", "t1");
    let first = writer(&h, "t1", "claude:sonnet").unwrap();
    assert!(first.contains("editing in this chat's folder"), "{first}");
    // A reviewer doesn't count as a writer.
    h.start("t1", "local:ollama:a").unwrap();
    let second = writer(&h, "t1", "agy:gemini").unwrap();
    assert!(
        second.contains("own worktree") && second.contains("hub/w0"),
        "{second}"
    );
    let id = Harness::id_of(&second);
    assert_eq!(h.worktrees.lock().unwrap().len(), 1);
    assert!(
        h.launches
            .lock()
            .unwrap()
            .iter()
            .any(|(k, cwd, w)| k == "agy:gemini" && cwd == &PathBuf::from("C:/wt/0") && *w)
    );
    // Not mergeable until it has finished with an answer.
    assert!(h.subs.merge_into_chat(&id).is_err());
    h.finish("agy:gemini", done("Fixed the typo"));
    h.wait("t1", &id, 5);
    assert_eq!(
        h.subs.state().subs[&id].info.hub.as_ref().unwrap().merge,
        "ready"
    );
    // Not while the first writer still edits the chat's folder.
    assert!(
        h.subs
            .merge_into_chat(&id)
            .unwrap_err()
            .contains("still editing")
    );
    h.finish("claude:sonnet", done("ok"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while h
        .subs
        .state()
        .subs
        .values()
        .any(|s| s.write && s.worktree_start.is_none() && !s.ended)
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.subs.merge_into_chat(&id).unwrap(), "merged");
    let m = h.merges.lock().unwrap();
    assert_eq!(
        m[0],
        ("C:/wt/0".into(), PathBuf::from("C:/repo"), "a".repeat(40))
    );
    drop(m);
    assert!(
        h.subs
            .merge_into_chat(&id)
            .unwrap_err()
            .contains("already merged")
    );
    // The first writer is done, so the next one works in the chat's folder again.
    assert!(
        writer(&h, "t1", "claude:sonnet")
            .unwrap()
            .contains("this chat's folder")
    );
}

#[test]
fn session_labels_keep_the_newest() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..(MAX_SESSION_LABELS + 5) {
        label_session(dir.path(), &format!("t130-label-{n}"), "subagent · qa · M");
    }
    let labels = session_labels();
    assert!(!labels.contains_key("t130-label-0"), "the oldest went");
    assert!(labels.contains_key(&format!("t130-label-{}", MAX_SESSION_LABELS + 4)));
    assert!(labels.len() <= MAX_SESSION_LABELS);
}

#[test]
fn auto_merge_waits_for_the_chat_folder_writer_then_merges_once() {
    let h = harness();
    h.parent("run-1", "t1");
    writer(&h, "t1", "claude:sonnet").unwrap();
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
    // The first writer still edits the chat's folder: nothing is applied yet.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(hub(&h).merge, "ready");
    assert!(h.merges.lock().unwrap().is_empty());
    h.finish("claude:sonnet", done("ok"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while hub(&h).merge != "merged" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(hub(&h).merge, "merged");
    let deadline = Instant::now() + Duration::from_secs(5);
    while hub(&h).merge_note.is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(hub(&h).merge_note.as_deref(), Some("Merged automatically."));
    assert_eq!(h.merges.lock().unwrap().len(), 1, "merged once");
}

#[test]
fn a_failed_auto_merge_says_so_and_a_later_manual_merge_clears_it() {
    let h = harness();
    h.parent("run-1", "t1");
    writer(&h, "t1", "claude:sonnet").unwrap();
    let id = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    h.fail_merges.store(1, std::sync::atomic::Ordering::SeqCst);
    h.finish("agy:gemini", done("Fixed it"));
    h.finish("claude:sonnet", done("ok"));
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
fn auto_merge_applies_two_waiting_writers_one_after_the_other() {
    let h = harness();
    h.parent("run-1", "t1");
    writer(&h, "t1", "claude:sonnet").unwrap();
    let a = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    let b = Harness::id_of(&writer(&h, "t1", "local:ollama:a").unwrap());
    h.finish("agy:gemini", done("A"));
    h.finish("local:ollama:a", done("B"));
    h.wait("t1", &a, 5);
    h.wait("t1", &b, 5);
    assert!(
        h.merges.lock().unwrap().is_empty(),
        "the folder is still busy"
    );
    h.finish("claude:sonnet", done("ok"));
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
fn writers_in_another_chat_on_the_same_folder_get_a_worktree_and_wait() {
    let h = harness();
    h.parent("run-1", "t1");
    h.parent("run-2", "t2");
    writer(&h, "t1", "claude:sonnet").unwrap();
    // Different parent token, same chat folder: must still get its own worktree and wait.
    let second = writer(&h, "t2", "agy:gemini").unwrap();
    assert!(second.contains("in its own worktree"), "{second}");
    let id = Harness::id_of(&second);
    h.finish("agy:gemini", done("Done"));
    h.wait("t2", &id, 5);
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        h.merges.lock().unwrap().is_empty(),
        "must not merge while another chat's writer is editing the same folder"
    );
    h.finish("claude:sonnet", done("ok"));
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
    writer(&h, "t1", "claude:sonnet").unwrap();
    let ready_id = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    h.finish("agy:gemini", done("Ready"));
    h.wait("t1", &ready_id, 5);
    h.finish("claude:sonnet", done("First done"));
    // Fill past MAX_ENDED_IN_MEMORY with read-only reviewers.
    for i in 0..(MAX_ENDED_IN_MEMORY + 5) {
        let out = h
            .subs
            .call(
                "t1",
                "hub_start_subagent",
                &json!({ "model": "claude:sonnet", "role": "reviewer", "task": format!("r{i}") }),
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
            &json!({ "model": "claude:sonnet", "role": "reviewer", "task": "trigger" }),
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
                x.merge == "merged" && x.merge_note.as_deref() == Some("Merged automatically.")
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
fn stopping_a_queued_chat_writer_triggers_auto_merge() {
    let h = harness();
    h.parent("run-1", "t1");
    // A GPU reviewer holds the single GPU slot; a GPU writer takes the chat folder and queues.
    h.subs
        .call(
            "t1",
            "hub_start_subagent",
            &json!({ "model": "local:ollama:a", "role": "reviewer", "task": "hold gpu" }),
        )
        .unwrap();
    let queued_w = Harness::id_of(&writer(&h, "t1", "local:ollama:b").unwrap());
    assert!(!h.subs.state().subs[&queued_w].launched, "waiting on GPU");
    // A non-GPU writer gets a worktree because queued_w owns the chat folder, and finishes first.
    let wt = Harness::id_of(&writer(&h, "t1", "agy:gemini").unwrap());
    h.finish("agy:gemini", done("WT done"));
    h.wait("t1", &wt, 5);
    std::thread::sleep(Duration::from_millis(80));
    assert!(
        h.merges.lock().unwrap().is_empty(),
        "still waiting on queued chat-folder writer"
    );
    // Cancelling the queued writer ends it in stop() synchronously and must trigger auto_merge.
    assert!(h.subs.cancel_by_owner(&queued_w));
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.subs.state().subs[&wt]
        .info
        .hub
        .as_deref()
        .is_none_or(|x| x.merge != "merged")
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        h.subs.state().subs[&wt].info.hub.as_deref().unwrap().merge,
        "merged"
    );
}
