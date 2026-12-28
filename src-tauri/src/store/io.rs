//! Atomic JSON persistence and corrupt-file recovery for `<app data>` store files.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use serde::de::DeserializeOwned;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Writes a file and flushes it to disk.
pub fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Writes `bytes` to a sibling temp file, syncs to disk and renames it over `path`, so nobody
/// reads half a file. The rename is tried twice: a virus scanner or indexer can hold a file for
/// a moment on Windows. Called by `write_atomic_verified` and `extensions::writer`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("Invalid store file path.")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}.", dir.display()))?;
    let name = path
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{name}.hub-tmp-{}-{seq}", std::process::id()));

    write_synced(&tmp, bytes).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't write {}: {e}.", path.display())
    })?;
    std::fs::rename(&tmp, path)
        .or_else(|_| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            std::fs::rename(&tmp, path)
        })
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("Couldn't replace {}: {e}.", path.display())
        })
}

/// `write_atomic`, then reads `path` back to check the exact bytes landed on disk.
pub fn write_atomic_verified(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let blocked = UNREADABLE.lock().unwrap_or_else(|e| e.into_inner());
    if blocked.contains(path) {
        return Err(format!(
            "{} couldn't be read when the app started, so changes aren't saved. Restart the app.",
            path.display()
        ));
    }
    drop(blocked);
    write_atomic(path, bytes)?;
    let read_back = std::fs::read(path)
        .map_err(|e| format!("Couldn't verify {} after writing: {e}.", path.display()))?;
    if read_back != bytes {
        return Err(format!(
            "Verification failed for {}: contents on disk did not match written bytes.",
            path.display()
        ));
    }
    Ok(())
}

/// Moves a corrupt store file aside as `<name>.<unix ms>.bad` so it is preserved for
/// inspection without blocking startup or later saves. Called by `load_json_or_recover`.
/// The timestamp (plus a counter on a clash) keeps every earlier `.bad` copy instead of
/// overwriting it.
pub fn quarantine_corrupt(path: &Path) {
    let Some(bad_path) = next_bad_path(path) else {
        return;
    };
    let _ = std::fs::rename(path, bad_path);
    prune_bad_copies(path);
}

/// Keeps a `.bad` copy of a file that stays in place, before a save replaces it; a missing file
/// needs none. Read and written anew, so pruning sees it as the newest. Called by
/// `settings_file::persist`.
pub fn copy_aside(path: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Couldn't keep a copy of {}: {e}.", path.display());
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(failed(e)),
    };
    let bad_path = next_bad_path(path).ok_or("Couldn't name a copy of the store file.")?;
    write_synced(&bad_path, &bytes).map_err(failed)?;
    prune_bad_copies(path);
    Ok(())
}

/// The first free `<name>.<unix ms>.bad` next to `path`. Called by `quarantine_corrupt` and
/// `copy_aside`.
fn next_bad_path(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    for n in 0..100u32 {
        let mut bad_name = name.to_os_string();
        if n == 0 {
            bad_name.push(format!(".{stamp}.bad"));
        } else {
            bad_name.push(format!(".{stamp}-{n}.bad"));
        }
        let bad_path = path.with_file_name(bad_name);
        if !bad_path.exists() {
            return Some(bad_path);
        }
    }
    None
}

/// How many quarantined copies of one store file are kept.
const MAX_BAD_COPIES: usize = 5;

/// Deletes all but the newest `MAX_BAD_COPIES` `<name>.<stamp>.bad` files next to `path`,
/// so repeated corruption can't fill the data folder. Called by `quarantine_corrupt` and
/// `copy_aside`.
fn prune_bad_copies(path: &Path) {
    let Some(name) = path.file_name() else { return };
    let Some(dir) = path.parent() else { return };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let prefix = format!("{}.", name.to_string_lossy());
    let mut copies: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with(&prefix) && n.ends_with(".bad")
        })
        .map(|e| {
            let modified = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (modified, e.path())
        })
        .collect();
    if copies.len() <= MAX_BAD_COPIES {
        return;
    }
    copies.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, old) in copies.into_iter().skip(MAX_BAD_COPIES) {
        let _ = std::fs::remove_file(old);
    }
}

