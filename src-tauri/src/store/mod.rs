//! Persistent hub store for agent roster presets (`rosters.json`) and app settings
//! (`settings.json`) under `<app data>` (T-012).
//!
//! Writes go through a temp file, fsync, atomic rename, and read-back verification.
//! Corrupt files are quarantined to `<name>.<unix ms>.bad` (earlier copies are kept) and
//! replaced in memory with safe defaults. Unknown fields are ignored, not quarantined.

pub mod backgrounds;
pub mod io;
pub mod model;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub use model::{
    AgentSpec, AppSettings, AutoCheckUpdates, BackgroundKind, CloseToTray, CustomTheme,
    DEFAULT_ROSTER_ID, Effort, HandoffWriter, HarnessKind, NotificationSettings, ProviderKind,
    QuotaWarnPct, RoleKind, RosterPreset, SwitchCarry, ThemeAreas, ThemeBackground, ThemeMode,
    default_rosters, validate_agent, validate_id, validate_roster, validate_settings,
};

const ROSTERS_FILE_NAME: &str = "rosters.json";
const SETTINGS_FILE_NAME: &str = "settings.json";
const ROSTERS_FILE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RostersFile {
    version: u32,
    presets: Vec<RosterPreset>,
}

/// Thread-safe state for agent roster presets and app settings.
pub struct StoreState {
    data_dir: PathBuf,
    built_in_rosters: Vec<RosterPreset>,
    custom_rosters: Mutex<Vec<RosterPreset>>,
    settings: Mutex<AppSettings>,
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
        let (custom_rosters, rosters_blocked) =
            match load_custom_rosters(&rosters_path, &built_in_ids) {
                Ok(r) => (r, None),
                Err(e) => (Vec::new(), Some(e)),
            };

        let settings_path = data_dir.join(SETTINGS_FILE_NAME);
        let (settings, settings_blocked) =
            match io::load_json_or_recover(&settings_path, validate_settings) {
                Ok(s) => (s.unwrap_or_default(), None),
                Err(e) => (AppSettings::default(), Some(e)),
            };
        crate::chats::next_prompt::set_enabled(settings.prompt_suggestions.0);
        crate::rules::set_current(&settings.rules);

        Self {
            data_dir,
            built_in_rosters,
            custom_rosters: Mutex::new(custom_rosters),
            settings: Mutex::new(settings),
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
        persist_rosters(&self.rosters_path(), &next)?;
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
        persist_rosters(&self.rosters_path(), &next)?;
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
        let bytes = serde_json::to_vec_pretty(&settings)
            .map_err(|e| format!("Couldn't serialize settings: {e}."))?;
        let mut guard = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        io::write_atomic_verified(&self.settings_path(), &bytes)?;
        let before = backgrounds::referenced_files(&guard);
        *guard = settings.clone();
        drop(guard);
        crate::chats::next_prompt::set_enabled(settings.prompt_suggestions.0);
        crate::rules::set_current(&settings.rules);
        // Backgrounds no saved theme uses any more (T-030), only when the used set changed.
        if before != backgrounds::referenced_files(&settings) {
            backgrounds::cleanup_unreferenced(&self.backgrounds_dir(), &settings);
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

fn load_custom_rosters(
    path: &Path,
    built_in_ids: &HashSet<&str>,
) -> Result<Vec<RosterPreset>, String> {
    let loaded = io::load_json_or_recover::<RostersFile, _>(path, |file| {
        if file.version != ROSTERS_FILE_VERSION {
            return Err(format!(
                "Unsupported rosters file version {}.",
                file.version
            ));
        }
        let mut seen = HashSet::with_capacity(file.presets.len());
        for preset in &file.presets {
            if preset.built_in || built_in_ids.contains(preset.id.as_str()) {
                return Err(format!(
                    "Custom roster '{}' collides with a built-in preset.",
                    preset.id
                ));
            }
            validate_roster(preset)?;
            if !seen.insert(preset.id.as_str()) {
                return Err(format!("Duplicate roster id '{}'.", preset.id));
            }
        }
        Ok(())
    });

    Ok(match loaded? {
        Some(file) => file
            .presets
            .into_iter()
            .filter_map(|p| validate_roster(&p).ok())
            .collect(),
        None => Vec::new(),
    })
}

fn persist_rosters(path: &Path, presets: &[RosterPreset]) -> Result<(), String> {
    let file = RostersFile {
        version: ROSTERS_FILE_VERSION,
        presets: presets.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&file)
        .map_err(|e| format!("Couldn't serialize rosters: {e}."))?;
    io::write_atomic_verified(path, &bytes)
}

// Tauri commands ready to be wired into `src-tauri/src/lib.rs`.

#[tauri::command]
pub async fn list_rosters(
    state: tauri::State<'_, StoreState>,
) -> Result<Vec<RosterPreset>, String> {
    Ok(state.list_rosters())
}

#[tauri::command]
pub async fn save_roster(
    state: tauri::State<'_, StoreState>,
    preset: RosterPreset,
) -> Result<RosterPreset, String> {
    state.save_roster(preset)
}

#[tauri::command]
pub async fn delete_roster(state: tauri::State<'_, StoreState>, id: String) -> Result<(), String> {
    state.delete_roster(&id)
}

#[tauri::command]
pub async fn get_settings(state: tauri::State<'_, StoreState>) -> Result<AppSettings, String> {
    Ok(state.get_settings())
}

#[tauri::command]
pub async fn save_settings(
    state: tauri::State<'_, StoreState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    state.save_settings(settings)
}

#[cfg(test)]
mod tests;
