//! Composer helpers (T-089): read-only listing of the user's Claude Code skills and commands
//! for the `/` menu, a capped file listing of a chat folder for the `@` picker, and saving an
//! attached file into the chat's folder so Claude Code can read it by path.
//!
//! Only `save_chat_attachment` writes, and only inside `<folder>/.hub-attachments/` (with a
//! `.gitignore` of `*` so the files never show up in the owner's repository).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::State;
use tauri::ipc::{InvokeBody, Request};

use super::ChatsState;

/// Most commands returned to the `/` menu.
const MAX_COMMANDS: usize = 400;
/// Most files returned to the `@` picker.
const MAX_FILES: usize = 4000;
/// Deepest folder level the `@` picker walks into.
const MAX_DEPTH: usize = 9;
/// Folders the `@` picker never walks into.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "dist",
    "build",
    "__pycache__",
    ".venv",
    "venv",
    ".next",
    ".hub-attachments",
    ".ssh",
    ".aws",
    ".gnupg",
];
/// Largest attachment saved (the frontend shrinks images before this).
const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;
/// Attachments older than this are removed the next time one is saved in that folder.
const ATTACHMENT_KEEP: Duration = Duration::from_secs(30 * 24 * 3600);
/// Folder inside a chat's folder that holds attachments.
pub const ATTACHMENT_DIR: &str = ".hub-attachments";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ComposerCommand {
    /// Without the leading slash; a sub folder of `commands/` is joined with `:`.
    pub name: String,
    /// "skill" or "command"
    pub kind: &'static str,
    /// "user" (`~/.claude`) or "project" (`<folder>/.claude`)
    pub scope: &'static str,
    pub description: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFile {
    /// Relative to the chat folder, with `/` separators.
    pub path: String,
    pub modified_ms: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFiles {
    pub files: Vec<ChatFile>,
    /// True when the folder held more files than the cap.
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAttachment {
    /// Relative to the chat folder, with `/` separators.
    pub path: String,
    pub bytes: usize,
}

// ---- skills and commands ---------------------------------------------------------------

/// Reads `key: value` pairs from a leading `---` block. A value written as `>` or `|` takes
/// the indented lines that follow.
fn frontmatter(text: &str) -> Vec<(String, String)> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return Vec::new();
    }
    let mut out: Vec<(String, String)> = Vec::new();
    let mut block_key: Option<String> = None;
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        if indented {
            let entry = block_key
                .as_ref()
                .and_then(|key| out.iter_mut().find(|(k, _)| k == key));
            if let Some(entry) = entry {
                if !entry.1.is_empty() {
                    entry.1.push(' ');
                }
                entry.1.push_str(line.trim());
            }
            continue;
        }
        block_key = None;
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim().to_string();
            let value = value.trim();
            if value == ">" || value == "|" || value == ">-" || value == "|-" {
                block_key = Some(key.clone());
                out.push((key, String::new()));
            } else {
                let value = value.trim_matches(|c| c == '"' || c == '\'');
                out.push((key, value.to_string()));
            }
        }
    }
    out
}

fn shorten(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= 110 {
        return text.to_string();
    }
    let cut: String = text.chars().take(109).collect();
    format!("{}…", cut.trim_end())
}

fn first_body_line(text: &str) -> String {
    let mut lines = text.lines().peekable();
    if lines.peek().map(|l| l.trim()) == Some("---") {
        lines.next();
        for line in lines.by_ref() {
            if line.trim() == "---" {
                break;
            }
        }
    }
    lines
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string()
}

fn scan_skills(dir: &Path, scope: &'static str, out: &mut Vec<ComposerCommand>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let file = path.join("SKILL.md");
        // A linked file could show the first line of any file on the disk in the menu.
        if is_link(&file) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let meta = frontmatter(&text);
        let get = |k: &str| {
            meta.iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        };
        let folder_name = entry.file_name().to_string_lossy().into_owned();
        let name = get("name").filter(|n| !n.is_empty()).unwrap_or(folder_name);
        out.push(ComposerCommand {
            name,
            kind: "skill",
            scope,
            description: shorten(&get("description").unwrap_or_default()),
        });
    }
}

