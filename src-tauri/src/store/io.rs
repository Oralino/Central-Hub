//! Atomic JSON persistence and corrupt-file recovery for `<app data>` store files.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::DeserializeOwned;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Writes `bytes` to a sibling temp file, syncs to disk, renames over `path`,
/// and reads back `path` to verify the exact bytes landed on disk.
pub fn write_atomic_verified(path: &Path, bytes: &[u8]) -> Result<(), String> {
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
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Couldn't replace {}: {e}.", path.display())
    })?;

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

/// Moves a corrupt store file aside as `<name>.bad` so it is preserved for inspection
/// without blocking startup or subsequent saves.
pub fn quarantine_corrupt(path: &Path) {
    let Some(name) = path.file_name() else {
        return;
    };
    let mut bad_name = name.to_os_string();
    bad_name.push(".bad");
    let bad_path = path.with_file_name(bad_name);
    let _ = std::fs::rename(path, bad_path);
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
        Err(_) => {
            quarantine_corrupt(path);
            return Ok(None);
        }
    };
    if validate(&parsed).is_err() {
        quarantine_corrupt(path);
        return Ok(None);
    }
    Ok(Some(parsed))
}
