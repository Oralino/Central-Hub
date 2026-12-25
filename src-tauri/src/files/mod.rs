//! File cards and the file viewer's read side (T-089). Read-only: every command takes the
//! chat's folder (`root`) and a path the agent wrote, in any shape (relative, Windows or
//! POSIX absolute, with `/` or `\`), and only answers for files inside that folder.
//! `..`, symlinks that leave the folder, `.git/` and secret-looking files (`.env`, keys,
//! credentials) are refused with a plain reason. Nothing is written, nothing is run.

mod docs;
pub mod guard;
#[cfg(test)]
mod tests;

pub use guard::is_secret_path;

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use tauri::Manager;

use crate::artifacts::{check_relative, resolve_in_root};
use crate::workspace::git::normalize_git_path;

/// Paths answered per `file_probe` call.
const MAX_PROBE: usize = 200;
/// Largest slice of a text file sent to the viewer.
pub const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;

/// How a path fared. The card shows `reason` as is.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProbeState {
    File,
    Dir,
    Missing,
    /// Outside the chat's folder, or on another system (a `/home/...` path on Windows).
    Outside,
    /// A secret-looking file or `.git/`: never opened.
    Blocked,
    Unreadable,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileProbe {
    /// The path as it was asked for.
    pub input: String,
    pub state: ProbeState,
    /// Path inside the folder, with `/` separators; absent when outside or blocked.
    pub rel: Option<String>,
    pub size: u64,
    pub modified_ms: u64,
    /// Plain words for a card that can't open the file.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextSlice {
    pub text: String,
    pub size: u64,
    /// The file is longer than what was read.
    pub truncated: bool,
    pub binary: bool,
}

// ---------------------------------------------------------------------------------------
// Path rules

/// Windows drive path (`C:\x`, `c:/x`) or UNC.
fn is_windows_absolute(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || s.starts_with("\\\\")
}

fn lexical(s: &str) -> String {
    let s = s.replace('/', "\\");
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).to_string();
    s.trim_end_matches('\\').to_lowercase()
}

/// What the agent wrote, without wrapping characters and URI dress (`file:///C:/x%20y`).
pub fn clean_input(input: &str) -> String {
    let mut s = input
        .trim()
        .trim_matches(|c| matches!(c, '`' | '"' | '\'' | '<' | '>'))
        .trim()
        .to_string();
    if let Some(rest) = s.strip_prefix("file:///") {
        s = percent_decode(rest);
    } else if let Some(rest) = s.strip_prefix("file://") {
        s = percent_decode(rest);
    }
    s
}

pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        // Work on bytes: slicing the string here could cut a multi-byte character in two.
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(hi), Some(lo)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(hi * 16 + lo);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Maps any path shape to a path relative to `root`, or says why it can't be one.
pub fn to_relative(root: &Path, input: &str) -> Result<String, (ProbeState, String)> {
    let s = clean_input(input);
    if s.is_empty() {
        return Err((ProbeState::Missing, "No file name was given.".into()));
    }
    let outside = |what: &str| {
        (
            ProbeState::Outside,
            format!("{what} is outside this chat's folder, so the hub doesn't open it."),
        )
    };
    let posix_abs = s.starts_with('/') && !is_windows_absolute(&s);
    let rel = if is_windows_absolute(&s) {
        let root_l = lexical(&normalize_git_path(root).to_string_lossy());
        let file_l = lexical(&s);
        let prefix = format!("{root_l}\\");
        if file_l == root_l {
            return Err((ProbeState::Dir, "This is the chat's folder itself.".into()));
        }
        if !file_l.starts_with(&prefix) {
            return Err(outside("This file"));
        }
        // Keep the original letter case: slice the cleaned input by the same length.
        s.strip_prefix(r"\\?\")
            .unwrap_or(&s)
            .replace('\\', "/")
            .chars()
            .skip(prefix.chars().count())
            .collect::<String>()
    } else if posix_abs {
        return Err(outside("This path"));
    } else {
        s.replace('\\', "/")
    };
    let rel = rel.trim_start_matches("./").to_string();
    if rel.split('/').any(|c| c == "..") {
        return Err(outside("This path"));
    }
    if let Some(why) = guard::odd_component(&rel) {
        return Err((ProbeState::Blocked, why));
    }
    if is_secret_path(&rel) {
        return Err((
            ProbeState::Blocked,
            "The hub never opens secret files such as .env files, keys or credentials.".into(),
        ));
    }
    check_relative(&rel).map_err(|e| (ProbeState::Blocked, e))?;
    Ok(rel)
}

fn modified_ms(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

/// Resolves a file the viewer may open: relative path, inside the folder, not secret, a file.
pub fn resolve_file(root: &Path, input: &str) -> Result<(String, PathBuf), String> {
    let rel = to_relative(root, input).map_err(|(_, why)| why)?;
    let full = resolve_in_root(root, &rel, true)?;
    guard::check_resolved(root, &full)?;
    if !full.is_file() {
        return Err(format!("{rel} isn't a file."));
    }
    Ok((rel, full))
}

pub fn probe_one(root: &Path, input: &str) -> FileProbe {
    let base = |state, rel: Option<String>, size, modified_ms, reason: Option<String>| FileProbe {
        input: input.to_string(),
        state,
        rel,
        size,
        modified_ms,
        reason,
    };
    let rel = match to_relative(root, input) {
        Ok(r) => r,
        Err((state, why)) => return base(state, None, 0, 0, Some(why)),
    };
    let full = match resolve_in_root(root, &rel, true) {
        Ok(p) => p,
        Err(why) => {
            let missing = !root.join(&rel).exists();
            return if missing {
                base(
                    ProbeState::Missing,
                    Some(rel),
                    0,
                    0,
                    Some(
                        "This file isn't on disk any more. It may have been moved or deleted."
                            .into(),
                    ),
                )
            } else {
                base(ProbeState::Outside, None, 0, 0, Some(why))
            };
        }
    };
    if let Err(why) = guard::check_resolved(root, &full) {
        return base(ProbeState::Blocked, None, 0, 0, Some(why));
    }
    let Ok(meta) = fs::metadata(&full) else {
        return base(
            ProbeState::Unreadable,
            Some(rel),
            0,
            0,
            Some("Windows won't let the hub read this file.".into()),
        );
    };
    if meta.is_dir() {
        return base(ProbeState::Dir, Some(rel), 0, modified_ms(&full), None);
    }
    base(
        ProbeState::File,
        Some(rel),
        meta.len(),
        modified_ms(&full),
        None,
    )
}

/// Reads at most `max` bytes of a file; says so when it cut the file.
pub fn read_slice(path: &Path, max: u64) -> Result<TextSlice, String> {
    let size = fs::metadata(path)
        .map_err(|e| format!("The file can't be read: {e}"))?
        .len();
    let mut buf = Vec::new();
    File::open(path)
        .and_then(|f| f.take(max).read_to_end(&mut buf))
        .map_err(|e| format!("The file can't be read: {e}"))?;
    let truncated = size > buf.len() as u64;
    let binary = buf.iter().take(8192).any(|b| *b == 0);
    if binary {
        return Ok(TextSlice {
            text: String::new(),
            size,
            truncated,
            binary: true,
        });
    }
    // A cut can land inside a multi-byte character; drop the broken tail instead of showing U+FFFD.
    if truncated
        && let Err(e) = std::str::from_utf8(&buf)
        && e.error_len().is_none()
    {
        buf.truncate(e.valid_up_to());
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
    Ok(TextSlice {
        text,
        size,
        truncated,
        binary: false,
    })
}

// ---------------------------------------------------------------------------------------
// Commands

/// One card per path: does it exist, how big, or why it can't be opened.
#[tauri::command(async)]
pub fn file_probe(root: String, paths: Vec<String>) -> Result<Vec<FileProbe>, String> {
    let root = guard::checked_root(&root)?;
    Ok(paths
        .iter()
        .take(MAX_PROBE)
        .map(|p| probe_one(&root, p))
        .collect())
}

/// The first `max_bytes` (at most 2 MB) of a text file.
#[tauri::command(async)]
pub fn file_read_text(
    root: String,
    path: String,
    max_bytes: Option<u64>,
) -> Result<TextSlice, String> {
    let root = guard::checked_root(&root)?;
    let (_, full) = resolve_file(&root, &path)?;
    read_slice(
        &full,
        max_bytes.unwrap_or(MAX_TEXT_BYTES).min(MAX_TEXT_BYTES),
    )
}

/// Lets the page stream one checked file (image, PDF, audio, video) through the asset
/// protocol and returns its absolute path for `convertFileSrc`. Only that exact file is allowed.
#[tauri::command(async)]
pub fn file_serve(app: tauri::AppHandle, root: String, path: String) -> Result<String, String> {
    let root = guard::checked_root(&root)?;
    let (_, full) = resolve_file(&root, &path)?;
    check_servable(&full)?;
    let shown = normalize_git_path(&full);
    app.asset_protocol_scope()
        .allow_file(&shown)
        .map_err(|e| format!("The file couldn't be made viewable: {e}"))?;
    Ok(shown.to_string_lossy().into_owned())
}

/// Only pictures, PDFs, audio and video go through the asset protocol, and only when the file's
/// first bytes really are that kind of file: the protocol guesses the type from the bytes, so a
/// `.pdf` that starts with `<html` would otherwise load as a web page.
pub fn check_servable(full: &Path) -> Result<(), String> {
    let ext = full
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if guard::served_kind(&ext).is_none() {
        return Err("The hub only streams pictures, PDFs, audio and video.".into());
    }
    let mut head = [0u8; 1024];
    let n = File::open(full)
        .and_then(|mut f| f.read(&mut head))
        .map_err(|e| format!("The file can't be read: {e}"))?;
    if !guard::sniff_ok(&ext, &head[..n]) {
        return Err(format!(
            "This .{ext} file doesn't look like a real {ext} file, so the hub won't show it."
        ));
    }
    Ok(())
}

/// Entries of a zip-like archive (zip, docx, pptx, xlsx, jar ...); other archive types say so.
#[tauri::command(async)]
pub fn file_archive_list(root: String, path: String) -> Result<docs::ArchiveListing, String> {
    let root = guard::checked_root(&root)?;
    let (_, full) = resolve_file(&root, &path)?;
    docs::list_archive(&full)
}

/// Best-effort plain text of a docx or pptx.
#[tauri::command(async)]
pub fn file_doc_text(root: String, path: String) -> Result<docs::DocText, String> {
    let root = guard::checked_root(&root)?;
    let (_, full) = resolve_file(&root, &path)?;
    docs::doc_text(&full)
}

/// Rows of one sheet of an xlsx (first sheet by default), capped.
#[tauri::command(async)]
pub fn file_sheet(
    root: String,
    path: String,
    sheet: Option<usize>,
) -> Result<docs::SheetData, String> {
    let root = guard::checked_root(&root)?;
    let (_, full) = resolve_file(&root, &path)?;
    docs::read_sheet(&full, sheet.unwrap_or(0))
}

/// A TOML file as JSON, for the data tree.
#[tauri::command(async)]
pub fn file_toml_json(root: String, path: String) -> Result<serde_json::Value, String> {
    let root = guard::checked_root(&root)?;
    let (_, full) = resolve_file(&root, &path)?;
    let slice = read_slice(&full, MAX_TEXT_BYTES)?;
    if slice.truncated {
        return Err("This TOML file is too large to show as a tree.".into());
    }
    let value: toml::Value =
        toml::from_str(&slice.text).map_err(|e| format!("Not valid TOML: {e}"))?;
    serde_json::to_value(value).map_err(|e| e.to_string())
}

/// Shows the file selected in Windows Explorer.
#[tauri::command(async)]
pub fn file_reveal(app: tauri::AppHandle, root: String, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let root = guard::checked_root(&root)?;
    let (_, full) = resolve_file(&root, &path)?;
    app.opener()
        .reveal_item_in_dir(normalize_git_path(&full))
        .map_err(|e| format!("Windows couldn't show the file: {e}"))
}