fn scan_commands_dir(root: &Path, dir: &Path, scope: &'static str, out: &mut Vec<ComposerCommand>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() || is_link(&path) {
            continue;
        }
        if kind.is_dir() {
            scan_commands_dir(root, &path, scope, out);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let name = rel
            .with_extension("")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(":");
        let text = fs::read_to_string(&path).unwrap_or_default();
        let meta = frontmatter(&text);
        let description = meta
            .iter()
            .find(|(k, _)| k == "description")
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| first_body_line(&text));
        out.push(ComposerCommand {
            name,
            kind: "command",
            scope,
            description: shorten(&description),
        });
    }
}

/// Skills and commands of the plugins listed in `<claude>/plugins/installed_plugins.json`, named
/// `plugin:name` the way Claude Code calls them. A plugin folder that is a link is skipped.
fn scan_plugins(claude: &Path, out: &mut Vec<ComposerCommand>) {
    let Ok(text) = fs::read_to_string(claude.join("plugins").join("installed_plugins.json")) else {
        return;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let Some(plugins) = json.get("plugins").and_then(|p| p.as_object()) else {
        return;
    };
    for (key, installs) in plugins {
        let plugin = key.split('@').next().unwrap_or(key);
        let Some(path) = installs
            .as_array()
            .and_then(|a| a.first())
            .and_then(|i| i.get("installPath"))
            .and_then(|p| p.as_str())
        else {
            continue;
        };
        let root = Path::new(path);
        // Only folders under `<claude>/plugins` (never a link), as the plugin manager wrote them.
        if !root.starts_with(claude.join("plugins")) || is_link(root) {
            continue;
        }
        let mut found = Vec::new();
        scan_skills(&root.join("skills"), "user", &mut found);
        scan_commands_dir(
            &root.join("commands"),
            &root.join("commands"),
            "user",
            &mut found,
        );
        for mut c in found {
            c.name = format!("{plugin}:{}", c.name);
            out.push(c);
        }
    }
}

/// Skills and commands the owner has in `<home>/.claude` and in the chat folder's `.claude`.
/// A project entry replaces a user one of the same name. Sorted by name.
pub fn scan_commands(home: &Path, folder: Option<&Path>) -> Vec<ComposerCommand> {
    let mut found: Vec<ComposerCommand> = Vec::new();
    let user = home.join(".claude");
    scan_skills(&user.join("skills"), "user", &mut found);
    scan_commands_dir(
        &user.join("commands"),
        &user.join("commands"),
        "user",
        &mut found,
    );
    scan_plugins(&user, &mut found);
    if let Some(folder) = folder {
        let project = folder.join(".claude");
        // The home folder's own `.claude` is the user scope, not a project.
        if project != user {
            let mut proj = Vec::new();
            scan_skills(&project.join("skills"), "project", &mut proj);
            scan_commands_dir(
                &project.join("commands"),
                &project.join("commands"),
                "project",
                &mut proj,
            );
            found.retain(|c| !proj.iter().any(|p| p.name == c.name));
            found.extend(proj);
        }
    }
    found.sort_by_key(|a| a.name.to_lowercase());
    found.dedup_by(|a, b| a.name == b.name && a.kind == b.kind && a.scope == b.scope);
    found.truncate(MAX_COMMANDS);
    found
}

/// True for a link, a junction or any other reparse point: places that can lead out of a folder.
pub fn is_link(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    // Rust counts both symbolic links and junctions as links on Windows. Other reparse points (OneDrive
    // placeholders, compressed files) are ordinary files and stay usable.
    meta.file_type().is_symlink()
}

/// The folder a composer command may work in, from what the page sent. The page is trusted
/// no further than this: a full local drive path (no network path, no `..`), a real folder,
/// not a drive root and not a Windows system folder.
pub fn validate_folder(folder: &str) -> Result<PathBuf, String> {
    let text = folder.trim();
    let bad = || "This isn't a folder the hub may use.".to_string();
    if text.starts_with("\\\\") || text.starts_with("//") {
        return Err("Network folders aren't used here.".into());
    }
    let b = text.as_bytes();
    let drive = b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/');
    if !drive || text.split(['/', '\\']).any(|c| c == "..") {
        return Err(bad());
    }
    let canon = fs::canonicalize(text)
        .map_err(|_| "This chat's folder isn't there any more.".to_string())?;
    if !canon.is_dir() {
        return Err("This chat's folder isn't there any more.".into());
    }
    let shown = canon.to_string_lossy().to_lowercase();
    if shown.starts_with("\\\\?\\unc\\") {
        return Err("Network folders aren't used here.".into());
    }
    // A drive root, or a Windows system folder, is never a chat's working folder.
    let plain = shown.trim_start_matches("\\\\?\\").to_string();
    let depth = plain.split('\\').filter(|c| !c.is_empty()).count();
    let system = [
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
    ];
    let first = plain.split('\\').nth(1).unwrap_or("");
    if depth <= 1 || system.contains(&first) {
        return Err(bad());
    }
    Ok(canon)
}

/// Skills and commands for the `/` menu (read-only).
#[tauri::command(async)]
pub fn list_composer_commands(
    chats: State<'_, ChatsState>,
    folder: Option<String>,
) -> Vec<ComposerCommand> {
    let folder = folder.and_then(|f| validate_folder(&f).ok());
    scan_commands(&chats.roots.home, folder.as_deref())
}

// ---- files for @ -----------------------------------------------------------------------

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<ChatFile>, truncated: &mut bool) {
    if *truncated || depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        // Links are skipped: they could lead out of the folder.
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            walk(root, &path, depth + 1, out, truncated);
            if *truncated {
                return;
            }
        } else if kind.is_file() {
            if out.len() >= MAX_FILES {
                *truncated = true;
                return;
            }
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            // Picking a file here sends its contents to the model: secrets are never offered.
            let rel_text = rel.to_string_lossy().replace('\\', "/");
            if crate::files::guard::is_secret_path(&rel_text) {
                continue;
            }
            let modified_ms = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            out.push(ChatFile {
                path: rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/"),
                modified_ms,
            });
        }
    }
}

