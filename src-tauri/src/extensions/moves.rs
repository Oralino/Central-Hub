//! Off switch for skills and agents (T-008): neither Claude Code nor Antigravity has one, so
//! "Turn off" moves the skill folder or agent file into `.hub-disabled` beside it, and "Turn on"
//! moves it back (owner decision 2026-12-09). A move is a single rename on the same drive, so it
//! never leaves a half-copied item; nothing is deleted, so no backup is needed.
//! Called by `writer::plan` (setEnabled, Undo) and `writer::apply` (Action::Move).

use std::path::{Path, PathBuf};

use super::model::{DiffKind, DiffLine, Plan, Tool};
use super::roots::Roots;
use super::scan::{Shares, scan};
use super::writer::{Action, UndoRecord};

/// The folder an item lives in when on, and when off, for an id like `claudeCode:skill:x`.
fn homes(roots: &Roots, tool: Tool, kind: &str) -> Option<(PathBuf, PathBuf)> {
    match (tool, kind) {
        (Tool::ClaudeCode, "skill") => Some((
            roots.claude_dir().join("skills"),
            roots.claude_disabled().join("skills"),
        )),
        (Tool::ClaudeCode, "agent") => Some((
            roots.claude_dir().join("agents"),
            roots.claude_disabled().join("agents"),
        )),
        (Tool::Antigravity, "skill") => Some((
            roots.gemini_config().join("skills"),
            roots.agy_disabled().join("skills"),
        )),
        _ => None,
    }
}

/// Plans turning a skill or agent on or off.
pub fn plan_toggle(roots: &Roots, id: &str, enabled: bool) -> Result<(Plan, Action), String> {
    let ext = scan(roots, &Shares::default())
        .extensions
        .into_iter()
        .find(|e| e.id == id)
        .ok_or("That item isn't there any more. Rescan.")?;
    if ext.enabled == enabled {
        return Err(format!(
            "{} is already {}.",
            ext.name,
            if enabled { "on" } else { "off" }
        ));
    }
    let kind = id.split(':').nth(1).unwrap_or("");
    let (on_dir, off_dir) =
        homes(roots, ext.tool, kind).ok_or("This item can't be turned off here.")?;
    // Skills are folders (the scanner reveals the folder); agents are single files.
    let item = ext
        .reveal
        .ok_or("Couldn't find where this item lives. Rescan.")?;
    let name = item.file_name().ok_or("Bad item path.")?.to_owned();
    let (src_dir, dst_dir) = if enabled {
        (&off_dir, &on_dir)
    } else {
        (&on_dir, &off_dir)
    };
    if item.parent() != Some(src_dir.as_path()) {
        return Err("This item isn't in the folder the hub manages, so it can't be moved here. Use Show in folder.".into());
    }
    let to = dst_dir.join(&name);
    if to.exists() {
        return Err(format!(
            "{} already exists, so the hub won't overwrite it. Move or rename one of them first.",
            roots.display(&to)
        ));
    }
    let what = if kind == "agent" { "File" } else { "Folder" };
    let verb = if enabled { "Turn on" } else { "Turn off" };
    let done = if enabled { "Turned on" } else { "Turned off" };
    let tool = ext.tool.label();
    let plan = move_plan(
        roots,
        format!("{verb} {}", ext.name),
        if enabled {
            format!("{tool} loads it again in new sessions.")
        } else {
            format!("{tool} stops loading it in new sessions.")
        },
        what,
        &item,
        &to,
        if enabled {
            "Turn off moves it back to the hub's .hub-disabled folder."
        } else {
            "Nothing is deleted. Turn on moves it back."
        },
    );
    let action = Action::Move {
        from: item.clone(),
        to: to.clone(),
        from_display: roots.display(&item),
        to_display: roots.display(&to),
        message: format!("{done} {}.", ext.name),
    };
    Ok((plan, action))
}

