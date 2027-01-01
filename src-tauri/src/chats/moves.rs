//! Which folder each chat works in, when that isn't the one it started in (T-228). A folder can
//! be on one branch only, so changing the branch of one chat means moving that chat to the
//! branch's own folder (`worktrees::folder_for_branch`, `new_branch`) and leaving every other
//! folder alone. The CLIs keep a chat under the folder it began in; this map is laid over what
//! they report (`ChatsState::apply_moves`), so runs, the sidebar, the changes panel and the
//! branch button all follow the move. Resuming from another folder of the same repo was probed
//! with Claude Code; Codex and Antigravity are told the folder with every reply.
//!
//! The owner moves a chat from the branch menu; the chat's own agent with the `hub_use_branch`
//! tool (`use_branch`, served by `subagents::server`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};

use super::ChatsState;
use super::branches::{branch_exists, dirty_status, same_path_key};
use super::model::Tool;
use super::runs::ChatRuns;
use super::worktrees::{self, BranchFolder};
use crate::extensions::suggest::Caller;
use crate::store::io::JsonFile;

/// Chat key (`archives::archive_key`) to folder, kept in `<app data>/chat-folders.json`.
pub struct Moves {
    file: JsonFile,
    map: Mutex<HashMap<String, String>>,
    /// Folders a running reply said it is done with, by run id: removed when it ends. Not saved,
    /// so a folder stays when Central closes first.
    leaving: Mutex<HashMap<String, Vec<String>>>,
}

impl Moves {
    /// Loads the file; a missing or corrupt one starts empty (see `JsonFile`).
    pub fn load(data_dir: &Path) -> Self {
        let (file, map) = JsonFile::open(data_dir.join("chat-folders.json"));
        Self {
            file,
            map: Mutex::new(map),
            leaving: Mutex::new(HashMap::new()),
        }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.lock().get(key).cloned()
    }

    /// Records where a chat works now, under each of its keys (a switched chat has one per model).
    /// A failed save changes nothing, so the chat never jumps back after a restart.
    pub fn set(&self, keys: &[String], folder: &str) -> Result<(), String> {
        let mut map = self.lock();
        let mut next = map.clone();
        next.extend(keys.iter().map(|k| (k.clone(), folder.to_string())));
        self.file
            .save(&next)
            .map_err(|e| format!("Couldn't save the chat's folder: {e}"))?;
        *map = next;
        Ok(())
    }