/// Files of a folder for the `@` picker, newest first, capped.
pub fn scan_files(folder: &Path) -> ChatFiles {
    let mut files = Vec::new();
    let mut truncated = false;
    walk(folder, folder, 0, &mut files, &mut truncated);
    files.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms).then(a.path.cmp(&b.path)));
    ChatFiles { files, truncated }
}

/// Files in a chat's folder for the `@` picker (read-only).
#[tauri::command(async)]
pub fn list_chat_files(folder: String) -> Result<ChatFiles, String> {
    let folder = validate_folder(&folder)?;
    Ok(scan_files(&folder))
}

// ---- attachments -----------------------------------------------------------------------

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A file name that is safe inside the attachments folder. Letters and digits of any script are kept
/// (a Cyrillic or accented name stays readable); everything else, spaces and path characters
/// included, becomes `_`.
fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('.').to_string();
    let cleaned: String = cleaned
        .chars()
        .rev()
        .take(80)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if cleaned.is_empty() {
        "attachment".into()
    } else {
        cleaned
    }
}

/// The line the page puts above the file list it adds under a message (`withAttachments` in
/// `src/components/composer/attachedText.ts`). Keep the two in step.
const ATTACHED_LIST_HEADER: &str =
    "Attached files (saved in this chat's folder, open them with your file tools):";

