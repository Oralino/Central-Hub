//! Browser tools for Antigravity chats (T-067). The `agy` CLI has no per-process MCP flag;
//! it reads `<folder>/.agents/mcp_config.json` (what job workers use too), never the owner's
//! global config. So while a chat's reply runs, the hub adds the `hub-browser` server to that
//! file and takes it out again afterwards: an existing file is kept and restored byte for
//! byte, a new one is deleted. A `guard` per run is refcounted per folder (two replies in one
//! folder share one entry). The file holds the run's token, so leftovers from a crash are
//! restored at the next launch (`recover`, called by `run_dir`), from a list kept in the run's
//! own folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const SERVER: &str = "hub-browser";
/// The list of config files a run has touched, in that run's folder.
pub(crate) const LEFTOVERS: &str = "browser-agy-leftovers.json";

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    /// The config file the hub touched.
    path: PathBuf,
    /// Its text before the hub touched it; None when the hub created it.
    original: Option<String>,
    /// Whether the hub also created the `.agents` folder.
    made_dir: bool,
    /// Runs in this folder still going (not saved).
    #[serde(skip)]
    count: usize,
}

struct Registry {
    /// Where the leftovers list lives; None until `init`.
    list: Option<PathBuf>,
    by_folder: HashMap<PathBuf, Entry>,
}

static REG: LazyLock<Mutex<Registry>> = LazyLock::new(|| {
    Mutex::new(Registry {
        list: None,
        by_folder: HashMap::new(),
    })
});

fn reg() -> std::sync::MutexGuard<'static, Registry> {
    REG.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps the list of touched files in `dir`, this run's own folder. Called once at launch.
pub fn init(dir: &Path) {
    reg().list = Some(dir.join(LEFTOVERS));
}

/// Restores what an earlier run left behind, from the list in its folder `dir`, and deletes the
/// list. Only for a run that is gone (`run_dir` checks): a running one still uses those files.
pub(crate) fn recover(dir: &Path) {
    let list = dir.join(LEFTOVERS);
    if let Ok(bytes) = std::fs::read(&list)
        && let Ok(old) = serde_json::from_slice::<Vec<Entry>>(&bytes)
    {
        old.iter().for_each(restore);
    }
    let _ = std::fs::remove_file(&list);
}

fn persist(r: &Registry) {
    let Some(list) = &r.list else { return };
    let entries: Vec<&Entry> = r.by_folder.values().collect();
    if entries.is_empty() {
        let _ = std::fs::remove_file(list);
    } else if let Ok(bytes) = serde_json::to_vec(&entries) {
        let _ = std::fs::write(list, bytes);
    }
}

fn restore(e: &Entry) {
    match &e.original {
        Some(text) => {
            let _ = std::fs::write(&e.path, text);
        }
        None => {
            let _ = std::fs::remove_file(&e.path);
            if e.made_dir
                && let Some(dir) = e.path.parent()
            {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }
}

/// While alive, `folder`'s Antigravity config offers the browser tools. Held by the chat run's
/// line parser, so it ends with the run.
pub struct Guard {
    folder: PathBuf,
}

/// Adds the browser server to `folder`'s workspace config for one run. None (and nothing
/// touched) when the owner hasn't opened the browser panel this session (their opt-in), the
/// server isn't up, the folder isn't a directory, or an existing config can't be read as JSON.
pub fn guard(folder: &Path) -> Option<Guard> {
    if !super::OPENED.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let (url, token) = super::mcp::endpoint()?;
    if !folder.is_dir() {
        return None;
    }
    let mut r = reg();
    if let Some(e) = r.by_folder.get_mut(folder) {
        e.count += 1;
        return Some(Guard {
            folder: folder.to_path_buf(),
        });
    }
    let dir = folder.join(".agents");
    let path = dir.join("mcp_config.json");
    let original = match std::fs::read_to_string(&path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return None,
    };
    let mut doc: Value = match &original {
        Some(t) => serde_json::from_str(t).ok()?,
        None => json!({}),
    };
    let servers = doc.as_object_mut()?;
    let servers = servers
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()?;
    servers.insert(
        SERVER.into(),
        json!({ "url": url, "headers": { "Authorization": format!("Bearer {token}") } }),
    );
    let made_dir = !dir.exists();
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, serde_json::to_vec_pretty(&doc).ok()?).ok()?;
    r.by_folder.insert(
        folder.to_path_buf(),
        Entry {
            path,
            original,
            made_dir,
            count: 1,
        },
    );
    persist(&r);
    Some(Guard {
        folder: folder.to_path_buf(),
    })
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut r = reg();
        let Some(e) = r.by_folder.get_mut(&self.folder) else {
            return;
        };
        e.count -= 1;
        if e.count == 0
            && let Some(e) = r.by_folder.remove(&self.folder)
        {
            restore(&e);
            persist(&r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_deletes_a_file_the_hub_made_and_keeps_the_owners() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join(".agents");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mcp_config.json");
        std::fs::write(&path, "{\"mcpServers\":{\"x\":{}}} ").unwrap();
        restore(&Entry {
            path: path.clone(),
            original: Some("{\"mcpServers\":{}}".into()),
            made_dir: false,
            count: 0,
        });
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"mcpServers\":{}}"
        );
        restore(&Entry {
            path: path.clone(),
            original: None,
            made_dir: true,
            count: 0,
        });
        assert!(!path.exists() && !dir.exists());
    }

    #[test]
    fn a_guard_adds_the_server_and_the_last_drop_puts_the_file_back() {
        super::super::mcp::set_test_endpoint();
        // Without the owner's opt-in (a browser panel opened) nothing is written.
        let t0 = tempfile::tempdir().unwrap();
        assert!(guard(t0.path()).is_none());
        assert!(!t0.path().join(".agents").exists());
        super::super::OPENED.store(true, std::sync::atomic::Ordering::Relaxed);
        let t = tempfile::tempdir().unwrap();
        // No config yet: made for the run, gone after, `.agents` too.
        let g1 = guard(t.path()).unwrap();
        let g2 = guard(t.path()).unwrap();
        let path = t.path().join(".agents").join("mcp_config.json");
        let doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            doc["mcpServers"][SERVER]["headers"]["Authorization"],
            "Bearer tok"
        );
        drop(g1);
        assert!(path.exists(), "the second run still needs it");
        drop(g2);
        assert!(!t.path().join(".agents").exists());
        // An owner's config is merged, then restored exactly.
        std::fs::create_dir_all(t.path().join(".agents")).unwrap();
        let mine = "{ \"mcpServers\": { \"x\": { \"url\": \"u\" } } }";
        std::fs::write(&path, mine).unwrap();
        let g = guard(t.path()).unwrap();
        let doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(doc["mcpServers"]["x"].is_object() && doc["mcpServers"][SERVER].is_object());
        drop(g);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mine);
        // A config that isn't JSON is left alone.
        std::fs::write(&path, "not json").unwrap();
        assert!(guard(t.path()).is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not json");
    }
}
