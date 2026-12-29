//! Extensions tab core (T-005): scans MCP servers, plugins, skills, agents and connectors
//! from Claude Code, Antigravity, Codex and claude.ai, and changes other tools' configs only
//! through a plan (preview) followed by an explicit apply (backup, then atomic write).
//! The Tauri commands below are called by `src/extensions/api.ts`.

pub mod backups;
pub mod catalogue;
pub mod codextoml;
pub mod discover;
pub mod jsonfile;
pub mod mask;
pub mod model;
pub mod moves;
pub mod pasted;
pub mod plugin_signin;
pub mod plugins;
pub mod roots;
pub mod scan;
pub mod share;
pub mod signin;
pub mod suggest;
pub mod tryout;
pub mod writer;

use crate::store::io::{load_or_default, write_atomic_verified};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use model::{Applied, BackupFile, Change, Inventory, McpForm, Plan, Tool};
use roots::Roots;
use scan::Shares;
use writer::{Pending, UndoRecord};

/// Undo records kept on disk (newest first); older ones drop off.
const KEEP_UNDO: usize = 100;

/// State held by the app: where things are, pending previews and the undo list
/// (saved to `undo.json` so Undo survives a restart, T-008).
pub struct ExtensionsState {
    pub roots: Roots,
    pub data_dir: PathBuf,
    plans: Mutex<HashMap<String, Pending>>,
    undo: Mutex<HashMap<String, UndoRecord>>,
    shares: Mutex<Shares>,
    /// One write at a time, so two applies never race on the same file.
    apply_lock: Mutex<()>,
    counter: AtomicU64,
}

impl ExtensionsState {
    pub fn new(roots: Roots, data_dir: PathBuf) -> Self {
        let shares = share::load(&data_dir.join("extensions.json"));
        let undo = load_or_default(&data_dir.join("undo.json"));
        Self {
            roots,
            data_dir,
            plans: Mutex::new(HashMap::new()),
            undo: Mutex::new(undo),
            shares: Mutex::new(shares),
            apply_lock: Mutex::new(()),
            counter: AtomicU64::new(1),
        }
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir.join("backups")
    }

    fn next_id(&self, prefix: &str) -> String {
        format!("{prefix}-{}", self.counter.fetch_add(1, Ordering::Relaxed))
    }

    pub fn list(&self) -> Inventory {
        let shares = self
            .shares
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        scan::scan(&self.roots, &shares)
    }

    /// Builds a preview and keeps it until applied, discarded or expired.
    pub fn plan(&self, change: &Change) -> Result<Plan, String> {
        let undo = self.undo.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let (mut plan, action) = writer::plan(change, &self.roots, &self.backups_dir(), &undo)?;
        plan.plan_id = self.next_id("plan");
        let mut plans = self.plans.lock().unwrap_or_else(|e| e.into_inner());
        plans.retain(|_, p| p.created.elapsed() < writer::PLAN_TTL);
        plans.insert(
            plan.plan_id.clone(),
            Pending {
                action,
                created: Instant::now(),
                consumes: match change {
                    Change::Undo { change_id } => Some(change_id.clone()),
                    _ => None,
                },
            },
        );
        Ok(plan)
    }

