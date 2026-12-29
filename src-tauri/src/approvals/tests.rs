use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;

type Events = Arc<Mutex<Vec<BrokerEvent>>>;

fn broker_with(timeouts: Timeouts) -> (Broker, Events) {
    let events: Events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let broker = Broker::new(
        Arc::new(move |e| sink.lock().unwrap().push(e)),
        Arc::new(move || timeouts),
    );
    (broker, events)
}

fn broker() -> (Broker, Events) {
    broker_with(Timeouts::from_minutes(Some(10)))
}

fn chat(id: &str) -> ApprovalSource {
    ApprovalSource::Chat {
        chat_id: Some(id.into()),
        model: None,
    }
}

fn cwd() -> PathBuf {
    PathBuf::from("C:\\work\\app")
}

fn bash(cmd: &str) -> Value {
    json!({ "command": cmd, "description": "test" })
}

/// Starts `tool` on a thread and returns the request id once it is pending, plus the thread.
fn ask(
    broker: &Broker,
    session: &str,
    tool: &str,
    input: Value,
) -> (String, thread::JoinHandle<Decision>) {
    let before: Vec<String> = broker.pending().into_iter().map(|r| r.id).collect();
    let (b, s, t) = (broker.clone(), session.to_string(), tool.to_string());
    let handle = thread::spawn(move || b.request(&s, &t, input).wait());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(r) = broker
            .pending()
            .into_iter()
            .find(|r| !before.contains(&r.id))
        {
            return (r.id, handle);
        }
        assert!(Instant::now() < deadline, "request never became pending");
        thread::sleep(Duration::from_millis(5));
    }
}

fn outcomes(events: &Events) -> Vec<Outcome> {
    events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            BrokerEvent::Resolved(r) => Some(r.outcome),
            _ => None,
        })
        .collect()
}

#[test]
fn allow_once_echoes_the_input_and_tells_the_ui() {
    let (b, events) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let input = json!({ "file_path": "src/a.ts", "content": "x" });
    let (id, h) = ask(&b, &s.id, "Write", input.clone());
    assert_eq!(s.waiting.load(Ordering::SeqCst), 1);
    let req = &b.pending()[0];
    assert_eq!(req.kind, RequestKind::File);
    assert_eq!(req.target, "src/a.ts");
    assert_eq!(req.rule.as_deref(), Some("Write(src/a.ts)"));
    assert!(req.expires_at_ms.is_some());
    b.answer(&id, Answer::AllowOnce).unwrap();
    assert_eq!(
        h.join().unwrap(),
        Decision::Allow {
            updated_input: input
        }
    );
    assert!(b.pending().is_empty());
    assert_eq!(s.waiting.load(Ordering::SeqCst), 0);
    assert!(matches!(
        events.lock().unwrap().first(),
        Some(BrokerEvent::Requested(_))
    ));
    assert_eq!(outcomes(&events), vec![Outcome::Allowed]);
    // A second answer to the same request is refused, not applied twice.
    assert!(b.answer(&id, Answer::AllowOnce).is_err());
}

