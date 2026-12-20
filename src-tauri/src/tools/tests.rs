use super::*;

fn touch(dir: &Path, name: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, b"").unwrap();
    p.to_string_lossy().into_owned()
}

#[test]
fn validate_rejects_bad_paths() {
    let dir = tempfile::tempdir().unwrap();
    let wrong_name = touch(dir.path(), "other.exe");
    let wrong_ext = touch(dir.path(), "claude.txt");
    assert!(
        validate_path(ToolId::Claude, &wrong_name)
            .unwrap_err()
            .contains("isn't")
    );
    assert!(
        validate_path(ToolId::Claude, &wrong_ext)
            .unwrap_err()
            .contains(".exe")
    );
    assert!(
        validate_path(ToolId::Claude, "claude.exe")
            .unwrap_err()
            .contains("full path")
    );
    let missing = dir.path().join("claude.exe");
    assert!(
        validate_path(ToolId::Claude, &missing.to_string_lossy())
            .unwrap_err()
            .contains("doesn't exist")
    );
}

#[test]
fn validate_rejects_network_and_device_paths() {
    for bad in [
        r"\\host\share\claude.exe",
        r"\\?\C:\tools\claude.exe",
        r"\\.\pipe\claude.exe",
    ] {
        assert!(
            validate_path(ToolId::Claude, bad)
                .unwrap_err()
                .contains("local drive"),
            "{bad}"
        );
    }
}

#[test]
fn paths_file_drops_entries_that_fail_the_shape_check() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("claude.exe");
    let mut map = BTreeMap::new();
    map.insert(ToolId::Claude, good.clone());
    map.insert(ToolId::Codex, PathBuf::from(r"\\host\share\codex.exe"));
    map.insert(ToolId::Strata, dir.path().join("notepad.exe"));
    write_paths_file(dir.path(), &map).unwrap();
    let loaded = read_paths_file(dir.path());
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded.get(&ToolId::Claude), Some(&good));
}

#[test]
fn validate_accepts_matching_file() {
    let dir = tempfile::tempdir().unwrap();
    let good = touch(dir.path(), "Claude.EXE");
    assert!(validate_path(ToolId::Claude, &good).is_ok());
    let agy = touch(dir.path(), "agy.cmd");
    assert!(validate_path(ToolId::Antigravity, &agy).is_ok());
    // Antigravity's file is agy, not antigravity.
    let long = touch(dir.path(), "antigravity.exe");
    assert!(validate_path(ToolId::Antigravity, &long).is_err());
}

#[test]
fn overrides_round_trip_through_the_json_file() {
    let dir = tempfile::tempdir().unwrap();
    assert!(read_paths_file(dir.path()).is_empty());
    let mut map = BTreeMap::new();
    map.insert(ToolId::Codex, PathBuf::from(r"C:\x\codex.cmd"));
    map.insert(ToolId::Antigravity, PathBuf::from(r"C:\x\agy.exe"));
    write_paths_file(dir.path(), &map).unwrap();
    assert_eq!(read_paths_file(dir.path()), map);
    let raw = std::fs::read_to_string(dir.path().join(PATHS_FILE_NAME)).unwrap();
    assert!(raw.contains("\"codex\"") && raw.contains("\"antigravity\""));
    std::fs::write(dir.path().join(PATHS_FILE_NAME), b"{ not json").unwrap();
    assert!(read_paths_file(dir.path()).is_empty());
}

#[test]
fn recipe_table() {
    assert_eq!(recipe(ToolId::Strata), None);
    assert_eq!(
        recipe(ToolId::Antigravity),
        Some(InstallRecipe::Url {
            url: "https://antigravity.google/download".into()
        })
    );
    assert_eq!(
        recipe(ToolId::Claude),
        Some(InstallRecipe::Command {
            display: "powershell.exe -NoProfile -ExecutionPolicy Bypass -Command \
                      \"irm https://claude.ai/install.ps1 | iex\""
                .into()
        })
    );
    assert_eq!(
        recipe(ToolId::Codex),
        Some(InstallRecipe::Command {
            display: "npm.cmd install -g @openai/codex".into()
        })
    );
    assert!(plan(ToolId::Strata).unwrap().is_none());
}

#[test]
fn status_and_event_shapes() {
    let v = serde_json::to_value(recipe(ToolId::Codex)).unwrap();
    assert_eq!(v["kind"], "command");
    let line = serde_json::to_value(InstallEvent::Line {
        id: ToolId::Ollama,
        line: "x".into(),
    })
    .unwrap();
    assert_eq!(line, serde_json::json!({"id": "ollama", "line": "x"}));
    let done = serde_json::to_value(InstallEvent::Done {
        id: ToolId::Claude,
        done: true,
        ok: false,
        error: Some("e".into()),
    })
    .unwrap();
    assert_eq!(
        done,
        serde_json::json!({"id": "claude", "done": true, "ok": false, "error": "e"})
    );
}

#[test]
fn version_line_skips_warnings() {
    assert_eq!(
        first_version_line("Warning: could not connect\nollama version is 0.5.1\n"),
        Some("ollama version is 0.5.1".into())
    );
    assert_eq!(first_version_line("  \n"), None);
}

#[cfg(windows)]
#[test]
fn run_install_streams_output_reports_failure_and_cancels() {
    let lines = Mutex::new(Vec::new());
    let emit = |ev: InstallEvent| {
        if let InstallEvent::Line { line, .. } = ev {
            lines.lock().unwrap().push(line);
        }
    };
    let cmd = PathBuf::from("cmd.exe");
    let ok = run_install(
        &cmd,
        os_args(&["/C", "echo hello"]),
        ToolId::Claude,
        &AtomicBool::new(false),
        Duration::from_secs(20),
        &emit,
    );
    assert!(ok.is_ok(), "{ok:?}");
    assert!(lines.lock().unwrap().iter().any(|l| l == "hello"));
    // stderr lines reach the log too, and a clean exit with stderr output is still a success.
    let err_ok = run_install(
        &cmd,
        os_args(&["/C", "echo warned 1>&2"]),
        ToolId::Claude,
        &AtomicBool::new(false),
        Duration::from_secs(20),
        &emit,
    );
    assert!(err_ok.is_ok(), "{err_ok:?}");
    assert!(lines.lock().unwrap().iter().any(|l| l == "warned"));
    let bad = run_install(
        &cmd,
        os_args(&["/C", "exit 3"]),
        ToolId::Claude,
        &AtomicBool::new(false),
        Duration::from_secs(20),
        &emit,
    );
    assert!(bad.is_err());
    let cancelled = run_install(
        &cmd,
        os_args(&["/C", "ping -n 30 127.0.0.1 >nul"]),
        ToolId::Claude,
        &AtomicBool::new(true),
        Duration::from_secs(20),
        &emit,
    );
    assert_eq!(cancelled.unwrap_err(), "The install was cancelled.");
}

#[test]
fn exited_cleanly_checks_only_the_prefix() {
    assert!(process::exited_cleanly("x stopped (exit code 0)"));
    assert!(process::exited_cleanly(
        "x stopped (exit code 0) without a reply"
    ));
    assert!(process::exited_cleanly("x stopped (exit code 0): note"));
    assert!(!process::exited_cleanly(
        "x stopped (exit code 1): child (exit code 0)"
    ));
    assert!(!process::exited_cleanly("x stopped (exit code 1)"));
}
