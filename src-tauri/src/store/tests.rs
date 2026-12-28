use tempfile::TempDir;

use super::*;

fn sample_agent(id: &str) -> AgentSpec {
    AgentSpec {
        id: id.to_string(),
        role: "Coder".to_string(),
        role_kind: None,
        provider: ProviderKind::Ollama,
        model: "qwen38-27b-64k".to_string(),
        effort: Some(Effort::High),
        harness: HarnessKind::HubToolLoop,
        count: 2,
        use_in_chats: None,
    }
}

fn sample_preset(id: &str, name: &str) -> RosterPreset {
    RosterPreset {
        id: id.to_string(),
        name: name.to_string(),
        agents: vec![
            AgentSpec {
                id: "lead".to_string(),
                role: "Orchestrator".to_string(),
                role_kind: None,
                provider: ProviderKind::AnthropicApi,
                model: "claude-opus-4-6".to_string(),
                effort: Some(Effort::Medium),
                harness: HarnessKind::Native,
                count: 1,
                use_in_chats: None,
            },
            sample_agent("local-coder"),
        ],
        built_in: false,
    }
}

#[test]
fn defaults_when_data_dir_is_empty() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());

    let rosters = store.list_rosters();
    assert_eq!(rosters.len(), 1);
    assert_eq!(rosters[0].id, DEFAULT_ROSTER_ID);
    assert!(rosters[0].built_in);
    assert!(validate_roster(&rosters[0]).is_ok());

    let settings = store.get_settings();
    assert_eq!(settings.theme, ThemeMode::Dark);
    assert_eq!(settings.cost_limit_usd, None);
    assert_eq!(settings.token_limit, None);

    assert!(!store.rosters_path().exists());
    assert!(!store.settings_path().exists());
}

#[test]
fn wire_serialization_uses_camel_case() {
    let providers = [
        (ProviderKind::ClaudeCode, "\"claudeCode\""),
        (ProviderKind::AnthropicApi, "\"anthropicApi\""),
        (ProviderKind::OpenAi, "\"openAi\""),
        (ProviderKind::Codex, "\"codex\""),
        (ProviderKind::Ollama, "\"ollama\""),
        (ProviderKind::Strata, "\"strata\""),
        (ProviderKind::Antigravity, "\"antigravity\""),
        (ProviderKind::FreeLlmApi, "\"freeLlmApi\""),
    ];
    for (variant, expected) in providers {
        assert_eq!(serde_json::to_string(&variant).unwrap(), expected);
        let round: ProviderKind = serde_json::from_str(expected).unwrap();
        assert_eq!(round, variant);
    }

    let harnesses = [
        (HarnessKind::Native, "\"native\""),
        (HarnessKind::ClaudeCode, "\"claudeCode\""),
        (HarnessKind::HubToolLoop, "\"hubToolLoop\""),
        (HarnessKind::AgyCli, "\"agyCli\""),
    ];
    for (variant, expected) in harnesses {
        assert_eq!(serde_json::to_string(&variant).unwrap(), expected);
        let round: HarnessKind = serde_json::from_str(expected).unwrap();
        assert_eq!(round, variant);
    }

    let themes = [
        (ThemeMode::System, "\"system\""),
        (ThemeMode::Light, "\"light\""),
        (ThemeMode::Dark, "\"dark\""),
        (ThemeMode::Warm, "\"warm\""),
        (ThemeMode::Charcoal, "\"charcoal\""),
        (ThemeMode::Custom, "\"custom\""),
    ];
    for (variant, expected) in themes {
        assert_eq!(serde_json::to_string(&variant).unwrap(), expected);
        let round: ThemeMode = serde_json::from_str(expected).unwrap();
        assert_eq!(round, variant);
    }

    let settings = AppSettings {
        theme: ThemeMode::Dark,
        cost_limit_usd: Some(12.5),
        token_limit: Some(250_000),
        ..Default::default()
    };
    let val = serde_json::to_value(&settings).unwrap();
    assert_eq!(val["theme"], "dark");
    assert_eq!(val["costLimitUsd"], 12.5);
    assert_eq!(val["tokenLimit"], 250_000);
}

#[test]
fn roster_crud_and_round_trip_persistence() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());

    let mut preset = sample_preset("hybrid_team", "  Hybrid Team  ");
    preset.agents[0].role = "  Orchestrator  ".to_string();
    let saved = store.save_roster(preset).unwrap();
    assert_eq!(saved.name, "Hybrid Team");
    assert_eq!(saved.agents[0].role, "Orchestrator");
    assert!(!saved.built_in);
    assert!(store.rosters_path().is_file());

    // Update existing preset in place.
    let mut updated = saved.clone();
    updated.name = "Hybrid Team v2".to_string();
    updated.agents.push(AgentSpec {
        id: "agy-reviewer".to_string(),
        role: "Reviewer".to_string(),
        role_kind: Some(RoleKind::Reviewer),
        provider: ProviderKind::Antigravity,
        model: "gemini-4-neon".to_string(),
        effort: None,
        harness: HarnessKind::AgyCli,
        count: 1,
        use_in_chats: None,
    });
    updated.agents.push(AgentSpec {
        id: "freellm-drafter".to_string(),
        role: "Drafter".to_string(),
        role_kind: None,
        provider: ProviderKind::FreeLlmApi,
        model: "auto".to_string(),
        effort: Some(Effort::Medium),
        harness: HarnessKind::ClaudeCode,
        count: 2,
        use_in_chats: None,
    });
    store.save_roster(updated.clone()).unwrap();

    // Reload from disk in a fresh StoreState instance.
    let reloaded = StoreState::new(dir.path().to_path_buf());
    let rosters = reloaded.list_rosters();
    assert_eq!(rosters.len(), 2);
    assert_eq!(rosters[0].id, DEFAULT_ROSTER_ID);
    assert_eq!(rosters[1], updated);
    assert_eq!(reloaded.get_roster("hybrid_team"), Some(updated));

    // Delete custom preset and verify persistence.
    reloaded.delete_roster("hybrid_team").unwrap();
    assert_eq!(reloaded.get_roster("hybrid_team"), None);

    let after_delete = StoreState::new(dir.path().to_path_buf());
    assert_eq!(after_delete.list_rosters().len(), 1);
    assert_eq!(after_delete.list_rosters()[0].id, DEFAULT_ROSTER_ID);
}

