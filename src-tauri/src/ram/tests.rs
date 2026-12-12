use super::*;

fn p(pid: u32, parent: u32, name: &str) -> Proc {
    Proc {
        pid,
        parent,
        name: name.into(),
    }
}

const HUB: u32 = 100;

/// The hub (100) with two WebView2 processes, a Claude Code run (300 and its node child 301)
/// and Ollama (500 and its runner 501, here started from the hub's tree), plus a stranger.
fn pc() -> Vec<Proc> {
    vec![
        p(1, 0, "explorer.exe"),
        p(HUB, 1, "central-hub.exe"),
        p(200, HUB, "msedgewebview2.exe"),
        p(201, 200, "msedgewebview2.exe"),
        p(300, HUB, "claude.exe"),
        p(301, 300, "node.exe"),
        p(500, HUB, "ollama.exe"),
        p(501, 500, "ollama_llama_server.exe"),
        p(900, 1, "chrome.exe"),
    ]
}

/// 10 MB per process id hundred: 100 -> 10 MB, 301 -> 30 MB.
fn read(pid: u32) -> Option<u64> {
    (pid != 1).then_some(u64::from(pid / 100) * 10 * MB)
}

#[test]
fn the_app_is_its_own_tree_without_runs_and_local_models() {
    let taken = HashSet::from([300, 301]);
    let mut app = app_pids(HUB, &pc(), &taken);
    app.sort_unstable();
    assert_eq!(app, vec![HUB, 200, 201]);
}

#[test]
fn a_process_list_with_a_loop_still_ends() {
    let procs = vec![
        p(HUB, 7, "hub.exe"),
        p(7, HUB, "odd.exe"),
        p(8, 8, "self.exe"),
    ];
    let mut app = app_pids(HUB, &procs, &HashSet::new());
    app.sort_unstable();
    assert_eq!(app, vec![7, HUB]);
}

#[test]
fn ollama_is_found_by_name() {
    assert!(is_ollama("ollama.exe"));
    assert!(is_ollama("ollama app.exe"));
    assert!(is_ollama("ollama_llama_server.exe"));
    assert!(!is_ollama("llama-server.exe"));
}

fn tick(s: &mut State, jobs: &[(&Arc<Job>, Vec<u32>)], procs: &[Proc], at: Instant) -> RamNow {
    let pids_of = |job: &Job| {
        jobs.iter()
            .find(|(j, _)| std::ptr::eq(job, &***j))
            .map(|(_, p)| p.clone())
            .unwrap_or_default()
    };
    sample(s, HUB, procs, &read, &pids_of, (16_000, 9_000), true, at)
}

#[test]
fn a_sample_splits_the_app_runs_and_local_models() {
    let mut s = State::default();
    let job = Arc::new(Job::new().unwrap());
    let chat = Owner::Chat {
        chat_id: "c1".into(),
        run_id: "run-1".into(),
    };
    track_in(
        &mut s,
        chat.clone(),
        "Claude Code".into(),
        "claude".into(),
        &job,
    );
    let now = tick(&mut s, &[(&job, vec![300, 301])], &pc(), Instant::now());

    // Hub 10 + WebView2 20 + 20.
    assert_eq!(now.sample.app_mb, 50);
    assert_eq!(
        now.sample.agents_mb,
        BTreeMap::from([("claude".into(), 60)])
    );
    assert_eq!(
        now.sample.local_mb,
        BTreeMap::from([("ollama".into(), 100)])
    );
    assert_eq!(now.sample.free_mb, 9_000);
    assert_eq!(now.ram_total_mb, 16_000);
    assert_eq!(now.app_budget_mb, APP_BUDGET_MB);
    assert_eq!(now.local.len(), 1);
    assert_eq!(now.local[0].mb, 100);
    assert_eq!(now.tracked.len(), 1);
    assert_eq!(now.tracked[0].owner, chat);
    assert_eq!((now.tracked[0].mb, now.tracked[0].peak_mb), (60, 60));
    assert!(now.tracked[0].running);
    assert_eq!(s.history.len(), 1);
}