    /// Applies a preview the owner approved; one apply at a time.
    pub fn apply(&self, plan_id: &str) -> Result<Applied, String> {
        let _guard = self.apply_lock.lock().unwrap_or_else(|e| e.into_inner());
        let pending = self
            .plans
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(plan_id)
            .ok_or("This preview is no longer available. Preview the change again.")?;
        self.plans
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, p| p.created.elapsed() < writer::PLAN_TTL);
        if pending.created.elapsed() >= writer::PLAN_TTL {
            return Err("This preview expired. Preview the change again.".into());
        }
        let (mut applied, rec) = writer::apply(&pending.action, &self.backups_dir(), &self.roots)?;
        // Change ids must stay unique across restarts, since undo records are saved.
        applied.change_id = format!("change-{}-{}", writer::now_secs(), self.next_id("n"));
        let mut undo = self.undo.lock().unwrap_or_else(|e| e.into_inner());
        // A used undo record is dropped, so a stale one can't act later; the undo itself
        // gets a record of its own (which works as redo).
        let consumed = pending
            .consumes
            .as_ref()
            .is_some_and(|c| undo.remove(c).is_some());
        if let Some(rec) = rec {
            undo.insert(applied.change_id.clone(), rec);
            if undo.len() > KEEP_UNDO {
                let mut by_age: Vec<(u64, String)> =
                    undo.iter().map(|(k, r)| (r.created, k.clone())).collect();
                by_age.sort();
                for (_, k) in by_age.iter().take(undo.len() - KEEP_UNDO) {
                    undo.remove(k);
                }
            }
        }
        if consumed || applied.undoable {
            // The change itself is done; a failed save only costs Undo after a restart.
            let _ = save_undo(&self.data_dir.join("undo.json"), &undo);
        }
        Ok(applied)
    }

    /// Whether `tool` has an MCP server of its own called `name`, and if so whether it is on
    /// (T-211). A plugin's servers have their own names. Called by `suggest`.
    pub fn mcp_state(&self, tool: Tool, name: &str) -> Option<bool> {
        self.list()
            .extensions
            .into_iter()
            .find(|e| {
                e.tool == tool
                    && e.kind == model::Kind::Mcp
                    && e.parent.is_none()
                    && e.name.eq_ignore_ascii_case(name)
            })
            .map(|e| e.enabled)
    }

    /// Backups for the Backups dialog (T-008).
    pub fn backups(&self) -> Vec<BackupFile> {
        let undo = self.undo.lock().unwrap_or_else(|e| e.into_inner());
        backups::list(&self.roots, &self.backups_dir(), &undo)
    }

    pub fn discard(&self, plan_id: &str) {
        let mut plans = self.plans.lock().unwrap_or_else(|e| e.into_inner());
        plans.remove(plan_id);
        plans.retain(|_, p| p.created.elapsed() < writer::PLAN_TTL);
    }

    pub fn set_shared(&self, id: &str, tools: &[Tool]) -> Result<(), String> {
        let inv = self.list();
        let ext = inv
            .extensions
            .iter()
            .find(|e| e.id == id)
            .ok_or("Unknown extension. Rescan and try again.")?;
        if !ext.shareable {
            return Err("Only MCP servers can be shared with other tools' agents for now.".into());
        }
        let mut shares = self.shares.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = shares.clone();
        share::set(&mut next, id, ext.kind, ext.tool, tools)?;
        share::save(&self.data_dir.join("extensions.json"), &next)?;
        *shares = next;
        Ok(())
    }

    /// Worker MCP config for a job's worker of `target` (used by the job runner).
    pub fn worker_mcp_config(&self, target: Tool) -> serde_json::Value {
        let shares = self
            .shares
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        share::worker_mcp_config(&self.roots, &shares, target)
    }

    pub fn reveal_path(&self, id: &str) -> Result<PathBuf, String> {
        self.list()
            .extensions
            .into_iter()
            .find(|e| e.id == id)
            .and_then(|e| e.reveal)
            .ok_or_else(|| "There's no folder to show for this item.".to_string())
    }
}

/// Paths, fingerprints and labels only.
fn save_undo(path: &std::path::Path, undo: &HashMap<String, UndoRecord>) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(undo).map_err(|e| e.to_string())?;
    write_atomic_verified(path, &bytes)
}

// Commands are async so file and process work stays off the UI thread.

#[tauri::command]
pub fn list_backups(state: tauri::State<'_, ExtensionsState>) -> Result<Vec<BackupFile>, String> {
    Ok(state.backups())
}

#[tauri::command]
pub fn list_extensions(state: tauri::State<'_, ExtensionsState>) -> Result<Inventory, String> {
    Ok(state.list())
}

#[tauri::command]
pub fn get_mcp_form(
    state: tauri::State<'_, ExtensionsState>,
    id: String,
) -> Result<McpForm, String> {
    writer::mcp_form(&state.roots, &id)
}

#[tauri::command]
pub fn plan_change(
    state: tauri::State<'_, ExtensionsState>,
    change: Change,
) -> Result<Plan, String> {
    state.plan(&change)
}

/// Runs on a blocking thread: a plugin install can take minutes.
#[tauri::command]
pub async fn apply_change(app: tauri::AppHandle, plan_id: String) -> Result<Applied, String> {
    crate::guard::answered(async move {
        use tauri::Manager;
        tauri::async_runtime::spawn_blocking(move || app.state::<ExtensionsState>().apply(&plan_id))
            .await
            .map_err(|e| format!("The change stopped unexpectedly: {e}."))?
    })
    .await
}

#[tauri::command]
pub fn discard_plan(
    state: tauri::State<'_, ExtensionsState>,
    plan_id: String,
) -> Result<(), String> {
    state.discard(&plan_id);
    Ok(())
}

#[tauri::command]
pub fn set_shared(
    state: tauri::State<'_, ExtensionsState>,
    id: String,
    tools: Vec<Tool>,
) -> Result<(), String> {
    state.set_shared(&id, &tools)
}

#[tauri::command]
pub fn reveal_extension(
    state: tauri::State<'_, ExtensionsState>,
    id: String,
) -> Result<(), String> {
    let path = state.reveal_path(&id)?;
    tauri_plugin_opener::reveal_item_in_dir(&path)
        .map_err(|e| format!("Couldn't open the folder: {e}."))
}

#[cfg(test)]
mod tests;