#[test]
fn settings_round_trip_persistence() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());

    let custom = AppSettings {
        theme: ThemeMode::Dark,
        cost_limit_usd: Some(15.75),
        token_limit: Some(1_000_000),
        ..Default::default()
    };
    let saved = store.save_settings(custom.clone()).unwrap();
    assert_eq!(saved, custom);
    assert!(store.settings_path().is_file());

    let reloaded = StoreState::new(dir.path().to_path_buf());
    assert_eq!(reloaded.get_settings(), custom);

    // Clearing optional limits back to None persists properly.
    let cleared = AppSettings {
        theme: ThemeMode::Light,
        cost_limit_usd: None,
        token_limit: None,
        ..Default::default()
    };
    reloaded.save_settings(cleared.clone()).unwrap();
    let reloaded2 = StoreState::new(dir.path().to_path_buf());
    assert_eq!(reloaded2.get_settings(), cleared);
}

#[test]
fn built_in_preset_cannot_be_overwritten_or_deleted() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());

    let mut clash = sample_preset(DEFAULT_ROSTER_ID, "My Default");
    assert!(store.save_roster(clash.clone()).is_err());

    clash.id = "custom".to_string();
    clash.built_in = true;
    assert!(store.save_roster(clash).is_err());

    assert!(store.delete_roster(DEFAULT_ROSTER_ID).is_err());
    assert!(store.delete_roster("does-not-exist").is_err());
}

#[test]
fn roster_validation_errors() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());

    // Empty name.
    let mut bad = sample_preset("p1", "   ");
    assert!(store.save_roster(bad.clone()).is_err());

    // Empty role.
    bad = sample_preset("p1", "Valid");
    bad.agents[0].role = "  ".to_string();
    assert!(store.save_roster(bad.clone()).is_err());

    // Empty model.
    bad = sample_preset("p1", "Valid");
    bad.agents[0].model = String::new();
    assert!(store.save_roster(bad.clone()).is_err());

    // Unsafe IDs.
    for unsafe_id in ["", "../escape", "a/b", "has space", "-leading", "a:b"] {
        let p = sample_preset(unsafe_id, "Valid");
        assert!(
            store.save_roster(p).is_err(),
            "expected unsafe id '{unsafe_id}' to fail"
        );
    }

    // Count bounds: 0 and 17 fail; 1 and 16 pass.
    bad = sample_preset("p1", "Valid");
    bad.agents[0].count = 0;
    assert!(store.save_roster(bad.clone()).is_err());

    bad.agents[0].count = 17;
    assert!(store.save_roster(bad.clone()).is_err());

    bad.agents[0].count = 1;
    bad.agents[1].count = 16;
    assert!(store.save_roster(bad).is_ok());

    // Empty agents list.
    bad = sample_preset("p2", "Empty");
    bad.agents.clear();
    assert!(store.save_roster(bad).is_err());

    // Duplicate agent IDs.
    bad = sample_preset("p3", "Dup");
    bad.agents[1].id = bad.agents[0].id.clone();
    assert!(store.save_roster(bad).is_err());

    // Secret-like values in text fields.
    bad = sample_preset("p4", "Valid");
    bad.agents[0].model = "sk-ant-api03-secretvalue123".to_string();
    assert!(store.save_roster(bad).is_err());

    bad = sample_preset("p5", "Bearer secret-token");
    assert!(store.save_roster(bad).is_err());
}

#[test]
fn settings_validation_errors() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());

    for invalid_cost in [0.0, -0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let s = AppSettings {
            theme: ThemeMode::System,
            cost_limit_usd: Some(invalid_cost),
            ..Default::default()
        };
        assert!(
            store.save_settings(s).is_err(),
            "expected cost_limit_usd={invalid_cost:?} to fail"
        );
    }

    let zero_tokens = AppSettings {
        theme: ThemeMode::System,
        token_limit: Some(0),
        ..Default::default()
    };
    assert!(store.save_settings(zero_tokens).is_err());

    // Original defaults remain untouched after failed saves.
    assert_eq!(store.get_settings(), AppSettings::default());
    assert!(!store.settings_path().exists());
}

#[test]
fn unknown_fields_are_ignored_and_never_saved() {
    let settings: AppSettings =
        serde_json::from_str(r#"{ "theme": "dark", "apiKey": "sk-secret", "futureFlag": 3 }"#)
            .unwrap();
    assert_eq!(settings.theme, ThemeMode::Dark);
    let saved = serde_json::to_string(&settings).unwrap();
    assert!(!saved.contains("apiKey") && !saved.contains("sk-secret"));

    let agent: AgentSpec = serde_json::from_str(
        r#"{ "id": "a1", "role": "Worker", "provider": "openAi", "model": "gpt-5",
             "harness": "native", "count": 1, "secret": "do-not-store" }"#,
    )
    .unwrap();
    assert!(
        !serde_json::to_string(&agent)
            .unwrap()
            .contains("do-not-store")
    );
}

/// Lists the quarantined `<file>.<stamp>.bad` copies of `file` in `dir`.
fn bad_copies(dir: &std::path::Path, file: &str) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy().to_string();
            n.starts_with(&format!("{file}.")) && n.ends_with(".bad")
        })
        .collect()
}

#[test]
fn corrupt_rosters_file_is_quarantined_and_recovered() {
    let dir = TempDir::new().unwrap();
    let rosters_path = dir.path().join("rosters.json");

    // Case 1: malformed JSON.
    std::fs::write(&rosters_path, b"{ not valid json").unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.list_rosters().len(), 1);
    assert_eq!(store.list_rosters()[0].id, DEFAULT_ROSTER_ID);
    assert!(!rosters_path.exists());
    assert_eq!(bad_copies(dir.path(), "rosters.json").len(), 1);

    // Case 2: an unknown field (e.g. from a newer app version) is ignored, not quarantined.
    std::fs::write(
        &rosters_path,
        br#"{"version":1,"presets":[],"apiKey":"sk-123"}"#,
    )
    .unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.list_rosters().len(), 1);
    assert!(rosters_path.is_file());
    assert_eq!(bad_copies(dir.path(), "rosters.json").len(), 1);

    // Case 3: domain validation failure (count: 99); the earlier .bad copy is kept.
    std::fs::write(
        &rosters_path,
        br#"{"version":1,"presets":[{"id":"r1","name":"Bad","builtIn":false,"agents":[{"id":"a1","role":"Coder","provider":"ollama","model":"m","harness":"native","count":99}]}]}"#,
    )
    .unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.list_rosters().len(), 1);
    assert_eq!(bad_copies(dir.path(), "rosters.json").len(), 2);

    // Subsequent save works cleanly after recovery.
    store
        .save_roster(sample_preset("recovered", "Recovered"))
        .unwrap();
    let reloaded = StoreState::new(dir.path().to_path_buf());
    assert_eq!(reloaded.list_rosters().len(), 2);
}