/// Plans the Undo of a move: the same rename in reverse, if both ends are as the hub left them.
pub fn plan_move_back(
    roots: &Roots,
    rec: &UndoRecord,
    from: &Path,
    to: &Path,
) -> Result<(Plan, Action), String> {
    if !is_managed_item(roots, from) || !is_managed_item(roots, to) {
        return Err(
            "This undo record points outside the folders the hub manages, so it was ignored."
                .into(),
        );
    }
    if !to.exists() {
        return Err(format!(
            "{} isn't there any more, so there's nothing to move back.",
            roots.display(to)
        ));
    }
    if from.exists() {
        return Err(format!(
            "{} exists again, so the hub won't overwrite it.",
            roots.display(from)
        ));
    }
    let what = if to.is_dir() { "Folder" } else { "File" };
    let plan = move_plan(
        roots,
        format!("Undo: {}", rec.label.trim_end_matches('.')),
        "Moves it back to where it was.".into(),
        what,
        to,
        from,
        "Nothing is deleted.",
    );
    let action = Action::Move {
        from: to.to_path_buf(),
        to: from.to_path_buf(),
        from_display: roots.display(to),
        to_display: roots.display(from),
        message: format!("Undid: {}.", rec.label.trim_end_matches('.')),
    };
    Ok((plan, action))
}

fn move_plan(
    roots: &Roots,
    title: String,
    subtitle: String,
    what: &str,
    from: &Path,
    to: &Path,
    note: &str,
) -> Plan {
    Plan {
        plan_id: String::new(),
        file_label: format!("{what} to move"),
        title,
        subtitle,
        files: vec![roots.display(from)],
        diff: vec![
            DiffLine {
                kind: DiffKind::Del,
                text: roots.display(from),
            },
            DiffLine {
                kind: DiffKind::Add,
                text: roots.display(to),
            },
        ],
        command: None,
        backups: Vec::new(),
        notes: vec![
            note.to_string(),
            "A move needs no backup: the files stay as they are, in the other folder.".into(),
        ],
    }
}

/// Renames `from` to `to`, refusing to overwrite. Same drive and folder tree, so it is atomic.
pub fn do_move(from: &Path, to: &Path, from_display: &str, to_display: &str) -> Result<(), String> {
    if !from.exists() {
        return Err(format!(
            "{from_display} isn't there any more. Rescan. Nothing was moved."
        ));
    }
    if to.exists() {
        return Err(format!("{to_display} already exists. Nothing was moved."));
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Couldn't create {}: {e}. Nothing was moved.", dir.display()))?;
    }
    let explain = |e: std::io::Error| {
        // 17 = ERROR_NOT_SAME_DEVICE: the folders are linked to different drives.
        if e.raw_os_error() == Some(17) {
            format!(
                "Couldn't move {from_display}: {to_display} is on another drive (a linked folder), and the hub only moves within one drive. Nothing was moved."
            )
        } else {
            format!(
                "Couldn't move {from_display}: {e}. If a program has a file in it open, close it and try again. Nothing was moved."
            )
        }
    };
    if from.is_dir() {
        // Renaming a folder onto an existing one fails on Windows, so this can't overwrite.
        std::fs::rename(from, to).map_err(explain)
    } else {
        // Renaming a file replaces an existing target on Windows; a hard link fails instead,
        // so a file that appeared since the check is never overwritten.
        std::fs::hard_link(from, to).map_err(explain)?;
        std::fs::remove_file(from).map_err(|e| {
            let _ = std::fs::remove_file(to);
            format!("Couldn't move {from_display}: {e}. Nothing was moved.")
        })
    }
}

/// True when `p` sits directly in one of the folders the hub moves skills and agents between.
/// Guards undo records read from disk (T-008 review).
pub fn is_managed_item(roots: &Roots, p: &Path) -> bool {
    let parent = p.parent();
    [
        (Tool::ClaudeCode, "skill"),
        (Tool::ClaudeCode, "agent"),
        (Tool::Antigravity, "skill"),
    ]
    .iter()
    .filter_map(|(t, k)| homes(roots, *t, k))
    .any(|(on, off)| parent == Some(on.as_path()) || parent == Some(off.as_path()))
}

/// Which tool a moved path belongs to (for the undo record).
pub fn tool_of(roots: &Roots, p: &Path) -> Tool {
    if p.starts_with(roots.gemini_config()) {
        Tool::Antigravity
    } else {
        Tool::ClaudeCode
    }
}
