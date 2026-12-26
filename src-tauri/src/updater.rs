//! Auto-updater engine backed by `tauri-plugin-updater` (T-054).
//! Checks GitHub Releases on startup and every 4 hours when `auto_check_updates` is enabled,
//! downloads and cryptographically verifies NSIS updates in the background, and installs only
//! on an explicit user restart (bypassing `close_to_tray` so NSIS can close cleanly).

use crate::providers::now_ms;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::chats::runs::ChatRuns;
use crate::orchestrator::OrchestratorState;
use crate::store::StoreState;

/// Tauri event emitted whenever the updater snapshot changes.
pub const UPDATER_EVENT_NAME: &str = "updater-status";

/// Delay before the first automatic background check so app startup stays fast.
const STARTUP_CHECK_DELAY: Duration = Duration::from_secs(10);

/// Interval between automatic background update checks.
const BACKGROUND_CHECK_INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);

/// Minimum gap between progress events emitted during a download.
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);

/// Lifecycle state of the auto-updater shown in Settings > General and the sidebar footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Downloading,
    Ready,
    Installing,
    Error,
}

/// Serializable updater snapshot sent over IPC (`get_updater_state`, `updater-status`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterSnapshot {
    pub current_version: String,
    pub status: UpdateStatus,
    pub available_version: Option<String>,
    pub release_notes: Option<String>,
    pub pub_date: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub last_checked_ms: Option<u64>,
    pub error: Option<String>,
}

impl UpdaterSnapshot {
    fn initial(current_version: String) -> Self {
        Self {
            current_version,
            status: UpdateStatus::Idle,
            available_version: None,
            release_notes: None,
            pub_date: None,
            downloaded_bytes: 0,
            total_bytes: None,
            last_checked_ms: None,
            error: None,
        }
    }
}

/// Counts of active chats and build jobs checked before restarting to install an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveWorkSummary {
    pub running_jobs: usize,
    pub active_chats: usize,
}

struct PendingUpdate {
    update: Update,
    bytes: Vec<u8>,
}

struct UpdaterInner {
    snapshot: UpdaterSnapshot,
    pending: Option<PendingUpdate>,
}

/// Managed Tauri state holding the latest updater snapshot and any verified downloaded payload.
/// Keeps zero update bytes in memory while idle; populated only when an update is ready.
pub struct UpdaterState {
    inner: Mutex<UpdaterInner>,
}

impl UpdaterState {
    /// Creates an idle updater state tagged with the running app's semantic version.
    pub fn new(current_version: String) -> Self {
        Self {
            inner: Mutex::new(UpdaterInner {
                snapshot: UpdaterSnapshot::initial(current_version),
                pending: None,
            }),
        }
    }

    /// Returns a cloned snapshot of the current updater state.
    pub fn snapshot(&self) -> UpdaterSnapshot {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot
            .clone()
    }