#[test]
fn corrupt_settings_file_is_quarantined_and_recovered() {
    let dir = TempDir::new().unwrap();
    let settings_path = dir.path().join("settings.json");

    // Case 1: malformed JSON.
    std::fs::write(&settings_path, b"not-json").unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.get_settings(), AppSettings::default());
    assert!(!settings_path.exists());
    assert_eq!(bad_copies(dir.path(), "settings.json").len(), 1);

    // Case 2: unknown field from a newer version: the known settings still load.
    std::fs::write(&settings_path, br#"{"theme":"dark","apiKey":"sk-secret"}"#).unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.get_settings().theme, ThemeMode::Dark);
    assert_eq!(bad_copies(dir.path(), "settings.json").len(), 1);

    // Case 3: JSON that isn't an object is corrupt too; the earlier .bad copy is kept.
    std::fs::write(&settings_path, br#"["dark"]"#).unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.get_settings(), AppSettings::default());
    assert_eq!(bad_copies(dir.path(), "settings.json").len(), 2);

    // Subsequent save works cleanly after recovery.
    let updated = AppSettings {
        theme: ThemeMode::Light,
        cost_limit_usd: Some(10.0),
        ..Default::default()
    };
    store.save_settings(updated.clone()).unwrap();
    let reloaded = StoreState::new(dir.path().to_path_buf());
    assert_eq!(reloaded.get_settings(), updated);
}

#[test]
fn secret_shaped_values_are_refused_in_any_roster_field() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    let secrets = [
        "sk-ant-api03-abcdef",
        "AKIAIOSFODNN7EXAMPLE",
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig",
        "gsk_abcdef1234567890",
        "hf_abcdefGHIJ1234567",
        "glpat-abcdef12345678",
        "xoxp-1234-5678-90123",
        "ya29.a0AfH6SMBx12345",
        "my key sk-abc123def456ghi789",
        "apikey=sk-abc123def456ghi789",
        "token:\"ghp_abcdefghij1234567890\"",
        "(AKIAIOSFODNN7EXAMPLE),",
        "0123456789abcdef0123456789abcdef01234567",
        "Ab3dEf6hIj9kLm2nOp5qRs8tUv1wXy4zAb7dEf0hIj",
    ];
    for secret in secrets {
        let mut p = sample_preset("p1", "Team");
        p.agents[0].model = secret.to_string();
        assert!(store.save_roster(p).is_err(), "model {secret} accepted");
    }
    for id in [
        "sk-ant-api03-abcdefgh",
        "glpat-abcdefghijklmn",
        "hf_abcdefghijklmnop",
    ] {
        let mut p = sample_preset("p1", "Team");
        p.agents[0].id = id.to_string();
        assert!(store.save_roster(p).is_err(), "agent id {id} accepted");
        assert!(
            store.save_roster(sample_preset(id, "Team")).is_err(),
            "roster id {id} accepted"
        );
    }
    // Real model names keep working.
    for model in [
        "claude-sonnet-4-5-20250929",
        "hf.co/bartowski/Qwen2.5-Coder-32B-Instruct-GGUF:Q4_K_M",
        "qwen38-27b-64k",
        "gemini-3-pro",
        "DeepSeek-R1-Distill-Qwen-32B",
        "sk-learn-helper",
        "Aizawa reviewer",
    ] {
        let mut p = sample_preset("ok", "Team");
        p.agents[0].model = model.to_string();
        assert!(store.save_roster(p).is_ok(), "model {model} refused");
    }
}

#[test]
fn workers_default_to_file_edits_and_full_access_is_opt_in() {
    let old: AppSettings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
    assert_eq!(
        old.worker_permissions,
        crate::providers::PermissionMode::AcceptEdits
    );
    let opted: AppSettings = serde_json::from_str(r#"{"workerPermissions":"fullAccess"}"#).unwrap();
    assert_eq!(
        opted.worker_permissions,
        crate::providers::PermissionMode::FullAccess
    );
}

#[test]
fn unreadable_settings_and_rosters_are_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    // A folder where the file should be: it exists but can't be read as a file.
    std::fs::create_dir(dir.path().join("settings.json")).unwrap();
    std::fs::create_dir(dir.path().join("rosters.json")).unwrap();
    let state = StoreState::new(dir.path().to_path_buf());
    let err = state.save_settings(AppSettings::default()).unwrap_err();
    assert!(err.contains("won't be overwritten"), "{err}");
    let mut preset = state.list_rosters()[0].clone();
    preset.id = "mine".into();
    preset.built_in = false;
    assert!(
        state
            .save_roster(preset)
            .unwrap_err()
            .contains("won't be overwritten")
    );
    assert!(dir.path().join("settings.json").is_dir(), "left as it was");
}

#[test]
fn secret_rules_never_quarantine_an_existing_rosters_file() {
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("rosters.json"),
        br#"{"version":1,"presets":[{"id":"hf_coder_team_one","name":"Team","builtIn":false,"agents":[{"id":"a1","role":"Coder","provider":"ollama","model":"m","harness":"native","count":1}]}]}"#,
    )
    .unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.list_rosters().len(), 2);
    assert!(bad_copies(dir.path(), "rosters.json").is_empty());
}

#[test]
fn only_the_newest_bad_copies_are_kept() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    for _ in 0..8 {
        std::fs::write(&path, b"not-json").unwrap();
        io::quarantine_corrupt(&path);
    }
    assert_eq!(bad_copies(dir.path(), "settings.json").len(), 5);
}

// Custom themes (T-030).