/// Loads and validates a JSON file. `Ok(None)` when the file does not exist or is
/// corrupt (quarantined to `*.bad`). `Err` when it exists but can't be read even after a
/// few retries (antivirus or another process holding it): the caller must then not save
/// over it, or the owner's rosters and limits would be replaced by defaults.
pub fn load_json_or_recover<T, F>(path: &Path, validate: F) -> Result<Option<T>, String>
where
    T: DeserializeOwned,
    F: FnOnce(&T) -> Result<(), String>,
{
    let mut attempt = 0;
    let bytes = loop {
        match std::fs::read(path) {
            Ok(b) => break b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if attempt >= 4 => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                return Err(format!("{name} couldn't be read ({e})"));
            }
            Err(_) => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    };
    let parsed: T = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => return set_aside(path),
    };
    if validate(&parsed).is_err() {
        return set_aside(path);
    }
    Ok(Some(parsed))
}

/// Quarantines a corrupt file; an error when it can't be moved, so no save overwrites it.
fn set_aside<T>(path: &Path) -> Result<Option<T>, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    eprintln!("central-hub: {name} is corrupt; kept as .bad");
    quarantine_corrupt(path);
    if path.exists() {
        return Err(format!("{name} is corrupt and couldn't be set aside"));
    }
    Ok(None)
}

/// Files `load_or_default` found but couldn't read: `write_atomic_verified` refuses them, so what
/// they hold is never replaced by what was made from an empty start.
static UNREADABLE: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// `load_json_or_recover` for a file the hub can start without. One that exists but can't be read
/// gives the default too, and saves to it are refused until the app restarts.
pub fn load_or_default<T: DeserializeOwned + Default>(path: &Path) -> T {
    load_json_or_recover(path, |_: &T| Ok(()))
        .unwrap_or_else(|e| {
            eprintln!("central-hub: {e}; saves to it are off until the app restarts");
            let mut blocked = UNREADABLE.lock().unwrap_or_else(|e| e.into_inner());
            blocked.insert(path.to_path_buf());
            None
        })
        .unwrap_or_default()
}

/// One of the hub's own JSON files. A file that exists but couldn't be read when the app started
/// is never saved over, so a moment's lock can't replace the saved records with an empty list
/// (T-177). Used by the chat stores: archives, backends, threads and worktrees.
pub struct JsonFile {
    path: PathBuf,
    blocked: Option<String>,
}

impl JsonFile {
    /// Opens the file with what it holds; a missing or corrupt one gives the default.
    pub fn open<T: DeserializeOwned + Default>(path: PathBuf) -> (Self, T) {
        let (value, blocked) = match load_json_or_recover(&path, |_: &T| Ok(())) {
            Ok(v) => (v.unwrap_or_default(), None),
            Err(e) => {
                eprintln!("central-hub: {e}; saves to it are off until the app restarts");
                (T::default(), Some(e))
            }
        };
        (Self { path, blocked }, value)
    }

    /// Whether saves are refused.
    pub fn is_read_only(&self) -> bool {
        self.blocked.is_some()
    }

    pub fn save<T: Serialize>(&self, value: &T) -> Result<(), String> {
        if let Some(why) = &self.blocked {
            return Err(format!(
                "{why} when the app started, so changes aren't saved. Restart the app."
            ));
        }
        let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
        write_atomic_verified(&self.path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_could_not_be_read_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        // A folder in its place: it exists, but reading it fails, as with a locked file.
        let path = dir.path().join("locked.json");
        std::fs::create_dir(&path).unwrap();
        assert!(load_or_default::<Vec<String>>(&path).is_empty());
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, b"[\"kept\"]").unwrap();
        assert!(write_atomic_verified(&path, b"[]").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"[\"kept\"]");

        let other = dir.path().join("fine.json");
        assert!(load_or_default::<Vec<String>>(&other).is_empty());
        write_atomic_verified(&other, b"[]").unwrap();
    }
}