    /// Attempts to enter the `Checking` state, returning the previous status and new snapshot.
    /// Returns `None` if a check, download, or install is already in flight.
    fn try_begin_check(&self) -> Option<(UpdateStatus, UpdaterSnapshot)> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(
            inner.snapshot.status,
            UpdateStatus::Checking | UpdateStatus::Downloading | UpdateStatus::Installing
        ) {
            return None;
        }
        let prev = inner.snapshot.status;
        inner.snapshot.status = UpdateStatus::Checking;
        inner.snapshot.error = None;
        Some((prev, inner.snapshot.clone()))
    }

    /// Records that no newer release was found on GitHub Releases.
    fn finish_up_to_date(&self, checked_ms: u64) -> UpdaterSnapshot {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.pending = None;
        inner.snapshot.status = UpdateStatus::UpToDate;
        inner.snapshot.available_version = None;
        inner.snapshot.release_notes = None;
        inner.snapshot.pub_date = None;
        inner.snapshot.downloaded_bytes = 0;
        inner.snapshot.total_bytes = None;
        inner.snapshot.last_checked_ms = Some(checked_ms);
        inner.snapshot.error = None;
        inner.snapshot.clone()
    }

    /// If the already-downloaded payload matches `version`, refreshes `last_checked_ms` and
    /// restores `Ready` without downloading again.
    fn reuse_ready_if_same(&self, version: &str, checked_ms: u64) -> Option<UpdaterSnapshot> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let same = inner
            .pending
            .as_ref()
            .is_some_and(|p| p.update.version == version);
        if !same {
            return None;
        }
        inner.snapshot.status = UpdateStatus::Ready;
        inner.snapshot.last_checked_ms = Some(checked_ms);
        inner.snapshot.error = None;
        Some(inner.snapshot.clone())
    }

    /// Marks the start of a background download for `version`.
    fn begin_download(
        &self,
        version: String,
        release_notes: Option<String>,
        pub_date: Option<String>,
        checked_ms: u64,
    ) -> UpdaterSnapshot {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.snapshot.status = UpdateStatus::Downloading;
        inner.snapshot.available_version = Some(version);
        inner.snapshot.release_notes = release_notes;
        inner.snapshot.pub_date = pub_date;
        inner.snapshot.downloaded_bytes = 0;
        inner.snapshot.total_bytes = None;
        inner.snapshot.last_checked_ms = Some(checked_ms);
        inner.snapshot.error = None;
        inner.snapshot.clone()
    }

    /// Updates download byte progress while in `Downloading`. Returns `None` if state moved on.
    fn record_progress(&self, downloaded: u64, total: Option<u64>) -> Option<UpdaterSnapshot> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.snapshot.status != UpdateStatus::Downloading {
            return None;
        }
        inner.snapshot.downloaded_bytes = downloaded;
        if total.is_some() {
            inner.snapshot.total_bytes = total;
        }
        Some(inner.snapshot.clone())
    }

    /// Stores the verified downloaded installer payload and transitions to `Ready` if still downloading.
    fn finish_ready(&self, update: Update, bytes: Vec<u8>) -> UpdaterSnapshot {
        let size = bytes.len() as u64;
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.snapshot.status != UpdateStatus::Downloading {
            return inner.snapshot.clone();
        }
        inner.snapshot.status = UpdateStatus::Ready;
        inner.snapshot.available_version = Some(update.version.clone());
        inner.snapshot.release_notes = normalize_notes(update.body.as_deref());
        inner.snapshot.pub_date = update.date.map(|d| d.to_string());
        inner.snapshot.downloaded_bytes = size;
        inner.snapshot.total_bytes = Some(size);
        inner.snapshot.error = None;
        inner.pending = Some(PendingUpdate { update, bytes });
        inner.snapshot.clone()
    }

    /// Handles a check or download failure. Interactive checks surface the error; quiet
    /// background checks restore the prior non-error status (and any already-verified pending
    /// update's metadata) so failed download attempts never leave stale version info behind.
    fn finish_error(
        &self,
        prev_status: UpdateStatus,
        interactive: bool,
        message: String,
    ) -> UpdaterSnapshot {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let inner = &mut *guard;
        if inner.snapshot.status == UpdateStatus::Installing {
            return inner.snapshot.clone();
        }
        if interactive {
            if inner.pending.is_none() {
                clear_download_fields(&mut inner.snapshot);
            } else if let Some(pending) = &inner.pending {
                restore_pending_fields(&mut inner.snapshot, pending);
            }
            inner.snapshot.status = UpdateStatus::Error;
            inner.snapshot.error = Some(message);
        } else if let Some(pending) = &inner.pending {
            restore_pending_fields(&mut inner.snapshot, pending);
            inner.snapshot.status = UpdateStatus::Ready;
            inner.snapshot.error = None;
        } else {
            clear_download_fields(&mut inner.snapshot);
            inner.snapshot.status = match prev_status {
                UpdateStatus::UpToDate => UpdateStatus::UpToDate,
                _ => UpdateStatus::Idle,
            };
            inner.snapshot.error = None;
        }
        inner.snapshot.clone()
    }

    /// Takes the verified pending update out of state and transitions to `Installing`.
    /// Requires `status == UpdateStatus::Ready` so an in-flight check/download cannot race install.
    fn take_for_install(&self) -> Result<(PendingUpdate, UpdaterSnapshot), String> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let inner = &mut *guard;
        if inner.snapshot.status == UpdateStatus::Installing {
            return Err("Update is already installing.".into());
        }
        if inner.snapshot.status != UpdateStatus::Ready {
            return Err("No downloaded update is ready to install.".into());
        }
        let pending = inner
            .pending
            .take()
            .ok_or_else(|| "No downloaded update is ready to install.".to_string())?;
        inner.snapshot.status = UpdateStatus::Installing;
        inner.snapshot.error = None;
        Ok((pending, inner.snapshot.clone()))
    }

    /// Records a failed install attempt so the UI clears `Installing` and surfaces the error.
    fn finish_install_error(&self, message: String) -> UpdaterSnapshot {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.snapshot.status = UpdateStatus::Error;
        inner.snapshot.error = Some(message);
        inner.snapshot.clone()
    }
}

