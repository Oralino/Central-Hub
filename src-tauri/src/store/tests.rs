use tempfile::TempDir;

use super::*;

fn sample_agent(id: &str) -> AgentSpec {
    AgentSpec {
        id: id.to_string(),
        role: "Coder".to_string(),
        provider: ProviderKind::Ollama,
        model: "qwen38-27b-64k".to_string(),
        effort: Some(Effort::High),
        harness: HarnessKind::HubToolLoop,
        count: 2,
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
                provider: ProviderKind::AnthropicApi,
                model: "claude-opus-4-6".to_string(),
                effort: Some(Effort::Medium),
                harness: HarnessKind::Native,
                count: 1,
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
    assert_eq!(settings.theme, ThemeMode::System);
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
        worker_permissions: Default::default(),
        worker_max_minutes: None,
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
        provider: ProviderKind::Antigravity,
        model: "gemini-4-neon".to_string(),
        effort: None,
        harness: HarnessKind::AgyCli,
        count: 1,
    });
    updated.agents.push(AgentSpec {
        id: "freellm-drafter".to_string(),
        role: "Drafter".to_string(),
        provider: ProviderKind::FreeLlmApi,
        model: "auto".to_string(),
        effort: Some(Effort::Medium),
        harness: HarnessKind::ClaudeCode,
        count: 2,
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
        worker_permissions: Default::default(),
        worker_max_minutes: None,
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
        worker_permissions: Default::default(),
        worker_max_minutes: None,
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
    bad.agents[0].model = "sk-ant-api03-secretvalue".to_string();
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
            token_limit: None,
            worker_permissions: Default::default(),
            worker_max_minutes: None,
        };
        assert!(
            store.save_settings(s).is_err(),
            "expected cost_limit_usd={invalid_cost:?} to fail"
        );
    }

    let zero_tokens = AppSettings {
        theme: ThemeMode::System,
        cost_limit_usd: None,
        token_limit: Some(0),
        worker_permissions: Default::default(),
        worker_max_minutes: None,
    };
    assert!(store.save_settings(zero_tokens).is_err());

    // Original defaults remain untouched after failed saves.
    assert_eq!(store.get_settings(), AppSettings::default());
    assert!(!store.settings_path().exists());
}

#[test]
fn unknown_secret_fields_are_rejected_by_deserialization() {
    let bad_settings = r#"{ "theme": "dark", "apiKey": "sk-secret" }"#;
    assert!(serde_json::from_str::<AppSettings>(bad_settings).is_err());

    let bad_agent = r#"{
        "id": "a1",
        "role": "Worker",
        "provider": "openAi",
        "model": "gpt-5",
        "harness": "native",
        "count": 1,
        "secret": "do-not-store"
    }"#;
    assert!(serde_json::from_str::<AgentSpec>(bad_agent).is_err());

    let bad_roster = r#"{
        "id": "r1",
        "name": "Team",
        "agents": [],
        "builtIn": false,
        "token": "abc"
    }"#;
    assert!(serde_json::from_str::<RosterPreset>(bad_roster).is_err());
}

#[test]
fn corrupt_rosters_file_is_quarantined_and_recovered() {
    let dir = TempDir::new().unwrap();
    let rosters_path = dir.path().join("rosters.json");
    let bad_path = dir.path().join("rosters.json.bad");

    // Case 1: malformed JSON.
    std::fs::write(&rosters_path, b"{ not valid json").unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.list_rosters().len(), 1);
    assert_eq!(store.list_rosters()[0].id, DEFAULT_ROSTER_ID);
    assert!(!rosters_path.exists());
    assert!(bad_path.is_file());

    // Case 2: unknown secret field in on-disk file.
    std::fs::remove_file(&bad_path).unwrap();
    std::fs::write(
        &rosters_path,
        br#"{"version":1,"presets":[],"apiKey":"sk-123"}"#,
    )
    .unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.list_rosters().len(), 1);
    assert!(bad_path.is_file());

    // Case 3: domain validation failure (count: 99) in on-disk file.
    std::fs::remove_file(&bad_path).unwrap();
    std::fs::write(
        &rosters_path,
        br#"{"version":1,"presets":[{"id":"r1","name":"Bad","builtIn":false,"agents":[{"id":"a1","role":"Coder","provider":"ollama","model":"m","harness":"native","count":99}]}]}"#,
    )
    .unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.list_rosters().len(), 1);
    assert!(bad_path.is_file());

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
    let bad_path = dir.path().join("settings.json.bad");

    // Case 1: malformed JSON.
    std::fs::write(&settings_path, b"not-json").unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.get_settings(), AppSettings::default());
    assert!(!settings_path.exists());
    assert!(bad_path.is_file());

    // Case 2: unknown secret field.
    std::fs::remove_file(&bad_path).unwrap();
    std::fs::write(&settings_path, br#"{"theme":"dark","apiKey":"sk-secret"}"#).unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.get_settings(), AppSettings::default());
    assert!(bad_path.is_file());

    // Case 3: negative cost limit on disk.
    std::fs::remove_file(&bad_path).unwrap();
    std::fs::write(
        &settings_path,
        br#"{"theme":"dark","costLimitUsd":-5.0,"tokenLimit":null}"#,
    )
    .unwrap();
    let store = StoreState::new(dir.path().to_path_buf());
    assert_eq!(store.get_settings(), AppSettings::default());
    assert!(bad_path.is_file());

    // Subsequent save works cleanly after recovery.
    let updated = AppSettings {
        theme: ThemeMode::Light,
        cost_limit_usd: Some(10.0),
        token_limit: None,
        worker_permissions: Default::default(),
        worker_max_minutes: None,
    };
    store.save_settings(updated.clone()).unwrap();
    let reloaded = StoreState::new(dir.path().to_path_buf());
    assert_eq!(reloaded.get_settings(), updated);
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