#[test]
fn deny_with_and_without_a_reason() {
    let (b, events) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let (id, h) = ask(&b, &s.id, "Bash", bash("npm test"));
    b.answer(&id, Answer::Deny { reason: None }).unwrap();
    match h.join().unwrap() {
        Decision::Deny { message } => assert!(message.contains("denied"), "{message}"),
        other => panic!("{other:?}"),
    }
    let (id, h) = ask(&b, &s.id, "Bash", bash("npm test"));
    b.answer(
        &id,
        Answer::Deny {
            reason: Some("  use the build folder  ".into()),
        },
    )
    .unwrap();
    match h.join().unwrap() {
        Decision::Deny { message } => {
            assert!(
                message.ends_with("Their reason: use the build folder"),
                "{message}"
            )
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(outcomes(&events), vec![Outcome::Denied, Outcome::Denied]);
}

#[test]
fn timeout_denies_and_says_it_timed_out() {
    let (b, events) = broker_with(Timeouts {
        normal: Some(Duration::from_millis(100)),
        plan: Some(Duration::from_millis(100)),
    });
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let started = Instant::now();
    match b.request(&s.id, "Bash", bash("npm test")).wait() {
        Decision::Deny { message } => assert!(message.contains("timed out"), "{message}"),
        other => panic!("{other:?}"),
    }
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(b.pending().is_empty());
    assert_eq!(outcomes(&events), vec![Outcome::TimedOut]);
    // A plan that times out is told to keep planning, never approved.
    match b
        .request(&s.id, "ExitPlanMode", json!({ "plan": "# Plan" }))
        .wait()
    {
        Decision::Deny { message } => assert!(message.contains("Keep planning"), "{message}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn plans_wait_longer_and_never_means_never() {
    let t = Timeouts::from_minutes(Some(10));
    assert_eq!(t.normal, Some(Duration::from_secs(600)));
    assert_eq!(t.plan, Some(Duration::from_secs(1800)));
    assert_eq!(
        Timeouts::from_minutes(None),
        Timeouts {
            normal: None,
            plan: None
        }
    );

    let (b, _) = broker_with(Timeouts::from_minutes(None));
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let (id, h) = ask(&b, &s.id, "Bash", bash("npm test"));
    assert_eq!(b.pending()[0].expires_at_ms, None);
    thread::sleep(Duration::from_millis(200));
    assert!(
        !h.is_finished(),
        "a never-timeout request must keep waiting"
    );
    b.answer(&id, Answer::AllowOnce).unwrap();
    assert!(matches!(h.join().unwrap(), Decision::Allow { .. }));
}

#[test]
fn saved_rule_matches_only_the_exact_request_in_the_same_chat() {
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let (id, h) = ask(&b, &s.id, "Bash", bash("npm test"));
    // An identical request already waiting passes together with the saved one.
    let (_twin, twin) = ask(&b, &s.id, "Bash", bash("npm test"));
    b.answer(&id, Answer::AllowAlways).unwrap();
    assert!(matches!(h.join().unwrap(), Decision::Allow { .. }));
    assert!(matches!(twin.join().unwrap(), Decision::Allow { .. }));

    // The same command again: allowed without a dialog.
    let w = b.request(&s.id, "Bash", bash("npm test"));
    assert!(w.id().is_none());
    assert!(matches!(w.wait(), Decision::Allow { .. }));

    // Not a prefix, not another tool, not another chat.
    for (tool, input) in [
        ("Bash", bash("npm test -- --watch")),
        ("PowerShell", bash("npm test")),
    ] {
        let w = b.request(&s.id, tool, input);
        assert!(w.id().is_some(), "{tool} should ask");
        b.cancel_session(&s.id);
        let _ = w.wait();
    }
    let other = b.open_session(chat("c2"), cwd()).unwrap();
    let w = b.request(&other.id, "Bash", bash("npm test"));
    assert!(w.id().is_some());
    b.cancel_session(&other.id);
    let _ = w.wait();

    // A later run of the same chat keeps the rule.
    b.close_session(&s.id);
    let again = b.open_session(chat("c1"), cwd()).unwrap();
    assert!(
        b.request(&again.id, "Bash", bash("npm test"))
            .id()
            .is_none()
    );
}

#[test]
fn risky_commands_plans_and_outside_paths_can_only_be_allowed_once() {
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    for cmd in [
        "npm test | tee out.txt",
        "echo hi > a.txt",
        "cd x; npm test",
        "npm ci && npm test",
        "echo `whoami`",
        "echo $(whoami)",
        "rm -rf build",
        "del /q build",
        "rmdir build",
        "Remove-Item -Recurse build",
        "git rm a.txt",
    ] {
        let (id, h) = ask(&b, &s.id, "Bash", bash(cmd));
        let req = b.pending().into_iter().find(|r| r.id == id).unwrap();
        assert!(req.rule.is_none(), "{cmd} must not be saveable");
        assert!(req.rule_blocked.is_some());
        assert!(b.answer(&id, Answer::AllowAlways).is_err(), "{cmd}");
        // The refused save leaves it pending; allow once still works.
        b.answer(&id, Answer::AllowOnce).unwrap();
        assert!(matches!(h.join().unwrap(), Decision::Allow { .. }));
    }
    let (id, h) = ask(&b, &s.id, "ExitPlanMode", json!({ "plan": "# P" }));
    assert_eq!(b.pending()[0].kind, RequestKind::Plan);
    assert!(b.answer(&id, Answer::AllowAlways).is_err());
    b.answer(&id, Answer::Deny { reason: None }).unwrap();
    let _ = h.join();
    // Plans are never saved: the next one asks again.
    let w = b.request(&s.id, "ExitPlanMode", json!({ "plan": "# P" }));
    assert!(w.id().is_some());
    b.cancel_session(&s.id);
    let _ = w.wait();

    for path in ["C:\\other\\a.txt", "..\\a.txt", "C:\\work\\app\\..\\x"] {
        let (id, h) = ask(&b, &s.id, "Write", json!({ "file_path": path }));
        assert!(b.answer(&id, Answer::AllowAlways).is_err(), "{path}");
        b.answer(&id, Answer::AllowOnce).unwrap();
        let _ = h.join();
    }
    for path in [
        "C:\\work\\app\\src\\a.txt",
        "c:/work/app/b.txt",
        "src\\c.txt",
    ] {
        let (id, h) = ask(&b, &s.id, "Write", json!({ "file_path": path }));
        b.answer(&id, Answer::AllowAlways).unwrap();
        let _ = h.join();
    }
}

#[test]
fn stop_and_run_end_deny_pending_and_leave_nothing_behind() {
    let (b, events) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let (_, h1) = ask(&b, &s.id, "Bash", bash("npm test"));
    let (_, h2) = ask(&b, &s.id, "Write", json!({ "file_path": "a.txt" }));
    let other = b.open_session(chat("c2"), cwd()).unwrap();
    let (_, h3) = ask(&b, &other.id, "Bash", bash("npm test"));

    b.cancel_session(&s.id);
    for h in [h1, h2] {
        assert!(matches!(h.join().unwrap(), Decision::Deny { .. }));
    }
    assert_eq!(b.pending().len(), 1, "other runs keep waiting");
    assert_eq!(s.waiting.load(Ordering::SeqCst), 0);

    // Closing the run (process exit) forgets its token; later requests are denied at once.
    b.close_session(&other.id);
    assert!(matches!(h3.join().unwrap(), Decision::Deny { .. }));
    assert!(b.pending().is_empty());
    assert!(b.session_for_token(&other.token).is_none());
    assert_eq!(
        b.session_for_token(&s.token).as_deref(),
        Some(s.id.as_str())
    );
    assert!(b.request(&other.id, "Bash", bash("ls")).id().is_none());
    assert_eq!(
        outcomes(&events),
        vec![Outcome::Cancelled, Outcome::Cancelled, Outcome::Cancelled]
    );
}

#[test]
fn shutdown_denies_everything_and_refuses_new_runs() {
    let (b, _) = broker_with(Timeouts::from_minutes(None));
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let job = b
        .open_session(
            ApprovalSource::Job {
                job_id: "j1".into(),
                task_id: "t1".into(),
                agent_id: "w1".into(),
                role: "Builder".into(),
                provider: "claudeCode".into(),
                model: "sonnet".into(),
            },
            cwd(),
        )
        .unwrap();
    let (_, h1) = ask(&b, &s.id, "Bash", bash("npm test"));
    let (_, h2) = ask(&b, &job.id, "Bash", bash("npm test"));
    b.shutdown();
    for h in [h1, h2] {
        match h.join().unwrap() {
            Decision::Deny { message } => assert!(message.contains("closing")),
            other => panic!("{other:?}"),
        }
    }
    assert!(b.pending().is_empty());
    assert!(b.session_for_token(&s.token).is_none());
    assert!(b.open_session(chat("c3"), cwd()).is_err());
    assert!(matches!(
        b.request(&s.id, "Bash", bash("ls")).wait(),
        Decision::Deny { .. }
    ));
}

#[test]
fn a_new_chat_keeps_rules_saved_before_its_id_arrived() {
    let (b, _) = broker();
    let s = b
        .open_session(
            ApprovalSource::Chat {
                chat_id: None,
                model: None,
            },
            cwd(),
        )
        .unwrap();
    let (id, h) = ask(&b, &s.id, "Bash", bash("npm test"));
    b.answer(&id, Answer::AllowAlways).unwrap();
    let _ = h.join();
    b.set_chat(&s.id, "new-chat", "claude-haiku-5-5");
    let w = b.request(&s.id, "Write", json!({ "file_path": "a.txt" }));
    assert!(matches!(
        &b.pending()[0].source,
        ApprovalSource::Chat { chat_id: Some(c), model: Some(m) } if c == "new-chat" && m == "claude-haiku-5-5"
    ));
    b.cancel_session(&s.id);
    let _ = w.wait();
    b.close_session(&s.id);
    let next = b.open_session(chat("new-chat"), cwd()).unwrap();
    assert!(b.request(&next.id, "Bash", bash("npm test")).id().is_none());
}

#[test]
fn job_rules_belong_to_one_worker() {
    let (b, _) = broker();
    let worker = |agent: &str| ApprovalSource::Job {
        job_id: "j1".into(),
        task_id: "t1".into(),
        agent_id: agent.into(),
        role: "Builder".into(),
        provider: "claudeCode".into(),
        model: "sonnet".into(),
    };
    let w1 = b.open_session(worker("w1"), cwd()).unwrap();
    let w2 = b.open_session(worker("w2"), cwd()).unwrap();
    let (id, h) = ask(&b, &w1.id, "Bash", bash("npm test"));
    b.answer(&id, Answer::AllowAlways).unwrap();
    let _ = h.join();
    assert!(b.request(&w1.id, "Bash", bash("npm test")).id().is_none());
    let w = b.request(&w2.id, "Bash", bash("npm test"));
    assert!(w.id().is_some(), "other workers still ask");
    b.close_session(&w2.id);
    let _ = w.wait();
}

#[test]
fn approving_a_plan_with_accept_edits_lets_later_edits_through() {
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let (id, h) = ask(&b, &s.id, "Bash", bash("npm test"));
    assert!(b.answer(&id, Answer::ApprovePlanAcceptEdits).is_err());
    b.answer(&id, Answer::AllowOnce).unwrap();
    let _ = h.join();
    let (id, h) = ask(&b, &s.id, "ExitPlanMode", json!({ "plan": "# P" }));
    b.answer(&id, Answer::ApprovePlanAcceptEdits).unwrap();
    assert!(matches!(h.join().unwrap(), Decision::Allow { .. }));
    assert!(
        b.request(&s.id, "Edit", json!({ "file_path": "a.txt" }))
            .id()
            .is_none()
    );
    // Commands still ask.
    let w = b.request(&s.id, "Bash", bash("npm run build"));
    assert!(w.id().is_some());
    b.cancel_session(&s.id);
    let _ = w.wait();
}

#[test]
fn prompt_tool_answers_follow_the_cli_contract() {
    let input = json!({ "file_path": "a.txt", "content": "hi" });
    let allow = server::call_result(&Decision::Allow {
        updated_input: input.clone(),
    });
    let text = allow["content"][0]["text"].as_str().unwrap();
    let v: Value = serde_json::from_str(text).unwrap();
    assert_eq!(v, json!({ "behavior": "allow", "updatedInput": input }));
    assert_eq!(allow["content"][0]["type"], "text");

    let deny = server::call_result(&Decision::Deny {
        message: "no thanks".into(),
    });
    let v: Value = serde_json::from_str(deny["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(v, json!({ "behavior": "deny", "message": "no thanks" }));
}

#[test]
fn dispatch_maps_a_cli_request_to_the_broker() {
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let list = server::dispatch(&b, &s.id, json!(1), "tools/list", Value::Null);
    assert_eq!(list["result"]["tools"][0]["name"], "approve");

    let answerer = {
        let b = b.clone();
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while b.pending().is_empty() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            let r = b.pending().remove(0);
            assert_eq!(r.tool_name, "Write");
            assert_eq!(r.input["file_path"], "out.txt");
            b.answer(&r.id, Answer::AllowOnce).unwrap();
        })
    };
    let params = json!({
        "name": "approve",
        "arguments": {
            "tool_name": "Write",
            "input": { "file_path": "out.txt", "content": "x" },
            "tool_use_id": "toolu_1"
        },
        "_meta": {}
    });
    let reply = server::dispatch(&b, &s.id, json!(7), "tools/call", params);
    answerer.join().unwrap();
    assert_eq!(reply["id"], 7);
    let v: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(v["behavior"], "allow");
    assert_eq!(v["updatedInput"]["content"], "x");

    let bad = server::dispatch(
        &b,
        &s.id,
        json!(8),
        "tools/call",
        json!({ "name": "approve", "arguments": {} }),
    );
    assert_eq!(bad["error"]["code"], -32602);
}

#[test]
fn accept_edits_after_a_plan_only_covers_paths_inside_the_work_folder() {
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let (id, h) = ask(&b, &s.id, "ExitPlanMode", json!({ "plan": "# P" }));
    b.answer(&id, Answer::ApprovePlanAcceptEdits).unwrap();
    let _ = h.join();
    for path in ["src\\a.ts", "C:\\work\\app\\src\\a.ts", "c:/work/app/b.ts"] {
        for tool in ["Edit", "Write", "MultiEdit", "NotebookEdit"] {
            let w = b.request(&s.id, tool, json!({ "file_path": path }));
            assert!(w.id().is_none(), "{tool} {path} should pass");
        }
    }
    for path in [
        "C:\\other\\a.txt",
        "D:\\work\\app\\a.txt",
        "..\\a.txt",
        "C:\\work\\app\\..\\x",
        "C:foo.txt",
        "\\Windows\\win.ini",
    ] {
        let w = b.request(&s.id, "Write", json!({ "file_path": path }));
        assert!(w.id().is_some(), "{path} must still ask");
        b.cancel_session(&s.id);
        let _ = w.wait();
    }
}

#[test]
fn delete_verbs_are_found_by_file_name_and_git_clean_is_once_only() {
    for cmd in [
        "/bin/rm -rf build",
        "C:\\Windows\\System32\\cmd.exe /c del x",
        "C:\\tools\\rm.exe a",
        "unlink a.txt",
        "git clean -fd",
        "git -C repo clean -n",
        "\"C:\\Program Files\\Git\\usr\\bin\\rm.exe\" a",
    ] {
        assert!(once_only_command(cmd), "{cmd}");
    }
    for cmd in [
        "npm test",
        "git status",
        "git commit -m cleanup",
        "cargo build --release",
        "ls src/rm/file.txt",
        "echo format",
    ] {
        assert!(!once_only_command(cmd), "{cmd}");
    }
}

#[test]
fn drive_relative_paths_are_not_inside_the_work_folder() {
    let root = cwd();
    assert!(inside(&root, "C:\\work\\app\\a.txt"));
    assert!(inside(&root, "src\\a.txt"));
    assert!(!inside(&root, "C:a.txt"));
    assert!(!inside(&root, "c:src\\a.txt"));
    assert!(!inside(&root, "D:\\work\\app\\a.txt"));
    assert!(!inside(&root, "..\\a.txt"));
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), root).unwrap();
    let (id, h) = ask(&b, &s.id, "Write", json!({ "file_path": "C:a.txt" }));
    assert!(b.answer(&id, Answer::AllowAlways).is_err());
    b.answer(&id, Answer::AllowOnce).unwrap();
    let _ = h.join();
}

#[test]
fn deleting_a_chat_drops_its_rules_and_pending_requests() {
    let (b, events) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let other = b.open_session(chat("c2"), cwd()).unwrap();
    for session in [&s.id, &other.id] {
        let (id, h) = ask(&b, session, "Bash", bash("npm test"));
        b.answer(&id, Answer::AllowAlways).unwrap();
        let _ = h.join();
    }
    assert!(b.request(&s.id, "Bash", bash("npm test")).id().is_none());
    let (_, waiting) = ask(&b, &s.id, "Bash", bash("npm run build"));
    let (_, other_waiting) = ask(&b, &other.id, "Bash", bash("npm run build"));

    b.forget_chat("c1");
    assert!(matches!(waiting.join().unwrap(), Decision::Deny { .. }));
    assert_eq!(b.pending().len(), 1, "other chats keep waiting");
    assert!(outcomes(&events).contains(&Outcome::Cancelled));
    // The rule is gone: the same command asks again. The other chat's rule stays.
    let w = b.request(&s.id, "Bash", bash("npm test"));
    assert!(w.id().is_some());
    b.cancel_session(&s.id);
    let _ = w.wait();
    assert!(
        b.request(&other.id, "Bash", bash("npm test"))
            .id()
            .is_none()
    );
    b.cancel_session(&other.id);
    let _ = other_waiting.join();
}

#[test]
fn leaving_ask_every_time_clears_the_chats_rules_but_not_pending_requests() {
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let (id, h) = ask(&b, &s.id, "Bash", bash("npm test"));
    b.answer(&id, Answer::AllowAlways).unwrap();
    let _ = h.join();
    let (_, waiting) = ask(&b, &s.id, "Bash", bash("npm run build"));
    b.forget_chat_rules("c1");
    assert_eq!(b.pending().len(), 1);
    let w = b.request(&s.id, "Bash", bash("npm test"));
    assert!(w.id().is_some(), "the rule is gone");
    b.cancel_session(&s.id);
    let _ = w.wait();
    let _ = waiting.join();
}

#[test]
fn the_cli_waits_as_long_as_the_approval_timeout_allows() {
    let min = |m| Timeouts::from_minutes(m);
    // Longest wait (plans: at least 30 min) plus a minute.
    assert_eq!(mcp_tool_timeout_ms(min(Some(2))), (30 * 60 + 60) * 1000);
    assert_eq!(mcp_tool_timeout_ms(min(Some(10))), (30 * 60 + 60) * 1000);
    assert_eq!(mcp_tool_timeout_ms(min(Some(30))), (30 * 60 + 60) * 1000);
    assert_eq!(mcp_tool_timeout_ms(min(None)), 24 * 60 * 60 * 1000);
    let long = Timeouts {
        normal: Some(Duration::from_secs(2 * 3600)),
        plan: Some(Duration::from_secs(2 * 3600)),
    };
    assert_eq!(mcp_tool_timeout_ms(long), (2 * 3600 + 60) * 1000);
    assert!(
        mcp_tool_timeout_ms(min(Some(10))) > 60_000,
        "past the CLI's default 60 s"
    );
}

#[test]
fn arming_a_run_sets_the_mcp_tool_timeout_from_the_current_setting() {
    use crate::providers::{PermissionMode, claude_cli};
    let minutes = Arc::new(Mutex::new(Some(10u64)));
    let src = Arc::clone(&minutes);
    let b = Broker::new(
        Arc::new(|_| {}),
        Arc::new(move || Timeouts::from_minutes(*src.lock().unwrap())),
    );
    let dir = tempfile::TempDir::new().unwrap();
    let approvals = Approvals::new(b, dir.path().join("runtime"));
    let env_of = |mode: PermissionMode| {
        let session = approvals.open(chat("c1"), &cwd(), None).unwrap();
        let mut cmd = claude_cli::new_command("c".into(), cwd(), "hi", mode, "haiku", None);
        let armed = session.arm(&mut cmd, mode);
        let value = cmd
            .env
            .iter()
            .find(|(k, _)| k == MCP_TOOL_TIMEOUT_ENV)
            .map(|(_, v)| v.clone());
        (armed, value)
    };
    assert_eq!(env_of(PermissionMode::Ask), (true, Some("1860000".into())));
    assert_eq!(env_of(PermissionMode::Plan), (true, Some("1860000".into())));
    // Modes that never ask get no prompt tool and no timeout override.
    assert_eq!(env_of(PermissionMode::AcceptEdits), (false, None));
    assert_eq!(env_of(PermissionMode::FullAccess), (false, None));
    // Read at spawn: a changed setting applies to the next run.
    *minutes.lock().unwrap() = None;
    assert_eq!(env_of(PermissionMode::Ask), (true, Some("86400000".into())));
    approvals.shutdown();
}

fn post(port: u16, token: Option<&str>, body: &str) -> (u16, String) {
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.write_all(raw.as_bytes()).unwrap();
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).unwrap();
    let text = String::from_utf8_lossy(&resp).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let code = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (code, body.to_string())
}

#[test]
fn server_rejects_bad_tokens_and_answers_good_ones() {
    let (b, _) = broker();
    let dir = tempfile::TempDir::new().unwrap();
    let approvals = Approvals::new(b.clone(), dir.path().join("runtime"));
    let base = dir.path().join("shared.json");
    std::fs::write(
        &base,
        r#"{"mcpServers":{"docs":{"type":"stdio","command":"docs-mcp"}}}"#,
    )
    .unwrap();
    let session = approvals.open(chat("c1"), &cwd(), Some(&base)).unwrap();
    let path = session.config_path().to_path_buf();
    let cfg: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    // The job's shared servers stay; the approval server is added beside them.
    assert_eq!(cfg["mcpServers"]["docs"]["command"], "docs-mcp");
    let entry = &cfg["mcpServers"]["hub_approval"];
    let url = entry["url"].as_str().unwrap();
    let port: u16 = url
        .trim_start_matches("http://127.0.0.1:")
        .trim_end_matches("/mcp")
        .parse()
        .unwrap();
    let token = entry["headers"]["Authorization"]
        .as_str()
        .unwrap()
        .trim_start_matches("Bearer ")
        .to_string();
    assert_eq!(token.len(), 64);

    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    assert_eq!(post(port, None, init).0, 401);
    assert_eq!(post(port, Some(&"0".repeat(64)), init).0, 401);
    let (code, body) = post(port, Some(&token), init);
    assert_eq!(code, 200);
    assert!(body.contains("central-hub-approval"));

    let answerer = {
        let b = b.clone();
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while b.pending().is_empty() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(5));
            }
            let id = b.pending()[0].id.clone();
            b.answer(
                &id,
                Answer::Deny {
                    reason: Some("not now".into()),
                },
            )
            .unwrap();
        })
    };
    let call = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"approve","arguments":{"tool_name":"Bash","input":{"command":"npm test"},"tool_use_id":"t"}}}"#;
    let (code, body) = post(port, Some(&token), call);
    answerer.join().unwrap();
    assert_eq!(code, 200);
    let v: Value = serde_json::from_str(&body).unwrap();
    let decision: Value =
        serde_json::from_str(v["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(decision["behavior"], "deny");
    assert!(decision["message"].as_str().unwrap().contains("not now"));

    // Ending the run deletes its config and its token stops working.
    drop(session);
    assert!(!path.exists());
    assert_eq!(post(port, Some(&token), init).0, 401);
    approvals.shutdown();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

/// Live check against the real Claude Code CLI with Haiku (T-065). Ignored by default: it
/// needs `claude` signed in and spends a few cents. Run from `src-tauri` with:
/// `cargo test approvals::tests::live_claude_cli -- --ignored --nocapture`
#[test]
#[ignore]
fn live_claude_cli_write_is_allowed_then_denied() {
    use crate::providers::{PermissionMode, ProviderEvent, claude_cli, process};

    let home = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE"));
    let exe = crate::chats::runs::find_claude(&home).expect("claude on PATH");
    let tmp = tempfile::TempDir::new().unwrap();
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let (b, _) = broker();
    let approvals = Approvals::new(b.clone(), tmp.path().join("runtime"));

    let run = |file: &str, answer: Answer, delay: Duration| -> Vec<ProviderEvent> {
        let session = approvals
            .open(
                ApprovalSource::Chat {
                    chat_id: None,
                    model: None,
                },
                &work,
                None,
            )
            .unwrap();
        let prompt = format!(
            "Use the Write tool to create the file {file} in the current folder with the text hello. \
             Do nothing else. If the write is denied, stop and say DENIED."
        );
        let mut cmd = claude_cli::new_command(
            exe.clone(),
            work.clone(),
            &prompt,
            PermissionMode::Ask,
            "haiku",
            None,
        );
        cmd.args.extend([
            "--no-session-persistence".into(),
            "--strict-mcp-config".into(),
        ]);
        assert!(session.arm(&mut cmd, PermissionMode::Ask));
        let mut parser = claude_cli::Parser::default();
        let task = session
            .start(
                cmd,
                Box::new(move |l| parser.line(l)),
                process::Limits::default(),
            )
            .unwrap();
        let b2 = b.clone();
        let answerer = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(120);
            loop {
                if let Some(r) = b2.pending().into_iter().find(|r| r.tool_name == "Write") {
                    // The owner takes their time: the CLI must still be waiting (T-065).
                    thread::sleep(delay);
                    b2.answer(&r.id, answer).unwrap();
                    return true;
                }
                if Instant::now() > deadline {
                    return false;
                }
                thread::sleep(Duration::from_millis(50));
            }
        });
        let events: Vec<ProviderEvent> = task.events.iter().collect();
        assert!(
            answerer.join().unwrap(),
            "no Write request reached the broker"
        );
        events
    };

    let events = run("allowed.txt", Answer::AllowOnce, Duration::ZERO);
    assert!(
        matches!(events.last(), Some(ProviderEvent::Done { .. })),
        "{events:?}"
    );
    assert_eq!(
        std::fs::read_to_string(work.join("allowed.txt"))
            .unwrap()
            .trim(),
        "hello"
    );

    let events = run(
        "denied.txt",
        Answer::Deny {
            reason: Some("test denial".into()),
        },
        Duration::ZERO,
    );
    assert!(
        matches!(events.last(), Some(ProviderEvent::Done { .. })),
        "{events:?}"
    );
    assert!(!work.join("denied.txt").exists());

    // An answer after more than the CLI's default 60 s MCP tool timeout still reaches it
    // (MCP_TOOL_TIMEOUT). HUB_LIVE_APPROVAL_DELAY_SECS overrides the 75 s.
    let secs = std::env::var("HUB_LIVE_APPROVAL_DELAY_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(75);
    let events = run("slow.txt", Answer::AllowOnce, Duration::from_secs(secs));
    assert!(
        matches!(events.last(), Some(ProviderEvent::Done { .. })),
        "{events:?}"
    );
    assert_eq!(
        std::fs::read_to_string(work.join("slow.txt"))
            .unwrap()
            .trim(),
        "hello",
        "a slow allow must still write the file"
    );
    assert!(
        std::fs::read_dir(tmp.path().join("runtime"))
            .unwrap()
            .next()
            .is_none(),
        "config files are deleted when runs end"
    );
    approvals.shutdown();
}

fn question() -> Value {
    json!({ "questions": [{
        "question": "Which retry strategy?",
        "header": "Retry",
        "multiSelect": false,
        "options": [
            { "label": "Exponential backoff", "description": "Grows each time." },
            { "label": "Fixed interval", "description": "Same wait each time." }
        ]
    }] })
}

#[test]
fn a_question_is_answered_with_choices_in_the_tool_input() {
    let (b, events) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let (id, h) = ask(&b, &s.id, "AskUserQuestion", question());
    let req = &b.pending()[0];
    assert_eq!(req.kind, RequestKind::Question);
    assert!(req.rule.is_none());
    // Allowing it as it stands would give the agent no answer.
    assert!(b.answer(&id, Answer::AllowOnce).is_err());
    assert!(b.answer(&id, Answer::AllowAlways).is_err());
    let mut answers = std::collections::BTreeMap::new();
    answers.insert(
        "Which retry strategy?".to_string(),
        "Fixed interval".to_string(),
    );
    b.answer(&id, Answer::Question { answers }).unwrap();
    match h.join().unwrap() {
        Decision::Allow { updated_input } => {
            assert_eq!(updated_input["questions"], question()["questions"]);
            assert_eq!(
                updated_input["answers"]["Which retry strategy?"],
                "Fixed interval"
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(outcomes(&events), vec![Outcome::Allowed]);
}

#[test]
fn skipping_a_question_tells_the_agent_and_choices_fit_only_questions() {
    let (b, _events) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let (id, h) = ask(&b, &s.id, "AskUserQuestion", question());
    b.answer(&id, Answer::Deny { reason: None }).unwrap();
    match h.join().unwrap() {
        Decision::Deny { message } => assert!(message.contains("skipped"), "{message}"),
        other => panic!("{other:?}"),
    }
    let (id, h) = ask(&b, &s.id, "Bash", bash("npm test"));
    let answers = std::collections::BTreeMap::new();
    assert!(b.answer(&id, Answer::Question { answers }).is_err());
    b.answer(&id, Answer::Deny { reason: None }).unwrap();
    let _ = h.join();
}

#[test]
fn the_answer_the_page_sends_for_a_question_parses() {
    // The exact JSON `answerApproval` sends from src/approvals/api.ts.
    let a: Answer = serde_json::from_value(json!({
        "kind": "question",
        "answers": { "Which retry strategy?": "Fixed interval", "Anything else?": "No, thanks" }
    }))
    .unwrap();
    match a {
        Answer::Question { answers } => {
            assert_eq!(answers.len(), 2);
            assert_eq!(answers["Which retry strategy?"], "Fixed interval");
        }
        other => panic!("{other:?}"),
    }
    let skip: Answer = serde_json::from_value(json!({ "kind": "deny" })).unwrap();
    assert!(matches!(skip, Answer::Deny { reason: None }));
    assert!(serde_json::from_value::<Answer>(json!({ "kind": "question" })).is_err());
}

#[test]
fn an_unanswered_question_times_out_and_tells_the_agent() {
    let (b, events) = broker_with(Timeouts {
        normal: Some(Duration::from_millis(100)),
        plan: Some(Duration::from_millis(100)),
    });
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    match b.request(&s.id, "AskUserQuestion", question()).wait() {
        Decision::Deny { message } => {
            assert!(
                message.contains("hasn't answered your question"),
                "{message}"
            );
            assert!(message.contains("timed out"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    assert!(b.pending().is_empty());
    assert_eq!(outcomes(&events), vec![Outcome::TimedOut]);
}

#[test]
fn a_questions_only_run_refuses_everything_but_questions() {
    let (b, _events) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    b.set_questions_only(&s.id);
    // A command is refused at once, with nothing waiting on the owner.
    match b.request(&s.id, "Bash", bash("dir")).wait() {
        Decision::Deny { message } => assert!(message.contains("permission mode")),
        other => panic!("{other:?}"),
    }
    assert!(b.pending().is_empty());
    // A question still becomes a card.
    let (id, h) = ask(&b, &s.id, "AskUserQuestion", question());
    assert_eq!(b.pending()[0].kind, RequestKind::Question);
    let mut answers = std::collections::BTreeMap::new();
    answers.insert(
        "Which retry strategy?".to_string(),
        "Fixed interval".to_string(),
    );
    b.answer(&id, Answer::Question { answers }).unwrap();
    assert!(matches!(h.join().unwrap(), Decision::Allow { .. }));
}

#[test]
fn an_antigravity_request_names_its_agent_and_another_folder_is_once_only() {
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    b.set_asker(&s.id, "Antigravity", Some("Subagent (Gemini)".into()));
    let (id, h) = ask(
        &b,
        &s.id,
        "run_command",
        json!({ "command": "npm test", "cwd": "c:/work/app/" }),
    );
    let req = &b.pending()[0];
    assert_eq!(req.agent, "Antigravity");
    assert_eq!(req.asker.as_deref(), Some("Subagent (Gemini)"));
    assert_eq!(req.rule.as_deref(), Some("run_command(npm test)"));
    b.answer(&id, Answer::AllowAlways).unwrap();
    assert!(matches!(h.join().unwrap(), Decision::Allow { .. }));
    // The saved rule is for the chat's folder: the same words elsewhere ask again.
    let (id, h) = ask(
        &b,
        &s.id,
        "run_command",
        json!({ "command": "npm test", "cwd": "D:\\other" }),
    );
    assert!(
        b.pending()[0]
            .rule_blocked
            .as_deref()
            .unwrap()
            .contains("another folder")
    );
    b.answer(&id, Answer::Deny { reason: None }).unwrap();
    assert!(matches!(h.join().unwrap(), Decision::Deny { .. }));
}

#[test]
fn on_auto_the_safe_list_passes_and_the_rest_asks() {
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    b.offer_auto(&s.id);
    b.set_auto(&s.id);
    assert!(b.request(&s.id, "Bash", bash("npm test")).id().is_none());
    let (id, h) = ask(&b, &s.id, "Bash", bash("git push --force"));
    assert!(!b.pending()[0].can_switch_auto, "it is on Auto already");
    assert!(b.answer(&id, Answer::AllowSwitchAuto).is_err());
    b.answer(&id, Answer::Deny { reason: None }).unwrap();
    assert!(matches!(h.join().unwrap(), Decision::Deny { .. }));
}

#[test]
fn allow_and_switch_to_auto_answers_the_safe_requests_of_that_run_only() {
    let (b, _) = broker();
    let s = b.open_session(chat("c1"), cwd()).unwrap();
    let other = b.open_session(chat("c2"), cwd()).unwrap();
    b.offer_auto(&s.id);
    let (first, first_h) = ask(&b, &s.id, "Bash", bash("npm install"));
    let (_, safe_h) = ask(&b, &s.id, "Bash", bash("npm test"));
    let (risky, risky_h) = ask(&b, &s.id, "Bash", bash("git push"));
    let (elsewhere, other_h) = ask(&b, &other.id, "Bash", bash("npm test"));
    assert!(
        b.answer(&elsewhere, Answer::AllowSwitchAuto).is_err(),
        "not offered there"
    );
    b.answer(&first, Answer::AllowSwitchAuto).unwrap();
    assert!(matches!(first_h.join().unwrap(), Decision::Allow { .. }));
    assert!(matches!(safe_h.join().unwrap(), Decision::Allow { .. }));
    let left: Vec<String> = b.pending().into_iter().map(|r| r.id).collect();
    assert_eq!(left, vec![risky, elsewhere]);
    assert!(b.request(&s.id, "Bash", bash("git status")).id().is_none());
    b.cancel_session(&s.id);
    b.cancel_session(&other.id);
    let _ = (risky_h.join(), other_h.join());
}
