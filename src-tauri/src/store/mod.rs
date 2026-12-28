//! Persistent hub store for agent roster presets (`rosters.json`) and app settings
//! (`settings.json`) under `<app data>` (T-012).
//!
//! Writes go through a temp file, fsync, atomic rename, and read-back verification.
//! Corrupt files are quarantined to `<name>.<unix ms>.bad` (earlier copies are kept) and
//! replaced in memory with safe defaults. Unknown fields are ignored, not quarantined.
//! Roster members this version can't read are kept in the file (`rosters_file`, T-202).

pub mod backgrounds;
pub mod io;
pub mod model;
mod rosters_file;
mod settings_file;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

pub use model::{
    AgentSpec, AppSettings, AutoCheckUpdates, BackgroundKind, CloseToTray, CustomTheme,
    DEFAULT_ROSTER_ID, Effort, HandoffWriter, HarnessKind, NotificationSettings, ProviderKind,
    QuotaWarnPct, RoleKind, RosterPreset, SwitchCarry, ThemeAreas, ThemeBackground, ThemeMode,
    default_rosters, validate_agent, validate_id, validate_roster, validate_settings,
};

const ROSTERS_FILE_NAME: &str = "rosters.json";
const SETTINGS_FILE_NAME: &str = "settings.json";

/// Thread-safe state for agent roster presets and app settings.
pub struct StoreState {
    data_dir: PathBuf,
    built_in_rosters: Vec<RosterPreset>,
    custom_rosters: Mutex<Vec<RosterPreset>>,
    /// What this version can't read in `rosters.json`; written back with every save.
    unread_rosters: rosters_file::Unread,
    settings: Mutex<AppSettings>,
    /// What this version can't read in `settings.json`; written back on save.
    unread_settings: Mutex<settings_file::Unread>,
    /// Why `rosters.json` / `settings.json` could not be read at startup; saves to that
    /// file are refused until the app restarts and can read it.
    rosters_blocked: Option<String>,
    settings_blocked: Option<String>,
}

impl StoreState {
    /// Loads `rosters.json` and `settings.json` from `data_dir`, falling back to defaults
    /// (and quarantining corrupt files to `*.bad`) if either file is missing or invalid.
    pub fn new(data_dir: PathBuf) -> Self {
        let built_in_rosters = default_rosters();
        let built_in_ids: HashSet<&str> = built_in_rosters.iter().map(|r| r.id.as_str()).collect();

        let rosters_path = data_dir.join(ROSTERS_FILE_NAME);
        let (loaded, rosters_blocked) = match rosters_file::load(&rosters_path, &built_in_ids) {
            Ok(r) => (r, None),
            Err(e) => (rosters_file::Loaded::default(), Some(e)),
        };

        let settings_path = data_dir.join(SETTINGS_FILE_NAME);
        let ((settings, unread_settings), settings_blocked) =
            match settings_file::load(&settings_path) {
                Ok(s) => (s, None),
                Err(e) => (Default::default(), Some(e)),
            };
        crate::chats::next_prompt::set_enabled(settings.prompt_suggestions.0);
        crate::rules::set_current(&settings.rules);

        Self {
            data_dir,
            built_in_rosters,
            custom_rosters: Mutex::new(loaded.presets),
            unread_rosters: loaded.unread,
            settings: Mutex::new(settings),
            unread_settings: Mutex::new(unread_settings),
            rosters_blocked,
            settings_blocked,
        }
    }

    pub fn rosters_path(&self) -> PathBuf {
        self.data_dir.join(ROSTERS_FILE_NAME)
    }

    /// Folder holding imported theme backgrounds (T-030).
    pub fn backgrounds_dir(&self) -> PathBuf {
        self.data_dir.join(backgrounds::BACKGROUNDS_DIR)
    }