fn sample_theme(id: &str) -> CustomTheme {
    CustomTheme {
        id: id.to_string(),
        name: "Night city".to_string(),
        base: ThemeMode::Warm,
        background: Some(ThemeBackground {
            file: "0123456789abcdef.png".to_string(),
            kind: BackgroundKind::Image,
        }),
        dim: 40,
        offset_x: 0,
        offset_y: 0,
        zoom: 100,
        sidebar_opacity: 75,
        chat_opacity: 100,
        panel_opacity: 100,
        blur: 6,
        areas: ThemeAreas {
            chat: true,
            sidebar: false,
            panel: true,
        },
    }
}

fn custom_settings(themes: Vec<CustomTheme>, active: Option<&str>) -> AppSettings {
    AppSettings {
        theme: ThemeMode::Custom,
        custom_themes: themes,
        active_custom_theme: active.map(str::to_string),
        ..AppSettings::default()
    }
}

#[test]
fn old_settings_without_custom_theme_fields_still_load() {
    let s: AppSettings = serde_json::from_str(r#"{ "theme": "warm", "tokenLimit": 5 }"#).unwrap();
    assert!(s.custom_themes.is_empty());
    assert_eq!(s.active_custom_theme, None);
    assert!(validate_settings(&s).is_ok());
}

#[test]
fn custom_themes_round_trip() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    let wanted = custom_settings(vec![sample_theme("a"), sample_theme("b-2")], Some("b-2"));
    store.save_settings(wanted.clone()).unwrap();
    let json = std::fs::read_to_string(store.settings_path()).unwrap();
    assert!(json.contains("\"customThemes\"") && json.contains("\"activeCustomTheme\""));
    let reloaded = StoreState::new(dir.path().to_path_buf());
    assert_eq!(reloaded.get_settings(), wanted);
}

#[test]
fn custom_theme_validation_rules() {
    let bad = |mutate: fn(&mut CustomTheme)| {
        let mut t = sample_theme("a");
        mutate(&mut t);
        validate_settings(&custom_settings(vec![t], Some("a"))).is_err()
    };
    assert!(!bad(|_| {}));
    assert!(bad(|t| t.name = "   ".into()));
    assert!(bad(|t| t.name = "x".repeat(41)));
    assert!(!bad(|t| t.name = format!("  {}  ", "x".repeat(40))));
    assert!(bad(|t| t.id = "".into()));
    assert!(bad(|t| t.id = "../a".into()));
    assert!(bad(|t| t.id = "a".repeat(65)));
    assert!(bad(|t| t.base = ThemeMode::System));
    assert!(bad(|t| t.base = ThemeMode::Custom));
    assert!(!bad(|t| t.base = ThemeMode::Light));
    assert!(bad(|t| t.dim = 91));
    assert!(!bad(|t| t.dim = 90));
    assert!(bad(|t| t.blur = 21));
    assert!(!bad(|t| t.blur = 20));
    for file in [
        "../a.png",
        "a/b.png",
        "a\\b.png",
        "a.exe",
        "A.png",
        "..",
        "",
        "a.png.exe",
    ] {
        let mut t = sample_theme("a");
        t.background.as_mut().unwrap().file = file.to_string();
        assert!(
            validate_settings(&custom_settings(vec![t], Some("a"))).is_err(),
            "{file:?}"
        );
    }
    assert!(bad(
        |t| t.background.as_mut().unwrap().kind = BackgroundKind::Video
    ));
    assert!(!bad(|t| t.background = None));
}

#[test]
fn custom_theme_list_rules() {
    let dup = custom_settings(vec![sample_theme("a"), sample_theme("a")], Some("a"));
    assert!(validate_settings(&dup).is_err());
    let many: Vec<CustomTheme> = (0..21).map(|i| sample_theme(&format!("t{i}"))).collect();
    assert!(validate_settings(&custom_settings(many, Some("t0"))).is_err());
    let twenty: Vec<CustomTheme> = (0..20).map(|i| sample_theme(&format!("t{i}"))).collect();
    assert!(validate_settings(&custom_settings(twenty, Some("t0"))).is_ok());
    // Active id must exist when the theme is custom.
    assert!(validate_settings(&custom_settings(vec![sample_theme("a")], Some("zzz"))).is_err());
    assert!(validate_settings(&custom_settings(vec![sample_theme("a")], None)).is_err());
    assert!(validate_settings(&custom_settings(vec![], Some("a"))).is_err());
    // Other themes don't need an active id.
    let mut s = custom_settings(vec![sample_theme("a")], None);
    s.theme = ThemeMode::Dark;
    assert!(validate_settings(&s).is_ok());
}

#[test]
fn save_settings_removes_unused_backgrounds_only() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    let bg = store.backgrounds_dir();
    std::fs::create_dir_all(&bg).unwrap();
    std::fs::write(bg.join("0123456789abcdef.png"), b"x").unwrap();
    std::fs::write(dir.path().join("keep.png"), b"x").unwrap();
    store
        .save_settings(custom_settings(vec![sample_theme("a")], Some("a")))
        .unwrap();
    // Fresh files are inside the grace period, so nothing is removed yet.
    assert!(bg.join("0123456789abcdef.png").exists());
    assert!(dir.path().join("keep.png").exists());
}

// Background position and zoom (T-031).

#[test]
fn background_position_defaults_and_limits() {
    // A theme saved before T-031 has no position fields: centred at 100%.
    let mut json = serde_json::to_value(sample_theme("a")).unwrap();
    let obj = json.as_object_mut().unwrap();
    obj.remove("offsetX");
    obj.remove("offsetY");
    obj.remove("zoom");
    let t: CustomTheme = serde_json::from_value(json).unwrap();
    assert_eq!((t.offset_x, t.offset_y, t.zoom), (0, 0, 100));

    let bad = |mutate: fn(&mut CustomTheme)| {
        let mut t = sample_theme("a");
        mutate(&mut t);
        validate_settings(&custom_settings(vec![t], Some("a"))).is_err()
    };
    assert!(!bad(|t| t.offset_x = -50));
    assert!(!bad(|t| t.offset_y = 50));
    assert!(bad(|t| t.offset_x = 51));
    assert!(bad(|t| t.offset_y = -51));
    assert!(!bad(|t| t.zoom = 50));
    assert!(!bad(|t| t.zoom = 200));
    assert!(bad(|t| t.zoom = 49));
    assert!(bad(|t| t.zoom = 201));
}

