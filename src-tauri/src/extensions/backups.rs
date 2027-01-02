//! Backups dialog (T-008): lists the hub's backups per config file and restores one.
//! Restore brings back only the sections the hub manages in that file (for `~/.claude.json`,
//! the MCP server maps), so Claude Code's own state in the same file is left alone; it goes
//! through the normal plan/apply path (preview, fresh backup, byte-checked atomic write).
//! Called by `ExtensionsState::backups` and `writer::plan` (Change::RestoreBackup).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::jsonfile::JsonDoc;
use super::model::{BackupEntry, BackupFile, Plan, Tool};
use super::roots::{PARKED_KEY, Roots};
use super::writer::{Action, UndoRecord, file_plan, fingerprint};

/// Config files the hub writes, with the top-level keys it manages in each. `None` would mean
/// the whole file. The plugin registry (`installed_plugins.json`) is left out: restoring it
/// can't bring back plugin files, so it would point at plugins that aren't there.
/// Codex and Grok `config.toml` files are backed up on every write and restored via Undo instead.
pub fn managed_files(roots: &Roots) -> Vec<(Tool, PathBuf, Option<Vec<&'static str>>)> {
    vec![
        (
            Tool::ClaudeCode,
            roots.claude_json(),
            Some(vec!["mcpServers", PARKED_KEY]),
        ),
        (
            Tool::ClaudeCode,
            roots.claude_settings(),
            Some(vec!["enabledPlugins"]),
        ),
        (Tool::Antigravity, roots.agy_mcp(), Some(vec!["mcpServers"])),
        (Tool::Antigravity, roots.agy_config(), Some(vec!["plugins"])),
    ]
}

/// The config file a backup belongs to: the backup is `<file name>.<stamp>.bak` in the
/// tool's folder, and the stamp starts with a digit.
fn target_of(
    roots: &Roots,
    tool: Tool,
    backup_name: &str,
) -> Option<(PathBuf, Option<Vec<&'static str>>)> {
    managed_files(roots)
        .into_iter()
        .find_map(|(t, path, keys)| {
            let name = path.file_name()?.to_string_lossy().to_string();
            let rest = backup_name.strip_prefix(&format!("{name}."))?;
            (t == tool && rest.starts_with(|c: char| c.is_ascii_digit()) && rest.ends_with(".bak"))
                .then_some((path, keys))
        })
}

/// Every backup, grouped by config file, newest first.
pub fn list(
    roots: &Roots,
    backups_dir: &Path,
    undo: &HashMap<String, UndoRecord>,
) -> Vec<BackupFile> {
    let mut by_file: Vec<BackupFile> = Vec::new();
    let mut current: HashMap<PathBuf, Option<(usize, u64)>> = HashMap::new();
    for tool in [Tool::ClaudeCode, Tool::Antigravity] {
        let dir = backups_dir.join(tool.key());
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<String> = rd
            .filter_map(Result::ok)
            .filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort_by(|a, b| b.cmp(a));
        for name in names {
            let Some((target, _)) = target_of(roots, tool, &name) else {
                continue;
            };
            let path = dir.join(&name);
            let rec = undo
                .values()
                .find(|r| r.backup.as_deref() == Some(path.as_path()));
            let undoable =
                rec.is_some_and(|r| cached_fingerprint(&mut current, &r.path) == r.written);
            let time = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let entry = BackupEntry {
                id: format!("{}/{name}", tool.key()),
                label: rec.map(|r| r.label.clone()),
                time,
                undoable,
            };
            let file = roots.display(&target);
            match by_file
                .iter_mut()
                .find(|f| f.tool == tool && f.file == file)
            {
                Some(f) => f.entries.push(entry),
                None => by_file.push(BackupFile {
                    tool,
                    file,
                    entries: vec![entry],
                }),
            }
        }
    }
    by_file
}

/// Plans restoring the managed sections of a config file from one backup.
pub fn plan_restore(
    roots: &Roots,
    backups_dir: &Path,
    backup_id: &str,
) -> Result<(Plan, Action), String> {
    let bad = || "That backup isn't there any more. Open Backups again.".to_string();
    let (tool_key, name) = backup_id.split_once('/').ok_or_else(bad)?;
    let tool = match tool_key {
        "claudeCode" => Tool::ClaudeCode,
        "antigravity" => Tool::Antigravity,
        _ => return Err(bad()),
    };
    // The id comes from the UI: only a plain file name inside the tool's backup folder.
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.contains("..") {
        return Err(bad());
    }
    let (target, keys) = target_of(roots, tool, name).ok_or_else(bad)?;
    let backup_path = backups_dir.join(tool_key).join(name);
    let bytes = std::fs::read(&backup_path).map_err(|_| bad())?;
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let old: Value = serde_json::from_slice(body)
        .map_err(|_| "That backup isn't valid JSON, so it can't be restored.".to_string())?;
    let old_obj = old
        .as_object()
        .ok_or("That backup doesn't hold a JSON object.")?;

    let display = roots.display(&target);
    let doc = JsonDoc::read(&target, &display, Some(json!({})))?;
    let mut new = doc.value.clone();
    let obj = new
        .as_object_mut()
        .ok_or("The current file doesn't hold a JSON object.")?;
    let keys: Vec<String> = match &keys {
        Some(k) => k.iter().map(|s| s.to_string()).collect(),
        None => {
            let mut all: Vec<String> = old_obj.keys().cloned().collect();
            all.extend(obj.keys().filter(|k| !old_obj.contains_key(*k)).cloned());
            all
        }
    };
    for k in &keys {
        match old_obj.get(k) {
            Some(v) => {
                obj.insert(k.clone(), v.clone());
            }
            None => {
                obj.shift_remove(k);
            }
        }
    }
    if new == doc.value {
        return Err("The file already matches this backup.".into());
    }
    let sections: Vec<Vec<String>> = keys.iter().map(|k| vec![k.clone()]).collect();
    let stamp = name
        .rsplit_once(".bak")
        .and_then(|(n, _)| n.rsplit('.').next())
        .unwrap_or("");
    let (mut plan, action) = file_plan(
        format!(
            "Restore {}",
            target
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default()
        ),
        tool,
        &doc,
        roots,
        backups_dir,
        &new,
        sections,
        format!("Restored {display} from the backup of {stamp}."),
    );
    plan.subtitle = format!("Brings back the extension settings from the backup of {stamp} (UTC).");
    if keys.len() < doc.value.as_object().map(|o| o.len()).unwrap_or(0) {
        plan.notes.push(format!(
            "Only {} come back; other settings in this file stay as they are.",
            keys.join(" and ")
        ));
    }
    Ok((plan, action))
}

/// The config file's current fingerprint, read once per path.
fn cached_fingerprint(
    cache: &mut HashMap<PathBuf, Option<(usize, u64)>>,
    path: &Path,
) -> Option<(usize, u64)> {
    *cache
        .entry(path.to_path_buf())
        .or_insert_with(|| fingerprint(std::fs::read(path).ok().as_deref()))
}

#[cfg(test)]
mod fingerprint_cache_tests {
    use super::*;

    #[test]
    fn a_path_is_read_only_once() {
        let dir = std::env::temp_dir().join(format!("hub-fpcache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("c.json");
        std::fs::write(&f, b"one").unwrap();
        let mut cache = HashMap::new();
        let first = cached_fingerprint(&mut cache, &f);
        assert!(first.is_some());
        std::fs::write(&f, b"two!").unwrap();
        assert_eq!(cached_fingerprint(&mut cache, &f), first);
        assert_eq!(cache.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