    /// Forgets deleted chats. Called by `ChatsState::delete_chat`.
    pub fn forget(&self, keys: &[String]) -> Result<(), String> {
        let mut map = self.lock();
        let before = map.len();
        map.retain(|k, _| !keys.contains(k));
        if map.len() == before {
            return Ok(());
        }
        self.file.save(&*map)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Sent to the page when a chat changed folder, also by its own agent in the middle of a reply.
pub const MOVED_EVENT: &str = "chat-moved";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Moved {
    tool: Tool,
    id: String,
    folder: String,
}

/// The title of a chat, other than `except`, replying (or with background work) in `folder`.
/// Changing the files there would pull them out from under its agent.
pub(crate) fn replying_in(
    chats: &ChatsState,
    runs: &ChatRuns,
    folder: &str,
    except: Option<(Tool, &str)>,
) -> Option<String> {
    let key = same_path_key(folder);
    let own = except.map(|(tool, id)| chats.threads.thread_segments(tool, id));
    runs.busy_chats()
        .into_iter()
        .filter(|busy| !own.as_ref().is_some_and(|o| o.contains(busy)))
        // A Hub chat is only filed under its folder.
        .filter(|(tool, _)| *tool != Tool::Hub)
        .filter_map(|(tool, id)| chats.summary(tool, &id))
        .find(|c| c.folder.as_deref().map(same_path_key) == Some(key.clone()))
        .map(|c| c.title)
}

/// The folder a chat works in, for a chat that can move: one that runs in a folder.
fn folder_of(chats: &ChatsState, tool: Tool, id: &str) -> Result<String, String> {
    if tool == Tool::Hub {
        return Err("This chat doesn't work in a folder, so it has no branch.".into());
    }
    chats
        .summary(tool, id)
        .ok_or("This chat couldn't be found.")?
        .folder
        .ok_or_else(|| "This chat has no project folder.".into())
}

/// Moves a chat to the existing branch `branch`.
fn move_to_branch(
    chats: &ChatsState,
    tool: Tool,
    id: &str,
    branch: &str,
) -> Result<BranchFolder, String> {
    let home = chats.worktrees.home_of(&folder_of(chats, tool, id)?);
    let to = worktrees::folder_for_branch(&chats.worktrees, &home, branch)?;
    chats.set_folder(tool, id, &to.folder)?;
    Ok(to)
}

/// Gives a chat a new branch, from where its folder is now. `bring` takes that folder's
/// uncommitted changes along, which is refused while another chat is replying there: they could
/// be its work.
fn create_branch(
    chats: &ChatsState,
    runs: &ChatRuns,
    tool: Tool,
    id: &str,
    name: &str,
    bring: bool,
) -> Result<BranchFolder, String> {
    let from = folder_of(chats, tool, id)?;
    if bring && let Some(title) = replying_in(chats, runs, &from, Some((tool, id))) {
        return Err(format!(
            "\"{title}\" is working in this folder right now, so its changes could be taken too. Wait for it, or leave the changes there."
        ));
    }
    // A chat whose worktree was removed goes on from the project folder.
    let from = if Path::new(&from).is_dir() {
        from
    } else {
        chats.worktrees.home_of(&from)
    };
    let to = worktrees::new_branch(&chats.worktrees, &from, name, bring)?;
    chats.set_folder(tool, id, &to.folder)?;
    Ok(to)
}

fn tell_page(app: &AppHandle, tool: Tool, id: &str, folder: &str) {
    let moved = Moved {
        tool,
        id: id.to_string(),
        folder: folder.to_string(),
    };
    let _ = app.emit(MOVED_EVENT, moved);
    refresh_chats(app);
}

/// Has the sidebar read every chat's branch again. Called whenever a folder's branch changes.
pub(crate) fn refresh_chats(app: &AppHandle) {
    let _ = app.emit("chats-changed", ());
}

/// Takes every chat that worked in the removed worktree `path` back to its project folder, so none
/// is left without a branch. Called by `remove_chat_worktree` and `settle`.
pub(crate) fn send_home(app: &AppHandle, path: &str) {
    let chats = app.state::<ChatsState>();
    let home = chats.worktrees.home_of(path);
    for (tool, id) in chats.chats_in(path) {
        match chats.set_folder(tool, &id, &home) {
            Ok(()) => tell_page(app, tool, &id, &home),
            Err(e) => eprintln!("central-hub: a chat stays in its removed folder ({e})"),
        }
    }
    refresh_chats(app);
}

/// Called when a reply's process is gone: tidies up after a branch the chat is done with. On its
/// own thread, because git and GitHub can take a while.
pub(crate) fn reply_ended(app: &AppHandle, run_id: &str, tool: Tool, id: &str) {
    let leaving = app
        .state::<ChatsState>()
        .moves
        .leaving
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(run_id)
        .unwrap_or_default();
    if tool == Tool::Hub {
        return;
    }
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        crate::guard::caught("tidying up a chat's branch", || {
            settle(&app, leaving, tool, &id)
        });
    });
}

/// Removes the folders the reply was done with. Without any, looks whether the agent dropped its
/// branch with plain git (`is_abandoned`) and takes the chat back to the project folder.
fn settle(app: &AppHandle, mut leaving: Vec<String>, tool: Tool, id: &str) {
    let chats = app.state::<ChatsState>();
    let runs = app.state::<ChatRuns>();
    if leaving.is_empty() {
        let Ok(folder) = folder_of(&chats, tool, id) else {
            return;
        };
        if chats.worktrees.repo_of(&folder).is_none() {
            return;
        }
        // A next message already on its way keeps the chat here; its own end looks again.
        let Ok(_busy) = runs.reserve_move(&chats, tool, id) else {
            return;
        };
        chats.worktrees.reconcile();
        let dropped = chats
            .worktrees
            .get(&folder)
            .is_some_and(|w| worktrees::is_abandoned(&w));
        if !dropped || replying_in(&chats, &runs, &folder, Some((tool, id))).is_some() {
            return;
        }
        send_home(app, &folder);
        leaving.push(folder);
    }
    // A new scan: a chat started in one of them a moment ago must count.
    chats.list();
    for path in leaving {
        let used =
            !chats.chats_in(&path).is_empty() || replying_in(&chats, &runs, &path, None).is_some();
        if used || chats.worktrees.get(&path).is_none_or(|w| w.removed) {
            continue;
        }
        // Refuses uncommitted work and keeps an unmerged branch by itself.
        let account = |repo: &str| worktrees::github_account(app, repo);
        if let Err(e) = worktrees::remove(&chats.worktrees, &path, &account) {
            eprintln!("central-hub: a branch's folder stays ({e})");
        }
    }
    refresh_chats(app);
}