#[test]
fn a_run_keeps_its_peak_and_stays_listed_a_while_after_it_ends() {
    let mut s = State::default();
    let job = Arc::new(Job::new().unwrap());
    let agent = Owner::Agent {
        job_id: "j1".into(),
        agent_id: "w1".into(),
    };
    track_in(&mut s, agent, "Backend".into(), "codex".into(), &job);
    let t0 = Instant::now();
    tick(&mut s, &[(&job, vec![300, 301])], &pc(), t0);
    let now = tick(&mut s, &[(&job, vec![300])], &pc(), t0 + TICK);
    assert_eq!((now.tracked[0].mb, now.tracked[0].peak_mb), (30, 60));

    // The job is dropped when the worker ends: RAM 0, peak kept, still listed.
    drop(job);
    let now = tick(&mut s, &[], &pc(), t0 + TICK * 2);
    assert_eq!((now.tracked[0].mb, now.tracked[0].peak_mb), (0, 60));
    assert!(!now.tracked[0].running);
    assert!(now.sample.agents_mb.is_empty());

    let now = tick(&mut s, &[], &pc(), t0 + TICK * 2 + KEEP_ENDED);
    assert!(now.tracked.is_empty());
}

#[test]
fn tracking_the_same_run_again_replaces_it() {
    let mut s = State::default();
    let a = Arc::new(Job::new().unwrap());
    let b = Arc::new(Job::new().unwrap());
    track_in(&mut s, Owner::Local, "qwen".into(), "strata".into(), &a);
    track_in(&mut s, Owner::Local, "qwen".into(), "strata".into(), &b);
    assert_eq!(s.entries.len(), 1);
    let now = tick(&mut s, &[(&b, vec![900])], &pc(), Instant::now());
    // A model the hub started counts under local models, not agents.
    assert_eq!(now.sample.local_mb.get("strata"), Some(&90));
    assert!(now.sample.agents_mb.is_empty());
}

#[test]
fn two_local_models_are_tracked_apart() {
    let mut s = State::default();
    let a = Arc::new(Job::new().unwrap());
    let b = Arc::new(Job::new().unwrap());
    track_in(&mut s, Owner::Local, "qwen".into(), "strata".into(), &a);
    track_in(&mut s, Owner::Local, "llama".into(), "strata".into(), &b);
    assert_eq!(s.entries.len(), 2);
}

#[test]
fn history_keeps_one_hour() {
    let mut s = State::default();
    let t0 = Instant::now();
    for i in 0..(HISTORY as u32 + 5) {
        tick(&mut s, &[], &pc(), t0 + TICK * i);
    }
    assert_eq!(s.history.len(), HISTORY);
}

#[test]
fn the_app_peak_is_the_highest_sample() {
    let mut s = State::default();
    let t0 = Instant::now();
    tick(&mut s, &[], &pc(), t0);
    let small = vec![p(HUB, 1, "central-hub.exe")];
    let now = tick(&mut s, &[], &small, t0 + TICK);
    assert_eq!(now.sample.app_mb, 10);
    // First sample: hub + WebView2 + the unclaimed claude tree = 10+20+20+30+30.
    assert_eq!(now.app_peak_mb, 110);
}

#[test]
fn the_sample_event_is_camel_case_with_a_flat_owner() {
    let mut s = State::default();
    let job = Arc::new(Job::new().unwrap());
    let chat = Owner::Chat {
        chat_id: "c1".into(),
        run_id: "run-1".into(),
    };
    track_in(&mut s, chat, "Claude Code".into(), "claude".into(), &job);
    let now = tick(&mut s, &[(&job, vec![300])], &pc(), Instant::now());
    let v = serde_json::to_value(&now).unwrap();
    // 301 sits under the run, so it is not the app's either.
    assert_eq!(v["sample"]["appMb"], 50);
    assert_eq!(v["appBudgetMb"], 200);
    assert_eq!(v["tracked"][0]["kind"], "chat");
    assert_eq!(v["tracked"][0]["runId"], "run-1");
    assert_eq!(v["tracked"][0]["chatId"], "c1");
    assert_eq!(v["tracked"][0]["peakMb"], 30);
}