fn normalize_notes(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn clear_download_fields(snapshot: &mut UpdaterSnapshot) {
    snapshot.available_version = None;
    snapshot.release_notes = None;
    snapshot.pub_date = None;
    snapshot.downloaded_bytes = 0;
    snapshot.total_bytes = None;
}

fn restore_pending_fields(snapshot: &mut UpdaterSnapshot, pending: &PendingUpdate) {
    let size = pending.bytes.len() as u64;
    snapshot.available_version = Some(pending.update.version.clone());
    snapshot.release_notes = normalize_notes(pending.update.body.as_deref());
    snapshot.pub_date = pending.update.date.map(|d| d.to_string());
    snapshot.downloaded_bytes = size;
    snapshot.total_bytes = Some(size);
}

/// Formats raw `tauri-plugin-updater` errors into concise, user-facing guidance.
fn friendly_updater_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("404") || lower.contains("could not fetch a valid release json") {
        return "No published update manifest was found on GitHub Releases yet.".into();
    }
    if lower.contains("signature") || lower.contains("pubkey") {
        return "Downloaded update failed signature verification and was discarded.".into();
    }
    if lower.contains("dns") || lower.contains("timed out") || lower.contains("connection") {
        return "Could not reach GitHub Releases. Check your internet connection and try again."
            .into();
    }
    format!("Could not check for updates: {}", raw.trim())
}

fn emit_snapshot(app: &AppHandle, snapshot: &UpdaterSnapshot) {
    let _ = app.emit(UPDATER_EVENT_NAME, snapshot);
}

/// Runs one check + background download cycle against GitHub Releases.
/// Called by both `start_background_loop` (quiet) and `check_for_update` (interactive).
async fn run_check_and_download(app: &AppHandle, interactive: bool) -> UpdaterSnapshot {
    let state = app.state::<UpdaterState>();
    let Some((prev_status, checking_snap)) = state.try_begin_check() else {
        return state.snapshot();
    };
    emit_snapshot(app, &checking_snap);

    let updater = match app.updater() {
        Ok(u) => u,
        Err(e) => {
            let snap = state.finish_error(
                prev_status,
                interactive,
                friendly_updater_error(&e.to_string()),
            );
            emit_snapshot(app, &snap);
            return snap;
        }
    };

    let check_result = updater.check().await;
    let checked_ms = now_ms();

    let update = match check_result {
        Ok(Some(update)) => update,
        Ok(None) => {
            let snap = state.finish_up_to_date(checked_ms);
            emit_snapshot(app, &snap);
            return snap;
        }
        Err(e) => {
            let snap = state.finish_error(
                prev_status,
                interactive,
                friendly_updater_error(&e.to_string()),
            );
            emit_snapshot(app, &snap);
            return snap;
        }
    };

    if let Some(reused) = state.reuse_ready_if_same(&update.version, checked_ms) {
        emit_snapshot(app, &reused);
        return reused;
    }

    let downloading_snap = state.begin_download(
        update.version.clone(),
        normalize_notes(update.body.as_deref()),
        update.date.map(|d| d.to_string()),
        checked_ms,
    );
    emit_snapshot(app, &downloading_snap);

    let progress_app = app.clone();
    let progress_state = Mutex::new((0u64, None::<Instant>));

    let download_result = update
        .download(
            move |chunk_len, content_len| {
                let mut guard = progress_state.lock().unwrap_or_else(|e| e.into_inner());
                guard.0 = guard.0.saturating_add(chunk_len as u64);
                let downloaded = guard.0;
                if guard
                    .1
                    .is_none_or(|last| last.elapsed() >= PROGRESS_EMIT_INTERVAL)
                {
                    guard.1 = Some(Instant::now());
                    if let Some(snap) = progress_app
                        .state::<UpdaterState>()
                        .record_progress(downloaded, content_len)
                    {
                        emit_snapshot(&progress_app, &snap);
                    }
                }
            },
            || {},
        )
        .await;

    match download_result {
        Ok(bytes) => {
            let snap = state.finish_ready(update, bytes);
            emit_snapshot(app, &snap);
            snap
        }
        Err(e) => {
            let snap = state.finish_error(
                prev_status,
                interactive,
                friendly_updater_error(&e.to_string()),
            );
            emit_snapshot(app, &snap);
            snap
        }
    }
}