#[tauri::command]
pub fn move_chat_to_branch(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    tool: Tool,
    id: String,
    branch: String,
) -> Result<BranchFolder, String> {
    let _busy = runs.reserve_move(&chats, tool, &id)?;
    let to = move_to_branch(&chats, tool, &id, &branch)?;
    tell_page(&app, tool, &id, &to.folder);
    Ok(to)
}

#[tauri::command]
pub fn create_chat_branch(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    tool: Tool,
    id: String,
    name: String,
    bring: bool,
) -> Result<BranchFolder, String> {
    let _busy = runs.reserve_move(&chats, tool, &id)?;
    let to = create_branch(&chats, &runs, tool, &id, &name, bring)?;
    tell_page(&app, tool, &id, &to.folder);
    Ok(to)
}

// ---- The agent's tool ----

pub const USE_BRANCH: &str = "hub_use_branch";
pub const TOOLS: [&str; 1] = [USE_BRANCH];
/// Told to an agent whose chat works in the shared project folder.
const IN_PROJECT: &str = "Branches: this chat works in the project folder, which other chats may share. Never run git switch, git checkout <branch>, git checkout -b or git worktree add here: a switch changes the branch under every other chat. When the work needs another or a new branch, call hub_use_branch before you edit files. It gives only this chat its own folder on that branch. Name a new branch the way the project's rules say. When that branch is no longer needed, call it again with the branch to go back to and done_with_branch true.";
/// Told to an agent whose chat has its own folder.
const IN_OWN_FOLDER: &str = "Branches: this chat works in its own folder, on its own branch; commit there as usual. The project's main branch is open in the project folder, so git switch to it fails here. To go back to it, or to another branch, call hub_use_branch with that branch. When the user says this branch isn't needed, or it is merged and done, call hub_use_branch with the project's main branch (or the one they name) and done_with_branch true: Central then removes this folder and the branch once your reply has ended. Never detach HEAD, delete this branch or run git worktree remove yourself.";

/// The branch rule for a reply, by where its chat works.
pub fn instructions(own_folder: bool) -> &'static str {
    if own_folder {
        IN_OWN_FOLDER
    } else {
        IN_PROJECT
    }
}

pub fn tool_definitions() -> Vec<Value> {
    vec![json!({
        "name": USE_BRANCH,
        "description": "Moves this chat, and only this chat, to a git branch in its own folder. Use it instead of switching the branch of the project folder. An existing local branch is opened; any other name is created from the current commit. Returns the folder to work in.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "branch": { "type": "string", "description": "The branch's name, such as fix/login." },
                "bring_changes": { "type": "boolean", "description": "For a new branch: move the current folder's uncommitted changes to it. Only when you made them in this chat. Default false: they stay." },
                "done_with_branch": { "type": "boolean", "description": "True when the branch this chat leaves is no longer needed. Central removes its folder after your reply, and the branch too if its work is merged. Uncommitted or unmerged work is never deleted." }
            },
            "required": ["branch"]
        }
    })]
}

/// Whether a reply in `cwd` gets the tool, and if so whether that is the chat's own folder: any
/// folder in git. Called when a reply is armed (`Subagents::arm_parent`).
pub fn offers_tool(app: &AppHandle, cwd: &Path) -> Option<bool> {
    let chats = app.state::<ChatsState>();
    let own = chats.worktrees.repo_of(&cwd.to_string_lossy()).is_some();
    (own || worktrees::live_branch(cwd).is_some()).then_some(own)
}