/// The message without the file list the hub added under it, for a chat's title: the list is
/// instructions for the agent, not something the owner wrote.
pub fn strip_attachment_list(text: &str) -> &str {
    match text.find(&format!(
        "

{ATTACHED_LIST_HEADER}
"
    )) {
        Some(at) => &text[..at],
        None => text,
    }
}

/// A name the hub wrote: a 13 digit time stamp, a dash, then the rest. Nothing else in the
/// folder is ever pruned.
fn is_hub_name(name: &str) -> bool {
    match name.split_once('-') {
        Some((stamp, rest)) => {
            stamp.len() == 13 && stamp.bytes().all(|b| b.is_ascii_digit()) && !rest.is_empty()
        }
        None => false,
    }
}

fn prune_old(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || !is_hub_name(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let old = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age > ATTACHMENT_KEEP);
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Writes `data` as `<folder>/.hub-attachments/<stamp>-<name>` and returns the relative path.
pub fn save_attachment(folder: &Path, name: &str, data: &[u8]) -> Result<SavedAttachment, String> {
    let folder = validate_folder(&folder.to_string_lossy())?;
    let folder = folder.as_path();
    if data.is_empty() {
        return Err("This file is empty.".into());
    }
    if data.len() > MAX_ATTACHMENT_BYTES {
        return Err("This file is larger than 25 MB.".into());
    }
    let dir = folder.join(ATTACHMENT_DIR);
    // A linked attachments folder (a repository can carry one) would send the file, and the
    // clean-up, somewhere else.
    if is_link(&dir) {
        return Err("The attachments folder is a link, so the hub won't use it.".into());
    }
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create the attachments folder: {e}"))?;
    if is_link(&dir) {
        return Err("The attachments folder is a link, so the hub won't use it.".into());
    }
    // `create_new` never follows a link someone left at that name.
    if let Ok(mut f) = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(".gitignore"))
    {
        use std::io::Write;
        let _ = f.write_all(b"*\n");
    }
    prune_old(&dir);
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut file_name = format!("{stamp}-{}", safe_name(name));
    let mut n = 1;
    loop {
        // `create_new` fails if the name exists, so a file is never written over.
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(&file_name))
        {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(data)
                    .map_err(|e| format!("Couldn't save the file: {e}"))?;
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => {
                n += 1;
                file_name = format!("{stamp}-{n}-{}", safe_name(name));
            }
            Err(e) => return Err(format!("Couldn't save the file: {e}")),
        }
    }
    Ok(SavedAttachment {
        path: format!("{ATTACHMENT_DIR}/{file_name}"),
        bytes: data.len(),
    })
}

/// Removes one attachment the hub saved: the chip's remove button (T-089). The page is trusted no
/// further than `validate_folder` and the shape of a name the hub itself wrote, so this can only
/// ever delete a regular file `<folder>/.hub-attachments/<13 digit stamp>-<name>`: never a path
/// with separators or `..`, never a link, never a file the hub did not name.
pub fn delete_attachment(folder: &Path, rel_path: &str) -> Result<(), String> {
    let folder = validate_folder(&folder.to_string_lossy())?;
    let name = rel_path
        .strip_prefix(&format!("{ATTACHMENT_DIR}/"))
        .ok_or("That isn't an attachment the hub saved.")?;
    if name.is_empty() || name.contains(['/', '\\', ':']) || name == ".." || !is_hub_name(name) {
        return Err("That isn't an attachment the hub saved.".into());
    }
    let dir = folder.join(ATTACHMENT_DIR);
    if is_link(&dir) {
        return Err("The attachments folder is a link, so the hub won't use it.".into());
    }
    let file = dir.join(name);
    let meta = match fs::symlink_metadata(&file) {
        Ok(m) => m,
        // Already gone: the chip is going away either way.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Couldn't remove the file: {e}")),
    };
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("That isn't an attachment the hub saved.".into());
    }
    fs::remove_file(&file).map_err(|e| format!("Couldn't remove the file: {e}"))
}