    /// Refuses to start a build job while one of the owner's limits can't be read (T-203): it would
    /// run without it. Called by the `start_job` command.
    pub fn check_limits(&self) -> Result<(), String> {
        let unread = self
            .unread_settings
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let lost = unread.lost_limits();
        if lost.is_empty() {
            return Ok(());
        }
        Err(format!(
            "This version of Central can't read your {}, so a job would run without it. Set it again in Settings; you can turn it off after that.",
            lost.join(" and ")
        ))
    }

    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join(SETTINGS_FILE_NAME)
    }

    fn is_built_in_id(&self, id: &str) -> bool {
        self.built_in_rosters.iter().any(|r| r.id == id)
    }

    /// Returns built-in presets followed by user-saved presets.
    pub fn list_rosters(&self) -> Vec<RosterPreset> {
        let custom = self
            .custom_rosters
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::with_capacity(self.built_in_rosters.len() + custom.len());
        out.extend(self.built_in_rosters.iter().cloned());
        out.extend(custom.iter().cloned());
        out
    }

    /// Looks up a single roster preset by id (built-in or custom).
    pub fn get_roster(&self, id: &str) -> Option<RosterPreset> {
        if let Some(found) = self.built_in_rosters.iter().find(|r| r.id == id) {
            return Some(found.clone());
        }
        self.custom_rosters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|r| r.id == id)
            .cloned()
    }

    /// Creates or updates a user-saved roster preset and persists `rosters.json` atomically.
    pub fn save_roster(&self, preset: RosterPreset) -> Result<RosterPreset, String> {
        if preset.built_in || self.is_built_in_id(&preset.id) {
            return Err(
                "Built-in presets can't be modified. Save a copy with a new id instead.".into(),
            );
        }
        let clean = validate_roster(&preset)?;
        model::check_roster_secrets(&clean)?;
        refuse_if_blocked(&self.rosters_blocked)?;
        self.unread_rosters.check_room(&clean)?;

        let mut guard = self
            .custom_rosters
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut next = guard.clone();
        if let Some(existing) = next.iter_mut().find(|r| r.id == clean.id) {
            *existing = clean.clone();
        } else {
            next.push(clean.clone());
        }
        rosters_file::persist(&self.rosters_path(), &next, &self.unread_rosters)?;
        *guard = next;
        Ok(clean)
    }

    /// Deletes a user-saved roster preset by id and persists `rosters.json` atomically.
    pub fn delete_roster(&self, id: &str) -> Result<(), String> {
        validate_id(id, "Roster")?;
        if self.is_built_in_id(id) {
            return Err("Built-in presets can't be deleted.".into());
        }
        refuse_if_blocked(&self.rosters_blocked)?;

        let mut guard = self
            .custom_rosters
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let Some(pos) = guard.iter().position(|r| r.id == id) else {
            return Err(format!("Roster preset '{id}' was not found."));
        };
        let mut next = guard.clone();
        next.remove(pos);
        rosters_file::persist(&self.rosters_path(), &next, &self.unread_rosters)?;
        *guard = next;
        Ok(())
    }

    /// Why `settings.json` couldn't be read at startup, if it couldn't. The owner's limits
    /// are then unknown, so the job limit guard stops jobs (fail closed).
    pub fn settings_blocked(&self) -> Option<&str> {
        self.settings_blocked.as_deref()
    }

    /// Returns the current application settings.
    pub fn get_settings(&self) -> AppSettings {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Validates and persists application settings to `settings.json` atomically.
    pub fn save_settings(&self, settings: AppSettings) -> Result<AppSettings, String> {
        validate_settings(&settings)?;
        refuse_if_blocked(&self.settings_blocked)?;
        let mut guard = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut unread = self
            .unread_settings
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        settings_file::persist(&self.settings_path(), &settings, &mut unread)?;
        let hidden_backgrounds = unread.background_files();
        drop(unread);
        let before = backgrounds::referenced_files(&guard);
        *guard = settings.clone();
        drop(guard);
        crate::chats::next_prompt::set_enabled(settings.prompt_suggestions.0);
        crate::rules::set_current(&settings.rules);
        // Backgrounds no saved theme uses any more (T-030), only when the used set changed.
        if before != backgrounds::referenced_files(&settings) {
            let dir = self.backgrounds_dir();
            backgrounds::cleanup_unreferenced(&dir, &settings, hidden_backgrounds);
        }
        Ok(settings)
    }
}

/// Refuses a save when the file could not be read at startup, so the owner's saved data
/// is never overwritten with the defaults shown in its place.
fn refuse_if_blocked(blocked: &Option<String>) -> Result<(), String> {
    match blocked {
        Some(why) => Err(format!(
            "{why} when the app started, so it won't be overwritten. Close whatever is \
             holding it and restart the hub."
        )),
        None => Ok(()),
    }
}

// Tauri commands ready to be wired into `src-tauri/src/lib.rs`.

#[tauri::command]
pub fn list_rosters(state: tauri::State<'_, StoreState>) -> Result<Vec<RosterPreset>, String> {
    Ok(state.list_rosters())
}

#[tauri::command]
pub fn save_roster(
    state: tauri::State<'_, StoreState>,
    preset: RosterPreset,
) -> Result<RosterPreset, String> {
    state.save_roster(preset)
}

#[tauri::command]
pub fn delete_roster(state: tauri::State<'_, StoreState>, id: String) -> Result<(), String> {
    state.delete_roster(&id)
}

#[tauri::command]
pub fn get_settings(state: tauri::State<'_, StoreState>) -> Result<AppSettings, String> {
    Ok(state.get_settings())
}

#[tauri::command]
pub fn save_settings(
    state: tauri::State<'_, StoreState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    state.save_settings(settings)
}

#[cfg(test)]
mod tests;