/// Spawns the background check loop during app setup: waits `STARTUP_CHECK_DELAY`, checks once
/// if `auto_check_updates` is enabled, then repeats every `BACKGROUND_CHECK_INTERVAL`.
pub fn start_background_loop(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(STARTUP_CHECK_DELAY);
        loop {
            let enabled = app
                .state::<StoreState>()
                .get_settings()
                .auto_check_updates
                .0;
            if enabled {
                let checked = crate::guard::caught("the update check", || {
                    tauri::async_runtime::block_on(run_check_and_download(&app, false));
                });
                if checked.is_none() {
                    end_crashed_check(&app, false, crate::guard::COMMAND_CRASHED.into());
                }
            }
            std::thread::sleep(BACKGROUND_CHECK_INTERVAL);
        }
    });
}

/// Returns the current updater snapshot for Settings > General and the sidebar indicator.
#[tauri::command]
pub fn get_updater_state(state: State<'_, UpdaterState>) -> UpdaterSnapshot {
    state.snapshot()
}

/// Runs an interactive update check against GitHub Releases and downloads any verified update.
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> Result<UpdaterSnapshot, String> {
    let checked = async { Ok(run_check_and_download(&app, true).await) };
    match crate::guard::answered(checked).await {
        Ok(snap) => Ok(snap),
        Err(e) => Ok(end_crashed_check(&app, true, e)),
    }
}

/// Takes the updater out of "Checking" after a check that crashed; no later check could start
/// otherwise (T-183).
fn end_crashed_check(app: &AppHandle, interactive: bool, error: String) -> UpdaterSnapshot {
    let state = app.state::<UpdaterState>();
    let snap = state.finish_error(UpdateStatus::Idle, interactive, error);
    emit_snapshot(app, &snap);
    snap
}

/// Counts active build jobs and in-flight chat turns so the UI can confirm before restarting.
#[tauri::command]
pub fn get_active_work_counts(
    jobs: State<'_, OrchestratorState>,
    chats: State<'_, ChatRuns>,
) -> ActiveWorkSummary {
    ActiveWorkSummary {
        running_jobs: jobs.active_job_count(),
        active_chats: chats.active_run_count(),
    }
}

