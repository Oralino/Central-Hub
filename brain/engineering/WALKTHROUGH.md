# Walkthrough

Owns: how to explain the code: per component, what it is for, the decision behind it, alternatives rejected, gotchas, and likely reviewer questions with answers. Structure: [ARCHITECTURE.md](ARCHITECTURE.md). Decisions come from closed tickets in [tickets/done/](../work/tickets/done/).

Add a section when a ticket closes with a decision worth explaining.

## Extensions tab (T-005)
**What it is for.** One place to see and manage the MCP servers, plugins, skills and agents of Claude Code, Antigravity and Codex, plus claude.ai connectors read-only, and to choose which MCP servers the hub passes to other tools' workers. Core: `src-tauri/src/extensions/`; UI: `src/extensions/`; contract: `src/extensions/api.ts`.

**How it connects.** The UI calls `list_extensions` to render rows. Every write is two calls: `plan_change` returns a preview (masked diff, files, backup path) and keeps the planned bytes in the core; `apply_change` with that plan id writes them. The UI never sends file contents or reads secret values; it sends intent (`setEnabled`, `addMcp`, `editMcp`, ...) and the core builds the bytes.

**Decisions.**
- *Plan, then apply, with the exact bytes.* The preview is computed from the same bytes that get written, and apply refuses if the file changed since the preview. Rejected: running each tool's own CLI for MCP writes (`claude mcp add`, `agy mcp add`): the hub couldn't show exactly what it would write, and env values and headers would pass through command lines.
- *Splice, don't re-serialise.* `~/.claude.json` is a 200 KB file Claude Code writes itself, mixing `\u00e9`-style escapes with raw UTF-8. Re-serialising would rewrite unrelated lines. The splice writer copies untouched top-level members byte for byte, and it re-parses its own output and compares it before using it. A full re-render is the fallback, and the preview says so.
- *Backups in the hub's own folder* (owner, 2026-12-09), 20 per file, so `~/.claude` and `~/.gemini` stay clean.
- *Undo* (owner, 2026-12-09) restores the backup, but only while the file is still exactly what the hub wrote. Otherwise it refuses and points to the backup, so it never throws away another program's later change.
- *Claude Code MCP "off"* (owner, 2026-12-09): Claude Code has no off switch for user MCP servers, so the hub parks the entry under `centralHubParkedMcpServers` in the same file. Rejected: storing it elsewhere, which would copy secrets to a new place.
- *Undo across restarts* (T-008): undo records hold only paths, a fingerprint (FNV-1a, stable across builds, unlike Rust's default hasher) and a label, so saving them to disk leaks nothing.
- *Skill and agent off switch* (T-008, owner chose the location): a rename into `.hub-disabled` beside the item. Rejected: the hub's app data folder, because uninstalling the hub would delete turned-off skills, and a move across drives isn't atomic.
- *Restore only what the hub manages* (T-008): a whole-file restore of `~/.claude.json` from an hours-old backup would roll back Claude Code's own state (projects, sign-in cache). Restore splices back the MCP maps only. Plugin-registry backups (`installed_plugins.json`) aren't offered for restore, because the plugin files themselves aren't in the backup.
- *Undo records are checked when loaded*: they are files on disk, so the hub acts only on paths inside the files and folders it manages. A record is dropped once used. A corrupt `undo.json` is kept aside as `undo.json.bad`.
- *File moves never replace*: on Windows, renaming a file replaces an existing target. Agent files therefore move by hard link (which fails if the target exists) and then delete the original. Folders still rename, since renaming onto an existing folder fails.
- *Sharing never edits the other tool.* Shared servers go only into a per-worker MCP config (`share::worker_mcp_config`), in line with the CLAUDE.md rule that provider settings never go into the owner's global configs.

**Gotchas.**
- Masking errs towards hiding. The edit form shows masked arguments as "•••••" and sends them back as "keep index N". A literal "•••••" sent as a new value is rejected, so a moved line can't overwrite a secret with the mask.
- Plans live in memory and expire after 15 minutes. Undo records are saved, but Undo still refuses once another program has changed the file.
- The `real_home` test is `#[ignore]`d: it reads the owner's real configs (names only) and checks they splice cleanly. Run it after a tool update changes its config format.

**Likely questions.**
- *Can the hub corrupt `~/.claude.json`?* It writes only after a byte-compare. It writes through a temp file and rename, reads the result back, and keeps a backup. The splice output must parse to exactly the intended value.
- *How does turning a skill off work when the tools have no switch?* The hub renames the folder into `.hub-disabled`, which neither tool scans. Nothing is deleted, and Turn on, or Undo, renames it back.
- *Where do secrets go?* Env values, headers and secret-looking args stay in the tool's own file. The UI only ever gets names and masks, and the hub's own `extensions.json` holds ids only.

## Sidebar projects and chats (T-009)
**What it is for.** The sidebar shows every project folder found in Claude Code and Antigravity history, newest activity first. Inside each folder is one row per tool, and inside each tool row are that tool's chats. Opening a chat shows its history. Core: `src-tauri/src/chats/`. UI: `src/chats/ProjectsTree.tsx` and `src/components/ChatView.tsx`. Contract: `src/chats/api.ts`.

**How it connects.** `ProjectsTree` calls `list_chats` once on start and on Refresh. The core scans and returns a `ChatIndex` (folders, then tool groups, then chat summaries: ids, titles, times, folders). Clicking a chat sets it in `App`, and `ChatView` calls `load_transcript(tool, id)`. The core looks the chat up in its last index, so the UI can't make it open an arbitrary path.

**Decisions.**
- *Head and tail reads, not full reads.* The owner's Claude Code history is 477 files and about 880 MB; one file is 36 MB.
  - The head read stops once it has the first `cwd` and the first real prompt, at most 1 MB.
  - The tail read takes the last 64 KB, because Claude Code re-appends `custom-title`/`ai-title` lines as a chat goes on. All 458 titled files had a title there.
  - A cold scan takes about 0.7 s. Results are cached by (length, mtime), so a rescan takes about 6 ms.
  - Rejected: reading whole files (seconds of I/O), and using the encoded project folder name as the path (it's lossy).
- *Title order:* the custom title (what the owner typed), then the AI title, then the first prompt cut to 60 characters, then "Untitled chat". Command wrappers, meta lines, subagent lines and tool results are never a "first prompt".
- *Antigravity* keeps an index in SQLite (`conversation_summaries`, the app's and the CLI's copies). It is opened read-only and the two copies are deduplicated by id. Subagent conversations (`nesting_depth > 0`) are hidden; they were 41 of the app's 52 rows. Its transcripts are protobuf blobs, so the hub shows the title and says plainly that the history stays in Antigravity.
- *Grouping:* folders merge case-insensitively across tools. Claude Code worktrees (`<repo>\.claude\worktrees\<name>`) count as their repo, but each chat keeps its own `cwd`, which is where it must be resumed.
- *Open state* lives in `localStorage` as folder keys and `folder|tool` keys. It holds no titles. With nothing saved yet, the newest folder starts open.

**Gotchas.** Claude Code writes a session file while that chat runs, so an index can be a little stale; Refresh rescans. A chat whose `cwd` appears only after 1 MB of huge early lines is listed under Chats with no folder.

**Likely questions.**
- *Does the hub change other tools' history?* No. Both scanners only read, and the SQLite files are opened with `SQLITE_OPEN_READ_ONLY`.
- *Why not watch the folders for changes?* A file watcher costs RAM and handles all the time, against an 80 MB budget. A cached rescan takes milliseconds, so Refresh (and later, rescanning on focus) is cheaper.
- *Where does Codex fit?* `ChatsState::list` has the slot. Codex keeps sessions in `~/.codex/sessions/`; it isn't installed here, so it shows as not installed and has no scanner yet.