#[test]
fn box_opacity_defaults_and_limits() {
    // Legacy themes saved before T-051 lack opacity fields: sidebar 0%, chat & panel 100%.
    let mut json = serde_json::to_value(sample_theme("a")).unwrap();
    let obj = json.as_object_mut().unwrap();
    obj.remove("sidebarOpacity");
    obj.remove("chatOpacity");
    obj.remove("panelOpacity");
    let t: CustomTheme = serde_json::from_value(json).unwrap();
    assert_eq!(
        (t.sidebar_opacity, t.chat_opacity, t.panel_opacity),
        (0, 100, 100)
    );

    let bad = |mutate: fn(&mut CustomTheme)| {
        let mut t = sample_theme("a");
        mutate(&mut t);
        validate_settings(&custom_settings(vec![t], Some("a"))).is_err()
    };
    assert!(!bad(|t| t.sidebar_opacity = 0));
    assert!(!bad(|t| t.sidebar_opacity = 100));
    assert!(bad(|t| t.sidebar_opacity = 101));
    assert!(bad(|t| t.chat_opacity = 101));
    assert!(bad(|t| t.panel_opacity = 101));
}

// Model switching settings (T-046).

#[test]
fn model_switching_settings_defaults_wire_and_validation() {
    let def = AppSettings::default();
    assert_eq!(def.switch_carry, SwitchCarry::Handoff);
    assert_eq!(def.handoff_writer, HandoffWriter::Local);
    assert_eq!(def.handoff_local_model, None);
    assert_eq!(def.quota_warn_pct, QuotaWarnPct(Some(5)));
    assert!(validate_settings(&def).is_ok());

    // Wire camelCase round-trip.
    assert_eq!(
        serde_json::to_string(&SwitchCarry::Handoff).unwrap(),
        "\"handoff\""
    );
    assert_eq!(
        serde_json::to_string(&SwitchCarry::Full).unwrap(),
        "\"full\""
    );
    assert_eq!(
        serde_json::to_string(&HandoffWriter::Local).unwrap(),
        "\"local\""
    );
    assert_eq!(
        serde_json::to_string(&HandoffWriter::Haiku).unwrap(),
        "\"haiku\""
    );
    assert_eq!(
        serde_json::to_string(&HandoffWriter::ChatModel).unwrap(),
        "\"chatModel\""
    );

    // Missing fields in an old settings.json get defaults (quotaWarnPct -> 5%).
    let loaded: AppSettings = serde_json::from_str(r#"{ "theme": "dark" }"#).unwrap();
    assert_eq!(loaded.switch_carry, SwitchCarry::Handoff);
    assert_eq!(loaded.handoff_writer, HandoffWriter::Local);
    assert_eq!(loaded.handoff_local_model, None);
    assert_eq!(loaded.quota_warn_pct, QuotaWarnPct(Some(5)));

    // Explicit null quotaWarnPct stays None (warning off).
    let off: AppSettings = serde_json::from_str(r#"{ "quotaWarnPct": null }"#).unwrap();
    assert_eq!(off.quota_warn_pct, QuotaWarnPct(None));
    assert!(validate_settings(&off).is_ok());

    // Valid bounds: 1 and 99 pass; 0 and 100 fail.
    for valid in [1, 5, 99] {
        let s = AppSettings {
            quota_warn_pct: QuotaWarnPct(Some(valid)),
            ..Default::default()
        };
        assert!(validate_settings(&s).is_ok(), "pct {valid}");
    }
    for invalid in [0, 100] {
        let s = AppSettings {
            quota_warn_pct: QuotaWarnPct(Some(invalid)),
            ..Default::default()
        };
        assert!(validate_settings(&s).is_err(), "pct {invalid}");
    }

    // handoff_local_model validation: valid models pass; empty, flags and secrets fail.
    for ok_model in ["qwen38-27b-64k", "  llama3.1:8b  "] {
        let s = AppSettings {
            handoff_local_model: Some(ok_model.into()),
            ..Default::default()
        };
        assert!(validate_settings(&s).is_ok(), "model {ok_model}");
    }
    for bad_model in [
        "",
        "   ",
        "-p",
        "sk-ant-api03-abcdef123456",
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig",
    ] {
        let s = AppSettings {
            handoff_local_model: Some(bad_model.into()),
            ..Default::default()
        };
        assert!(validate_settings(&s).is_err(), "bad model {bad_model}");
    }
}

#[test]
fn close_to_tray_defaults_true_and_roundtrips() {
    let def = AppSettings::default();
    assert!(def.close_to_tray.0);
    assert!(validate_settings(&def).is_ok());

    // Legacy settings.json files without closeToTray default to enabled.
    let loaded: AppSettings = serde_json::from_str(r#"{ "theme": "dark" }"#).unwrap();
    assert!(loaded.close_to_tray.0);

    // Explicit false persists and round-trips through JSON.
    let off = AppSettings {
        close_to_tray: CloseToTray(false),
        ..Default::default()
    };
    let wire = serde_json::to_value(&off).unwrap();
    assert_eq!(wire["closeToTray"], serde_json::json!(false));
    let roundtrip: AppSettings = serde_json::from_value(wire).unwrap();
    assert!(!roundtrip.close_to_tray.0);
}

#[test]
fn auto_check_updates_defaults_true_and_roundtrips() {
    let def = AppSettings::default();
    assert!(def.auto_check_updates.0);
    assert!(validate_settings(&def).is_ok());

    // Legacy settings.json files without autoCheckUpdates default to enabled.
    let loaded: AppSettings = serde_json::from_str(r#"{ "theme": "dark" }"#).unwrap();
    assert!(loaded.auto_check_updates.0);
    assert!(def.auto_update_tools.0 && loaded.auto_update_tools.0);

    // Explicit false persists and round-trips through JSON.
    let off = AppSettings {
        auto_check_updates: AutoCheckUpdates(false),
        ..Default::default()
    };
    let wire = serde_json::to_value(&off).unwrap();
    assert_eq!(wire["autoCheckUpdates"], serde_json::json!(false));
    let roundtrip: AppSettings = serde_json::from_value(wire).unwrap();
    assert!(!roundtrip.auto_check_updates.0);
}

#[test]
fn notifications_default_on_and_old_settings_files_load() {
    let def = AppSettings::default();
    assert_eq!(
        def.notifications,
        NotificationSettings {
            blocked: true,
            finished: true,
            failed: true,
            pr_ready: true
        }
    );
    assert!(validate_settings(&def).is_ok());

    // A settings.json from before T-090 has no field: everything stays on.
    let old: AppSettings = serde_json::from_str(r#"{ "theme": "dark" }"#).unwrap();
    assert_eq!(old.notifications, NotificationSettings::default());

    // A partly written object keeps the rest on.
    let partial: AppSettings =
        serde_json::from_str(r#"{ "notifications": { "finished": false } }"#).unwrap();
    assert!(partial.notifications.blocked && partial.notifications.failed);
    assert!(!partial.notifications.finished);

    // Off persists and round-trips with camelCase keys.
    let off = AppSettings {
        notifications: NotificationSettings {
            blocked: false,
            finished: true,
            failed: false,
            pr_ready: false,
        },
        ..Default::default()
    };
    let wire = serde_json::to_value(&off).unwrap();
    assert_eq!(
        wire["notifications"],
        serde_json::json!({ "blocked": false, "finished": true, "failed": false, "prReady": false })
    );
    let roundtrip: AppSettings = serde_json::from_value(wire).unwrap();
    assert_eq!(roundtrip.notifications, off.notifications);
}

#[test]
fn approval_timeout_defaults_to_ten_minutes_and_allows_never() {
    use crate::store::model::ApprovalTimeoutMinutes;
    let def = AppSettings::default();
    assert_eq!(
        def.approval_timeout_minutes,
        ApprovalTimeoutMinutes(Some(10))
    );

    // Legacy settings.json files without approvalTimeoutMinutes get 10, not never.
    let loaded: AppSettings = serde_json::from_str(r#"{ "theme": "dark" }"#).unwrap();
    assert_eq!(loaded.approval_timeout_minutes.0, Some(10));

    // null is "never auto-deny" and round-trips.
    let never: AppSettings = serde_json::from_str(r#"{ "approvalTimeoutMinutes": null }"#).unwrap();
    assert_eq!(never.approval_timeout_minutes.0, None);
    assert!(validate_settings(&never).is_ok());
    let wire = serde_json::to_value(&never).unwrap();
    assert_eq!(wire["approvalTimeoutMinutes"], serde_json::Value::Null);

    let odd = AppSettings {
        approval_timeout_minutes: ApprovalTimeoutMinutes(Some(7)),
        ..Default::default()
    };
    assert!(validate_settings(&odd).is_err());

    // Ask is a valid worker permission (stored enum value unchanged).
    let ask: AppSettings = serde_json::from_str(r#"{ "workerPermissions": "ask" }"#).unwrap();
    assert_eq!(
        ask.worker_permissions,
        crate::providers::PermissionMode::Ask
    );
}

#[test]
fn text_settings_default_for_old_files_and_reject_unsafe_fonts() {
    let old: AppSettings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
    assert_eq!(old.text, crate::store::model::TextSettings::default());
    let partial: AppSettings = serde_json::from_str(r#"{"text":{"size":17}}"#).unwrap();
    assert_eq!(partial.text.size, 17);
    assert_eq!(partial.text.chat_font, "default");
    assert!(validate_settings(&partial).is_ok());
    let mut bad = AppSettings::default();
    bad.text.size = 30;
    assert!(validate_settings(&bad).is_err());
    bad.text.size = 15;
    for font in ["system:Ev\"il", "system:a;b", "system:", "system:a\\b"] {
        bad.text.chat_font = font.into();
        assert!(validate_settings(&bad).is_err(), "{font}");
    }
    bad.text.chat_font = "system:Segoe UI Variable".into();
    assert!(validate_settings(&bad).is_ok());
}

#[test]
fn a_bad_text_value_never_resets_the_rest_of_the_settings() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(
        &path,
        br#"{"theme":"dark","costLimitUsd":12.5,"text":{"size":21,"lineSpacing":"compact","chatFont":"system:Segoe UI","codeFont":"system:a;b","chatWidth":"wide"}}"#,
    )
    .unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    let s = store.get_settings();
    // The limits and theme survive; every bad text value is its default, the good ones are kept.
    assert_eq!(s.theme, ThemeMode::Dark);
    assert_eq!(s.cost_limit_usd, Some(12.5));
    assert_eq!(s.text.size, 15);
    assert_eq!(
        s.text.line_spacing,
        crate::store::model::LineSpacing::Normal
    );
    assert_eq!(s.text.chat_font, "system:Segoe UI");
    assert_eq!(s.text.code_font, "geist-mono");
    assert_eq!(s.text.chat_width, crate::store::model::ChatWidth::Wide);
    assert_eq!(bad_copies(dir.path(), "settings.json").len(), 0);
    // A text block that is not an object at all is the defaults too.
    std::fs::write(&path, br#"{"theme":"light","text":"big"}"#).unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(
        store.get_settings().text,
        crate::store::model::TextSettings::default()
    );
    assert_eq!(store.get_settings().theme, ThemeMode::Light);
}

#[test]
fn chat_text_colour_and_brightness_are_checked_one_by_one() {
    use crate::store::model::{TextSettings, text_settings_from_value, validate_text_settings};
    let ok =
        text_settings_from_value(&serde_json::json!({"chatColor":"#a1B2c3","chatBrightness":80}));
    assert_eq!(ok.chat_color, "#a1B2c3");
    assert_eq!(ok.chat_brightness, 80);
    // Anything else keeps the default and leaves the rest alone.
    for bad in ["red", "#12345", "#12345g", "url(x)", "#abc", "default;"] {
        let t = text_settings_from_value(
            &serde_json::json!({"chatColor":bad,"chatBrightness":150,"size":16}),
        );
        assert_eq!(t.chat_color, "default", "{bad}");
        assert_eq!(t.chat_brightness, 100);
        assert_eq!(t.size, 16);
    }
    let mut t = TextSettings::default();
    assert!(validate_text_settings(&t).is_ok());
    t.chat_color = "x".into();
    assert!(validate_text_settings(&t).is_err());
    t.chat_color = "warm".into();
    t.chat_brightness = 130;
    assert!(validate_text_settings(&t).is_err());
}

#[test]
fn github_accounts_are_names_only_and_old_settings_files_load() {
    // A settings.json from before T-091 has no field.
    let old: AppSettings = serde_json::from_str(r#"{ "theme": "dark" }"#).unwrap();
    assert!(old.github_accounts.is_empty());

    let mut settings = AppSettings::default();
    settings
        .github_accounts
        .insert("c:/repos/app".into(), "octo-cat".into());
    assert!(validate_settings(&settings).is_ok());
    let wire = serde_json::to_value(&settings).unwrap();
    assert_eq!(
        wire["githubAccounts"],
        serde_json::json!({ "c:/repos/app": "octo-cat" })
    );

    for bad in ["", "--hostname", "a b", "x/y"] {
        let mut s = AppSettings::default();
        s.github_accounts.insert("c:/repos/app".into(), bad.into());
        assert!(validate_settings(&s).is_err(), "{bad:?}");
    }
}

// Settings this version can't read (T-203).

/// A temp data folder holding `json` as its `settings.json`, with the store loaded from it.
fn store_with_settings(json: &str) -> (TempDir, StoreState) {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("settings.json"), json).unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    (dir, store)
}

#[test]
fn an_unknown_theme_keeps_the_other_settings_and_the_limits() {
    let file = r#"{"theme":"neon","costLimitUsd":5.0,"tokenLimit":1000,"workerMaxMinutes":30,"closeToTray":false,"future":{"a":1}}"#;
    let (dir, store) = store_with_settings(file);
    let mut settings = store.get_settings();
    assert_eq!(settings.theme, ThemeMode::default());
    assert_eq!(settings.cost_limit_usd, Some(5.0));
    assert_eq!(settings.token_limit, Some(1000));
    assert_eq!(settings.worker_max_minutes, Some(30));
    assert!(!settings.close_to_tray.0);
    // Loading alone neither writes nor copies.
    assert_eq!(
        std::fs::read_to_string(store.settings_path()).unwrap(),
        file
    );
    assert!(bad_copies(dir.path(), "settings.json").is_empty());

    settings.token_limit = Some(2000);
    store.save_settings(settings.clone()).unwrap();
    let saved = read_json(&store.settings_path());
    assert_eq!(saved["theme"], "neon");
    assert_eq!(saved["future"]["a"], 1);
    assert_eq!(saved["tokenLimit"], 2000);
    let copies = bad_copies(dir.path(), "settings.json");
    assert_eq!(copies.len(), 1);
    assert_eq!(std::fs::read_to_string(&copies[0]).unwrap(), file);

    // The owner changing that setting replaces it, for good; only one copy is made.
    settings.theme = ThemeMode::Light;
    store.save_settings(settings.clone()).unwrap();
    assert_eq!(read_json(&store.settings_path())["theme"], "light");
    settings.theme = ThemeMode::default();
    store.save_settings(settings).unwrap();
    let saved = read_json(&store.settings_path());
    assert_ne!(saved["theme"], "neon");
    assert_eq!(saved["future"]["a"], 1);
    assert_eq!(bad_copies(dir.path(), "settings.json").len(), 1);
}

#[test]
fn bad_nested_values_and_entries_keep_their_neighbours() {
    let theme = serde_json::to_value(sample_theme("good")).unwrap();
    let mut newer = serde_json::to_value(sample_theme("newer")).unwrap();
    newer["base"] = "neon".into();
    let file = serde_json::json!({
        "costLimitUsd": -5.0,
        "subagents": { "maxRunning": 5, "budgetTokens": "lots", "enabled": false },
        "githubAccounts": { "C:\\a": "octocat", "C:\\b": "not an account" },
        "customThemes": [newer, theme],
        // Only valid together with the theme list, and beside values that aren't.
        "theme": "custom",
        "activeCustomTheme": "good",
    });
    let (_dir, store) = store_with_settings(&file.to_string());
    let settings = store.get_settings();
    assert_eq!(settings.cost_limit_usd, None);
    assert_eq!(settings.subagents.max_running, 5);
    assert!(!settings.subagents.enabled);
    assert_eq!(settings.subagents.budget_tokens, 400_000);
    assert_eq!(settings.github_accounts.len(), 1);
    assert_eq!(settings.custom_themes.len(), 1);
    assert_eq!(settings.theme, ThemeMode::Custom);

    store.save_settings(settings).unwrap();
    let saved = read_json(&store.settings_path());
    for key in ["costLimitUsd", "githubAccounts", "customThemes", "theme"] {
        assert_eq!(saved[key], file[key], "{key}");
    }
    assert_eq!(saved["subagents"]["budgetTokens"], "lots");
}

#[test]
fn a_custom_theme_that_cannot_be_read_waits_with_its_background() {
    let mut newer = serde_json::to_value(sample_theme("newer")).unwrap();
    newer["base"] = "neon".into();
    let file = serde_json::json!({
        "customThemes": [newer], "theme": "custom", "activeCustomTheme": "newer",
    });
    let (dir, store) = store_with_settings(&file.to_string());
    let settings = store.get_settings();
    assert!(settings.custom_themes.is_empty());
    assert_eq!(settings.theme, ThemeMode::default());

    store.save_settings(settings).unwrap();
    let saved = read_json(&store.settings_path());
    for key in ["customThemes", "theme", "activeCustomTheme"] {
        assert_eq!(saved[key], file[key], "{key}");
    }
    let (_, unread) = settings_file::load(&dir.path().join("settings.json")).unwrap();
    assert!(unread.background_files().contains("0123456789abcdef.png"));
}

#[test]
fn a_good_settings_file_round_trips_unchanged() {
    let dir = TempDir::new().unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    let settings = AppSettings {
        cost_limit_usd: Some(2.5),
        ..AppSettings::default()
    };
    store.save_settings(settings.clone()).unwrap();
    let bytes = std::fs::read(store.settings_path()).unwrap();

    let again = StoreState::new(dir.path().to_path_buf());
    assert_eq!(again.get_settings(), settings);
    again.save_settings(settings).unwrap();
    assert_eq!(std::fs::read(again.settings_path()).unwrap(), bytes);
    assert!(bad_copies(dir.path(), "settings.json").is_empty());
}

/// `rosters.json` with a member on a provider only a newer Central knows, and a roster made of
/// nothing else.
fn rosters_from_a_newer_version() -> serde_json::Value {
    let member = |id: &str, provider: &str| {
        serde_json::json!({"id": id, "role": "Coder", "provider": provider, "model": "m",
            "harness": "native", "count": 1})
    };
    serde_json::json!({"version": 1, "presets": [
        {"id": "team", "name": "Team", "builtIn": false,
            "agents": [member("a", "ollama"), member("new", "futureProvider"), member("b", "codex")]},
        {"id": "future", "name": "Future", "builtIn": false,
            "agents": [member("x", "futureProvider")]}
    ]})
}

fn write_json(path: &std::path::Path, value: &serde_json::Value) {
    std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

fn read_json(path: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// T-202: one unknown member used to take every roster with it.
#[test]
fn members_from_a_newer_version_are_kept_and_the_rest_stays_usable() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("rosters.json");
    let before = rosters_from_a_newer_version();
    write_json(&path, &before);
    let store = StoreState::new(dir.path().to_path_buf());
    assert!(bad_copies(dir.path(), "rosters.json").is_empty());
    let mut team = store.get_roster("team").unwrap();
    let ids = |r: &RosterPreset| r.agents.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&team), ["a", "b"]);
    assert!(store.get_roster("future").is_none());

    // A save keeps what isn't shown, in its place.
    team.name = "Renamed".into();
    store.save_roster(team).unwrap();
    let after = read_json(&path);
    assert_eq!(after["presets"][0]["name"], "Renamed");
    assert_eq!(
        after["presets"][0]["agents"][1],
        before["presets"][0]["agents"][1]
    );
    assert_eq!(after["presets"][1], before["presets"][1]);
    assert!(store.save_roster(sample_preset("future", "Mine")).is_err());

    // A new member that gets the hidden one's id doesn't push it out.
    let mut team = store.get_roster("team").unwrap();
    team.agents.push(sample_agent("new"));
    store.save_roster(team).unwrap();
    let agents = read_json(&path)["presets"][0]["agents"].clone();
    let ids: Vec<_> = agents
        .as_array()
        .unwrap()
        .iter()
        .map(|a| &a["id"])
        .collect();
    assert_eq!(ids, ["a", "new-2", "b", "new"]);
    assert_eq!(agents[1]["provider"], "futureProvider");

    // A roster with hidden members has room only for the rest.
    let mut full = store.get_roster("team").unwrap();
    full.agents = (0..model::MAX_AGENTS_PER_ROSTER)
        .map(|i| sample_agent(&format!("m{i}")))
        .collect();
    assert!(store.save_roster(full).unwrap_err().contains("newer"));

    // Deleting a roster takes its hidden members along; the unknown roster stays.
    store.delete_roster("team").unwrap();
    let after = read_json(&path);
    assert_eq!(after["presets"].as_array().unwrap().len(), 1);
    assert_eq!(after["presets"][0]["id"], "future");
}

/// T-202: what an older version set aside comes back, but only the newest copy and only when
/// there are no rosters now.
#[test]
fn rosters_an_older_version_set_aside_come_back() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("rosters.json");
    let aside = |ms: u64| dir.path().join(format!("rosters.json.{ms}.bad"));
    write_json(&aside(1000), &rosters_from_a_newer_version());
    let store = StoreState::new(dir.path().to_path_buf());
    assert!(store.get_roster("team").is_some());
    assert_eq!(read_json(&path), rosters_from_a_newer_version());
    assert!(aside(1000).exists());

    // Rosters that are there win, also an empty list.
    store.delete_roster("team").unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert!(store.get_roster("team").is_none());

    // The newest copy is really corrupt: an older one isn't taken in its place.
    std::fs::remove_file(&path).unwrap();
    std::fs::write(aside(2000), b"{ not json").unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.list_rosters().len(), 1);
    assert!(!path.exists());
}

/// T-202: a later file format is left alone, and never saved over.
#[test]
fn a_later_rosters_format_is_not_touched() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("rosters.json");
    let later = serde_json::json!({"version": 2, "presets": {"another": "shape"}});
    write_json(&path, &later);
    let store = StoreState::new(dir.path().to_path_buf());
    assert!(store.save_roster(sample_preset("mine", "Mine")).is_err());
    assert_eq!(read_json(&path), later);
    assert!(bad_copies(dir.path(), "rosters.json").is_empty());
}

/// T-205: a member on the removed own router becomes one on Central API, in the file too, so an
/// older Central can read it.
#[test]
fn a_member_from_the_removed_router_moves_to_central_api() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("rosters.json");
    let member = |id: &str, provider: &str| {
        serde_json::json!({"id": id, "role": "Coder", "provider": provider, "model": "groq/m",
            "harness": "claudeCode", "count": 1})
    };
    let team = serde_json::json!({"id": "t", "name": "T", "builtIn": false,
        "agents": [member("a", "router"), member("b", "futureProvider")]});
    write_json(&path, &serde_json::json!({"version": 1, "presets": [team]}));
    let store = StoreState::new(dir.path().to_path_buf());
    let a = &store.get_roster("t").unwrap().agents[0];
    assert_eq!(
        (a.provider, a.model.as_str()),
        (ProviderKind::FreeLlmApi, "auto")
    );
    let agents = read_json(&path)["presets"][0]["agents"].clone();
    assert_eq!(agents[0]["provider"], "freeLlmApi");
    assert_eq!(agents[1], member("b", "futureProvider"));
}

/// A limit that can't be read would be no limit at all: jobs wait until the owner sets it again.
#[test]
fn a_limit_that_cannot_be_read_stops_new_jobs_until_it_is_set_again() {
    let (_dir, store) = store_with_settings(r#"{"costLimitUsd":{"perDay":5},"tokenLimit":1000}"#);
    let err = store.check_limits().unwrap_err();
    assert!(
        err.contains("cost limit") && !err.contains("token limit"),
        "{err}"
    );
    let mut settings = store.get_settings();
    assert_eq!(settings.token_limit, Some(1000));
    // Saving something else doesn't answer it.
    settings.close_to_tray.0 = false;
    store.save_settings(settings.clone()).unwrap();
    assert!(store.check_limits().is_err());
    settings.cost_limit_usd = Some(3.0);
    store.save_settings(settings.clone()).unwrap();
    assert!(store.check_limits().is_ok());
    // Then it may be turned off, as always.
    settings.cost_limit_usd = None;
    store.save_settings(settings).unwrap();
    assert!(store.check_limits().is_ok());

    let (_dir, store) = store_with_settings(r#"{"theme":"neon"}"#);
    assert!(store.check_limits().is_ok());
}
