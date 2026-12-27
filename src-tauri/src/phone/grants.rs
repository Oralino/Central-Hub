//! What a phone may touch beyond plain commands (T-189): files only in folders Central already works
//! in, terminals only the phone opened itself, and pages only after a confirmation. Used by `server`
//! after `policy` said which of these a command needs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::passkey::sha256;

/// The known folders are read again after this long, or at once for a folder not among them, but
/// then at most every `MISS`.
const FRESH: Duration = Duration::from_secs(60);
const MISS: Duration = Duration::from_secs(3);
const MAX_TERMINALS: usize = 4;
const MAX_SERVED: usize = 500;

#[derive(Default)]
pub struct Grants {
    folders: Vec<PathBuf>,
    read_at: Option<Instant>,
    /// Terminals by phone, oldest first, by the id Central knows them under.
    terminals: HashMap<String, Vec<String>>,
    /// Pages each phone confirmed, by browser id.
    pages: HashSet<(String, String)>,
    /// Files a viewer asked for, which the phone may now load.
    served: Vec<String>,
}

/// Every folder in the answers of `list_chats` and `list_jobs`: projects, chats, repositories and
/// worktrees.
pub fn folders_in(answers: &[Value]) -> Vec<PathBuf> {
    fn walk(v: &Value, out: &mut HashSet<PathBuf>) {
        match v {
            Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            Value::Object(map) => {
                for (key, value) in map {
                    match value {
                        Value::String(s)
                            if matches!(
                                key.as_str(),
                                "folder" | "path" | "repoPath" | "worktreePath" | "projectFolder"
                            ) =>
                        {
                            let path = Path::new(s);
                            if path.is_absolute() {
                                out.insert(path.to_path_buf());
                            }
                        }
                        other => walk(other, out),
                    }
                }
            }
            _ => {}
        }
    }
    let mut found = HashSet::new();
    answers.iter().for_each(|a| walk(a, &mut found));
    found.into_iter().collect()
}

/// True when `folder` is one of `known` or inside it. The owner's home folder and anything above it
/// don't count, so one chat started there doesn't open every file on the PC.
fn inside(folder: &Path, known: &[PathBuf], home: Option<&Path>) -> bool {
    let key = |p: &Path| {
        PathBuf::from(
            std::fs::canonicalize(p)
                .unwrap_or_else(|_| p.to_path_buf())
                .to_string_lossy()
                .to_lowercase(),
        )
    };
    let (folder, home) = (key(folder), home.map(key));
    known
        .iter()
        .map(|k| key(k))
        .filter(|k| !home.as_ref().is_some_and(|h| h.starts_with(k)))
        .any(|k| folder.starts_with(&k))
}

impl Grants {
    /// Whether the phone may open files in `folder`. `read` lists the known folders.
    pub fn allows_folder(&mut self, folder: &str, read: &dyn Fn() -> Vec<PathBuf>) -> bool {
        let folder = Path::new(folder);
        if !folder.is_absolute() {
            return false;
        }
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
        let age = self.read_at.map(|t| t.elapsed());
        if age.is_none_or(|a| a > FRESH) {
            self.folders = read();
            self.read_at = Some(Instant::now());
        } else if inside(folder, &self.folders, home.as_deref()) {
            return true;
        } else if age.is_some_and(|a| a > MISS) {
            self.folders = read();
            self.read_at = Some(Instant::now());
        }
        inside(folder, &self.folders, home.as_deref())
    }

    /// The id Central uses for a phone's terminal: its own, so it can't meet one of the PC's.
    pub fn terminal_id(phone: &str, id: &str) -> String {
        let tag: String = sha256(phone.as_bytes())[..4]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        format!("phone-{tag}-{id}")
    }

    /// Notes a terminal the phone opened. Returns the oldest one when it has too many, to close.
    pub fn add_terminal(&mut self, phone: &str, id: String) -> Option<String> {
        let own = self.terminals.entry(phone.into()).or_default();
        if !own.contains(&id) {
            own.push(id);
        }
        (own.len() > MAX_TERMINALS).then(|| own.remove(0))
    }