/// Installs the already-downloaded, signature-verified update and restarts Central.
/// Disables `close_to_tray` before invoking Windows NSIS so the installer can close cleanly.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    crate::guard::answered(async move {
        let (pending, installing_snap) = app.state::<UpdaterState>().take_for_install()?;
        emit_snapshot(&app, &installing_snap);

        crate::tray::set_allow_exit_for_update(true);

        let install_res =
            tauri::async_runtime::spawn_blocking(move || pending.update.install(pending.bytes))
                .await;

        match install_res {
            Ok(Ok(())) => {
                app.restart();
            }
            Ok(Err(e)) => {
                crate::tray::set_allow_exit_for_update(false);
                let msg = format!("Could not install update: {e}");
                let snap = app
                    .state::<UpdaterState>()
                    .finish_install_error(msg.clone());
                emit_snapshot(&app, &snap);
                Err(msg)
            }
            Err(e) => {
                crate::tray::set_allow_exit_for_update(false);
                let msg = format!("Could not launch installer task: {e}");
                let snap = app
                    .state::<UpdaterState>()
                    .finish_install_error(msg.clone());
                emit_snapshot(&app, &snap);
                Err(msg)
            }
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_state_and_concurrent_check_guard() {
        let state = UpdaterState::new("0.1.0".into());
        let init = state.snapshot();
        assert_eq!(init.current_version, "0.1.0");
        assert_eq!(init.status, UpdateStatus::Idle);
        assert!(init.available_version.is_none());

        // First check transitions to Checking; a concurrent check is rejected.
        let (prev, snap) = state.try_begin_check().expect("first check allowed");
        assert_eq!(prev, UpdateStatus::Idle);
        assert_eq!(snap.status, UpdateStatus::Checking);
        assert!(state.try_begin_check().is_none());

        // Up-to-date clears error and records lastCheckedMs.
        let up_to_date = state.finish_up_to_date(1_700_000_000_000);
        assert_eq!(up_to_date.status, UpdateStatus::UpToDate);
        assert_eq!(up_to_date.last_checked_ms, Some(1_700_000_000_000));
        assert!(up_to_date.error.is_none());
    }

    #[test]
    fn background_error_stays_quiet_while_interactive_surfaces_error() {
        let state = UpdaterState::new("0.1.0".into());
        let (prev, _) = state.try_begin_check().unwrap();
        let quiet = state.finish_error(prev, false, "network down".into());
        assert_eq!(quiet.status, UpdateStatus::Idle);
        assert!(quiet.error.is_none());

        // UpToDate stays UpToDate after a quiet background failure.
        state.finish_up_to_date(123);
        let (prev, _) = state.try_begin_check().unwrap();
        let quiet2 = state.finish_error(prev, false, "network down".into());
        assert_eq!(quiet2.status, UpdateStatus::UpToDate);
        assert!(quiet2.error.is_none());

        // Interactive failure sets Error with the friendly message.
        let (prev, _) = state.try_begin_check().unwrap();
        let loud = state.finish_error(prev, true, "network down".into());
        assert_eq!(loud.status, UpdateStatus::Error);
        assert_eq!(loud.error.as_deref(), Some("network down"));
    }

    #[test]
    fn download_progress_and_friendly_error_mapping() {
        let state = UpdaterState::new("0.1.0".into());
        let dl = state.begin_download(
            "0.2.0".into(),
            Some("New auto-updater".into()),
            Some("2026-12-12T00:00:00Z".into()),
            42,
        );
        assert_eq!(dl.status, UpdateStatus::Downloading);
        assert_eq!(dl.available_version.as_deref(), Some("0.2.0"));
        assert!(state.try_begin_check().is_none());

        let prog = state
            .record_progress(1024, Some(4096))
            .expect("progress recorded while downloading");
        assert_eq!(prog.downloaded_bytes, 1024);
        assert_eq!(prog.total_bytes, Some(4096));

        // Failing a download without a prior pending update clears stale version metadata.
        let cleared =
            state.finish_error(UpdateStatus::UpToDate, false, "download interrupted".into());
        assert_eq!(cleared.status, UpdateStatus::UpToDate);
        assert!(cleared.available_version.is_none());
        assert!(cleared.release_notes.is_none());
        assert_eq!(cleared.downloaded_bytes, 0);
        assert!(cleared.total_bytes.is_none());
        assert!(state.record_progress(2048, Some(4096)).is_none());

        assert!(
            friendly_updater_error("Could not fetch a valid release JSON from the remote")
                .contains("No published update manifest")
        );
        assert!(
            friendly_updater_error("invalid signature for updater archive")
                .contains("signature verification")
        );
        assert!(
            friendly_updater_error("dns error: failed to lookup address")
                .contains("internet connection")
        );
    }

    #[test]
    fn snapshot_serializes_in_camel_case() {
        let state = UpdaterState::new("0.1.0".into());
        let val = serde_json::to_value(state.snapshot()).unwrap();
        assert_eq!(val["currentVersion"], serde_json::json!("0.1.0"));
        assert_eq!(val["status"], serde_json::json!("idle"));
        assert_eq!(val["downloadedBytes"], serde_json::json!(0));
    }

    #[test]
    fn install_without_pending_update_returns_error() {
        let state = UpdaterState::new("0.1.0".into());
        assert!(state.take_for_install().is_err());
    }

    #[test]
    fn tray_exit_flag_toggles() {
        crate::tray::set_allow_exit_for_update(true);
        assert!(crate::tray::is_exit_allowed_for_update());
        crate::tray::set_allow_exit_for_update(false);
        assert!(!crate::tray::is_exit_allowed_for_update());
    }
}