/// One `hub_use_branch` call: moves the chat and returns its new folder with what to tell the
/// agent. The running process stays in the folder it started in, so until the next reply the
/// agent has to name the new one itself.
pub fn use_branch(app: &AppHandle, who: &Caller, args: &Value) -> Result<(String, String), String> {
    let tool = who.tool;
    let id = who
        .chat_id
        .as_deref()
        .ok_or("This chat has no id yet. Try again in a moment.")?;
    let branch = args["branch"].as_str().unwrap_or_default().trim();
    if branch.is_empty() {
        return Err("Name the branch.".into());
    }
    let chats = app.state::<ChatsState>();
    let runs = app.state::<ChatRuns>();
    // A chat in its first reply may not be in the last scan yet.
    if chats.summary(tool, id).is_none() {
        chats.list();
    }
    let from = folder_of(&chats, tool, id)?;
    let bring = args["bring_changes"].as_bool().unwrap_or(false);
    let to = if branch_exists(Path::new(&from), branch) {
        if bring {
            return Err(format!(
                "{branch} exists already, and changes can only be brought to a new branch. Call again without bring_changes, or pick a new name."
            ));
        }
        move_to_branch(&chats, tool, id, branch)?
    } else {
        create_branch(&chats, &runs, tool, id, branch, bring)?
    };
    tell_page(app, tool, id, &to.folder);
    let left = dirty_status(Path::new(&from)).map(|d| d.len()).unwrap_or(0);
    let home = same_path_key(&chats.worktrees.home_of(&to.folder)) == same_path_key(&to.folder);
    let mut text = told(&to, &from, tool, left, home);
    if args["done_with_branch"].as_bool().unwrap_or(false)
        && same_path_key(&to.folder) != same_path_key(&from)
    {
        text += &leave(app, &who.run_id, &from, left);
    }
    Ok((to.folder.clone(), text))
}

/// Has the folder `from` removed when the reply `run_id` ends (`settle`), and says what becomes of
/// it and its branch. Nothing is removed now: the agent's process still runs in it.
fn leave(app: &AppHandle, run_id: &str, from: &str, left: usize) -> String {
    let chats = app.state::<ChatsState>();
    if chats.worktrees.repo_of(from).is_none() {
        return "The project folder itself stays, of course.\n".into();
    }
    if left > 0 {
        return "Its folder and branch stay, because of those uncommitted files. Tell the user.\n"
            .into();
    }
    if let Some(title) = chats.titles_in(from).first() {
        return format!("Its folder and branch stay: \"{title}\" works there too.\n");
    }
    let account = |repo: &str| worktrees::github_account(app, repo);
    let fate = match worktrees::branch_fate(&chats.worktrees, from, &account) {
        Ok(f) => f,
        Err(e) => return format!("Its folder stays: {e}\n"),
    };
    chats
        .moves
        .leaving
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(run_id.to_string())
        .or_default()
        .push(from.to_string());
    format!(
        "Central removes the old folder when this reply has ended. Its branch {} then, because {}. Don't delete either yourself; tell the user what happens to them.\n",
        if fate.delete { "is deleted" } else { "is kept" },
        fate.reason
    )
}

/// What the agent is told after the move.
fn told(to: &BranchFolder, from: &str, tool: Tool, left: usize, home: bool) -> String {
    let mut out = format!(
        "This chat now works on branch {} in {}: {}\n",
        to.branch,
        if home {
            "the project folder, which other chats may share"
        } else {
            "its own folder"
        },
        to.folder
    );
    if same_path_key(&to.folder) == same_path_key(from) {
        return format!(
            "This chat is on branch {} in {} already.",
            to.branch, to.folder
        );
    }
    out += "This reply's shell still starts in the old folder. For the rest of this reply, run every command in the new folder (cd there first, or git -C) and edit files by their full path there. Don't change the old folder any more. From the next message on, you start in the new folder.\n";
    if tool == Tool::Codex {
        out += "If your sandbox refuses to write there, stop, tell the user the branch is ready, and go on when they send the next message.\n";
    }
    if to.brought > 0 {
        out += &format!("Moved {} uncommitted file(s) there.\n", to.brought);
    } else if left > 0 {
        out += &format!("{left} uncommitted file(s) stayed in the old folder.\n");
    }
    if let Some(s) = to.created.as_ref().and_then(|c| c.setup.as_ref()) {
        out += &if s.ok {
            format!("The setup command ran: {}\n", s.command)
        } else {
            format!("The setup command failed: {}\n{}\n", s.command, s.tail)
        };
    } else if to.created.is_some() {
        out += "It is a fresh checkout: git-ignored files such as node_modules or build output aren't there yet.\n";
    }
    out
}