    pub fn has_terminal(&self, phone: &str, id: &str) -> bool {
        self.terminals
            .get(phone)
            .is_some_and(|own| own.iter().any(|t| t == id))
    }

    /// The phone a terminal event is for, and the id that phone knows it by.
    pub fn terminal_owner(&self, id: &str) -> Option<(String, String)> {
        let (phone, _) = self
            .terminals
            .iter()
            .find(|(_, own)| own.iter().any(|t| t == id))?;
        let prefix = Self::terminal_id(phone, "");
        Some((phone.clone(), id.strip_prefix(&prefix)?.to_string()))
    }

    /// Forgets a phone and returns its terminals, to close.
    pub fn forget(&mut self, phone: &str) -> Vec<String> {
        self.pages.retain(|(p, _)| p != phone);
        self.terminals.remove(phone).unwrap_or_default()
    }

    pub fn close_terminal(&mut self, phone: &str, id: &str) {
        if let Some(own) = self.terminals.get_mut(phone) {
            own.retain(|t| t != id);
        }
    }

    pub fn phones_with_terminals(&self) -> Vec<String> {
        self.terminals.keys().cloned().collect()
    }

    pub fn has_page(&self, phone: &str, id: &str) -> bool {
        self.pages.contains(&(phone.into(), id.into()))
    }

    pub fn add_page(&mut self, phone: &str, id: &str) {
        self.pages.insert((phone.into(), id.into()));
    }

    pub fn serve(&mut self, path: String) {
        if !self.served.contains(&path) {
            self.served.push(path);
        }
        if self.served.len() > MAX_SERVED {
            self.served.remove(0);
        }
    }

    pub fn is_served(&self, path: &str) -> bool {
        self.served.iter().any(|p| p == path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_folders_central_works_in() {
        let chats = json!({ "folders": [{ "path": "C:\\a", "tools": [{ "chats": [{ "folder": "C:\\a\\w" }] }] }], "loose": [{ "folder": null }] });
        let jobs = json!([{ "repoPath": "D:\\b", "tasks": [{ "worktreePath": "D:\\t", "path": "src/x.ts" }] }]);
        let mut found = folders_in(&[chats, jobs]);
        found.sort();
        let want: Vec<PathBuf> = ["C:\\a", "C:\\a\\w", "D:\\b", "D:\\t"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(found, want);
    }

    #[test]
    fn only_known_folders_and_never_the_whole_home() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let project = home.join("project");
        let other = home.join("private");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let known = vec![project.clone(), home.clone(), dir.path().to_path_buf()];
        let ok = |p: &Path| inside(p, &known, Some(&home));
        assert!(ok(&project) && ok(&project.join("src")));
        assert!(!ok(&other) && !ok(&home) && !ok(dir.path()));
        assert!(
            !ok(&project.join("..").join("private")),
            "no way around with .."
        );
        assert!(
            !ok(&home.join("project-2")),
            "a name that only starts the same"
        );
    }

    #[test]
    fn terminals_belong_to_the_phone_that_opened_them() {
        let mut g = Grants::default();
        let id = Grants::terminal_id("p1", "a1");
        assert!(g.add_terminal("p1", id.clone()).is_none());
        assert!(g.has_terminal("p1", &id) && !g.has_terminal("p2", &id));
        assert_eq!(g.terminal_owner(&id), Some(("p1".into(), "a1".into())));
        assert_eq!(g.terminal_owner("a1"), None, "the PC's own terminal");
        for n in 2..=4 {
            assert!(
                g.add_terminal("p1", Grants::terminal_id("p1", &format!("a{n}")))
                    .is_none()
            );
        }
        assert_eq!(
            g.add_terminal("p1", Grants::terminal_id("p1", "a5")),
            Some(id)
        );
        assert_eq!(g.forget("p1").len(), 4);
        assert!(g.phones_with_terminals().is_empty());
    }
}