/// Removes an attached file that was saved in the chat's folder. `folder` and `path` are the values
/// `save_chat_attachment` returned.
#[tauri::command(async)]
pub fn delete_chat_attachment(folder: String, path: String) -> Result<(), String> {
    delete_attachment(Path::new(&folder), &path)
}

/// Saves an attached file into the chat's folder. The body is the raw file; the folder and
/// the file name come in the `x-folder` and `x-name` headers, percent-encoded.
#[tauri::command(async)]
pub fn save_chat_attachment(request: Request<'_>) -> Result<SavedAttachment, String> {
    let InvokeBody::Raw(data) = request.body() else {
        return Err("No file data was sent.".into());
    };
    let header = |key: &str| {
        request
            .headers()
            .get(key)
            .and_then(|v| v.to_str().ok())
            .map(percent_decode)
            .unwrap_or_default()
    };
    let folder = header("x-folder");
    if folder.is_empty() {
        return Err("This chat has no folder to keep the file in.".into());
    }
    save_attachment(Path::new(&folder), &header("x-name"), data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn reads_skills_and_commands_and_projects_win() {
        let home = tempfile::TempDir::new().unwrap();
        let proj = tempfile::TempDir::new().unwrap();
        write(
            &home.path().join(".claude/skills/review/SKILL.md"),
            "---\nname: review\ndescription: Review the current diff\n---\nBody",
        );
        write(
            &home.path().join(".claude/skills/folded/SKILL.md"),
            "---\nname: folded\ndescription: >\n  First part\n  second part\n---\n",
        );
        write(
            &home.path().join(".claude/commands/ship/release.md"),
            "# Cut a release\nSteps",
        );
        write(
            &proj.path().join(".claude/commands/deploy.md"),
            "---\ndescription: Deploy to staging\n---\nrun",
        );
        write(
            &proj.path().join(".claude/skills/review/SKILL.md"),
            "---\nname: review\ndescription: Project review\n---\n",
        );
        let list = scan_commands(home.path(), Some(proj.path()));
        let names: Vec<_> = list.iter().map(|c| (c.name.as_str(), c.scope)).collect();
        assert_eq!(
            names,
            vec![
                ("deploy", "project"),
                ("folded", "user"),
                ("review", "project"),
                ("ship:release", "user"),
            ]
        );
        assert_eq!(list[1].description, "First part second part");
        assert_eq!(list[3].description, "Cut a release");
        assert_eq!(list[0].kind, "command");
    }

    #[test]
    fn file_listing_skips_junk_and_caps() {
        let dir = tempfile::TempDir::new().unwrap();
        write(&dir.path().join("src/a.ts"), "a");
        write(&dir.path().join("node_modules/x/index.js"), "x");
        write(&dir.path().join(".git/config"), "x");
        write(&dir.path().join("target/debug/y"), "x");
        write(&dir.path().join("README.md"), "r");
        let found = scan_files(dir.path());
        let mut paths: Vec<_> = found.files.iter().map(|f| f.path.clone()).collect();
        paths.sort();
        assert_eq!(paths, vec!["README.md", "src/a.ts"]);
        assert!(!found.truncated);
    }

    #[test]
    fn attachments_stay_inside_the_hidden_folder_and_are_ignored_by_git() {
        let dir = tempfile::TempDir::new().unwrap();
        let saved = save_attachment(dir.path(), "..\\..\\evil name?.png", b"png").unwrap();
        assert!(saved.path.starts_with(".hub-attachments/"));
        assert!(!saved.path.contains(".."));
        assert!(dir.path().join(&saved.path).is_file());
        assert_eq!(
            fs::read_to_string(dir.path().join(".hub-attachments/.gitignore")).unwrap(),
            "*\n"
        );
        assert!(save_attachment(dir.path(), "a", b"").is_err());
        assert!(save_attachment(&dir.path().join("missing"), "a", b"x").is_err());
    }

    #[test]
    fn a_title_never_includes_the_attachment_list() {
        let sent = format!(
            "Read this

{ATTACHED_LIST_HEADER}
- .hub-attachments/1797199404538-a.txt"
        );
        assert_eq!(strip_attachment_list(&sent), "Read this");
        assert_eq!(strip_attachment_list("plain"), "plain");
    }

    #[test]
    fn names_and_headers_decode() {
        assert_eq!(
            percent_decode("C%3A%5CProjects%5Cinvoice-api"),
            "C:\\Projects\\invoice-api"
        );
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(safe_name("my file (1).png"), "my_file__1_.png");
    }

    #[test]
    fn names_keep_letters_of_any_script_but_never_path_characters() {
        assert_eq!(safe_name("документ.pdf"), "документ.pdf");
        assert_eq!(safe_name("résumé ünï.txt"), "résumé_ünï.txt");
        // A right-to-left override and path separators never survive.
        assert_eq!(safe_name("..\\..\\evil\u{202e}name"), "evil_name");
    }

    #[test]
    fn removing_a_chip_deletes_only_a_file_the_hub_saved() {
        let dir = tempfile::TempDir::new().unwrap();
        let saved = save_attachment(dir.path(), "note.txt", b"hello").unwrap();
        let outside = dir.path().join("keep.txt");
        fs::write(&outside, "mine").unwrap();
        // Shapes that are not a name the hub wrote are refused, and nothing is deleted.
        for bad in [
            "keep.txt",
            "../keep.txt",
            ".hub-attachments/../keep.txt",
            ".hub-attachments/..\\keep.txt",
            ".hub-attachments/.gitignore",
            ".hub-attachments/sub/1797199284885-x",
            ".hub-attachments/C:/1797199284885-x",
            ".hub-attachments/",
        ] {
            assert!(delete_attachment(dir.path(), bad).is_err(), "{bad}");
        }
        assert!(outside.is_file());
        assert!(dir.path().join(".hub-attachments/.gitignore").is_file());
        assert!(dir.path().join(&saved.path).is_file());
        // The saved file goes; asking again is not an error.
        delete_attachment(dir.path(), &saved.path).unwrap();
        assert!(!dir.path().join(&saved.path).exists());
        delete_attachment(dir.path(), &saved.path).unwrap();
        // A folder the hub may not use is refused.
        assert!(delete_attachment(&dir.path().join("missing"), &saved.path).is_err());
    }

    #[test]
    fn plugin_skills_and_commands_are_listed_as_plugin_colon_name() {
        let home = tempfile::TempDir::new().unwrap();
        let claude = home.path().join(".claude");
        let plug = claude.join("plugins").join("cache").join("m").join("tools");
        write(
            &plug.join("skills").join("deploy").join("SKILL.md"),
            "---\nname: deploy\ndescription: Ship it\n---\n",
        );
        write(
            &plug.join("commands").join("lint.md"),
            "---\ndescription: Lint\n---\nbody",
        );
        let json = format!(
            r#"{{"version":2,"plugins":{{"tools@m":[{{"installPath":{}}}]}}}}"#,
            serde_json::to_string(&plug.to_string_lossy()).unwrap()
        );
        write(
            &claude.join("plugins").join("installed_plugins.json"),
            &json,
        );
        let names: Vec<String> = scan_commands(home.path(), None)
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert!(names.contains(&"tools:deploy".to_string()), "{names:?}");
        assert!(names.contains(&"tools:lint".to_string()), "{names:?}");
    }

    // ---- review fixes (T-089) ----

    #[test]
    fn secret_files_are_never_offered_by_the_at_picker() {
        let dir = tempfile::TempDir::new().unwrap();
        for (p, offered) in [
            ("src/a.ts", true),
            (".env", false),
            (".env.local", false),
            ("config/server.pem", false),
            ("keys/id_rsa", false),
            ("credentials.json", false),
            (".aws/credentials", false),
            (".ssh/config", false),
            (".env.example", true),
        ] {
            write(&dir.path().join(p), "x");
            let found = scan_files(dir.path());
            let listed = found.files.iter().any(|f| f.path == p);
            assert_eq!(listed, offered, "{p}");
        }
    }

    #[test]
    fn only_hub_named_files_are_ever_pruned() {
        assert!(is_hub_name("1767225600000-photo.png"));
        assert!(is_hub_name("1767225600000-2-photo.png"));
        assert!(!is_hub_name("notes.md"));
        assert!(!is_hub_name(".gitignore"));
        assert!(!is_hub_name("12345-photo.png"));
        assert!(!is_hub_name("1767225600000"));
        let dir = tempfile::TempDir::new().unwrap();
        let att = dir.path().join(ATTACHMENT_DIR);
        write(&att.join("notes.md"), "mine");
        write(&att.join("1000000000000-old.png"), "old");
        let ancient = SystemTime::now() - Duration::from_secs(60 * 24 * 3600);
        for f in ["notes.md", "1000000000000-old.png"] {
            fs::File::options()
                .write(true)
                .open(att.join(f))
                .unwrap()
                .set_modified(ancient)
                .unwrap();
        }
        prune_old(&att);
        assert!(att.join("notes.md").exists());
        assert!(!att.join("1000000000000-old.png").exists());
    }

    #[test]
    fn network_relative_and_system_folders_are_refused() {
        for f in [
            "\\\\server\\share\\proj",
            "//server/share/proj",
            "relative/dir",
            "C:\\",
            "C:\\Windows",
            "C:\\Program Files",
            "C:\\Users\\x\\..\\..",
            "",
        ] {
            assert!(validate_folder(f).is_err(), "{f}");
        }
        let dir = tempfile::TempDir::new().unwrap();
        assert!(validate_folder(&dir.path().to_string_lossy()).is_ok());
        assert!(validate_folder(&dir.path().join("missing").to_string_lossy()).is_err());
    }

    #[test]
    fn a_linked_attachments_folder_is_refused() {
        let dir = tempfile::TempDir::new().unwrap();
        let elsewhere = tempfile::TempDir::new().unwrap();
        let link = dir.path().join(ATTACHMENT_DIR);
        #[cfg(windows)]
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(elsewhere.path())
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink(elsewhere.path(), &link).is_ok();
        if made {
            assert!(save_attachment(dir.path(), "a.png", b"x").is_err());
            assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn two_saves_with_one_name_never_overwrite_and_the_limit_holds() {
        let dir = tempfile::TempDir::new().unwrap();
        let a = save_attachment(dir.path(), "a.png", b"one").unwrap();
        let b = save_attachment(dir.path(), "a.png", b"two").unwrap();
        assert_ne!(a.path, b.path);
        assert_eq!(fs::read(dir.path().join(&a.path)).unwrap(), b"one");
        let big = vec![0u8; MAX_ATTACHMENT_BYTES + 1];
        assert!(save_attachment(dir.path(), "big.bin", &big).is_err());
    }

    #[test]
    fn a_linked_command_file_is_not_listed() {
        let home = tempfile::TempDir::new().unwrap();
        let secret = tempfile::TempDir::new().unwrap();
        write(&secret.path().join("target.md"), "API_KEY=abc");
        let cmds = home.path().join(".claude/commands");
        fs::create_dir_all(&cmds).unwrap();
        #[cfg(windows)]
        let made =
            std::os::windows::fs::symlink_file(secret.path().join("target.md"), cmds.join("x.md"))
                .is_ok();
        #[cfg(not(windows))]
        let made =
            std::os::unix::fs::symlink(secret.path().join("target.md"), cmds.join("x.md")).is_ok();
        if made {
            let list = scan_commands(home.path(), None);
            assert!(list.iter().all(|c| !c.description.contains("API_KEY")));
        }
    }
}
