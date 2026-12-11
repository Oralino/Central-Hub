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
- *Antigravity* keeps an index in SQLite (`conversation_summaries`, the app's and the CLI's copies). It is opened read-only and the two copies are deduplicated by id. Subagent conversations (`nesting_depth > 0`) are hidden; they were 41 of the app's 52 rows. Its transcripts are protobuf blobs in per-chat SQLite files. Since T-024 the hub decodes them without a schema: it walks the wire format and reads three field paths mapped by hand from the owner's 40 files (user text, reply text, tool name). Why not a schema or ACP? There is no published `.proto`, and ACP `session/load` only sees the CLI's own chats. The trade-off: an Antigravity update could move a field; then the decoder returns nothing and the old "stays in Antigravity" note comes back, it never errors. Reviewer question: "How do you continue an app chat when `agy` can't?" Answer: the app and CLI share the file format, so on the owner's click the hub copies the file into the CLI's folder (snapshot with `VACUUM INTO`, published with a hard link so it never overwrites); the app's file is untouched and the two copies then diverge.
- *Grouping:* folders merge case-insensitively across tools. Claude Code worktrees (`<repo>\.claude\worktrees\<name>`) count as their repo, but each chat keeps its own `cwd`, which is where it must be resumed.
- *Open state* lives in `localStorage` as folder keys and `folder|tool` keys. It holds no titles. With nothing saved yet, the newest folder starts open.

**Gotchas.** Claude Code writes a session file while that chat runs, so an index can be a little stale; Refresh rescans. A chat whose `cwd` appears only after 1 MB of huge early lines is listed under Chats with no folder.

**Likely questions.**
- *Does the hub change other tools' history?* No. Both scanners only read, and the SQLite files are opened with `SQLITE_OPEN_READ_ONLY`.
- *Why not watch the folders for changes?* A file watcher costs RAM and handles all the time, against the idle RAM budget. A cached rescan takes milliseconds, so Refresh (and later, rescanning on focus) is cheaper.
- *Where does Codex fit?* `ChatsState::list` has the slot. Codex keeps sessions in `~/.codex/sessions/`; it isn't installed here, so it shows as not installed and has no scanner yet.

## Continuing a chat from the hub (T-010)
**What it is for.** The owner opens an imported Claude Code or Antigravity chat and replies to it in the hub. The reply streams in, Stop ends it, and the chat stays the tool's own: the next time the owner opens it in Claude Code or Antigravity, the hub's turns are there. Core: `src-tauri/src/providers/process.rs`, `claude_cli.rs`, `antigravity.rs`, `src-tauri/src/chats/runs.rs`. UI: `src/chats/liveRuns.ts`, `src/components/ChatView.tsx`.

**How it connects.** Send calls `send_chat_message(tool, id, prompt, mode)`. `runs.rs` looks the chat up in the last sidebar index (for its folder), builds the CLI command and a line parser, and starts it with `process::start`. A forwarding thread emits every `ProviderEvent` as a `chat-event` with the run id, and removes the run when the stream closes. `liveRuns.ts` appends events to that chat's live items; `ChatView` renders them under the history. Stop calls `cancel_chat_run`.

**Decisions.**
- *The tool's own CLI in print mode, resuming by id.* The CLI keeps the chat's model, history, hooks and session file, so the hub stays a thin front end and the chat stays continuable in the tool. Rejected: an interactive PTY (needs terminal parsing, heavier), and calling the model API directly (it wouldn't continue the CLI's own session).
- *Prompt on stdin, never on the command line.* No Windows quoting or 32K length limits, and the prompt never shows in a process list. Claude Code reads plain stdin. `agy` needs `-p=` (it refuses `-p` with no value) plus `--input-format stream-json` and one `{"event":"user","message":{...}}` line; that shape was found by testing a throwaway chat, since it isn't documented.
- *A Job Object per run, set up before the process runs.* The process starts suspended, joins a kill-on-close job, then resumes, so even a grandchild started in the first millisecond is inside the job. Stop terminates the job; a hub crash closes the handle and Windows kills the tree. Rejected: `taskkill /T` (walks parent ids, which misses processes whose parent already exited, and races new children).
- *Exactly one terminal event.* The UI's "running" state ends on Done, Failed or Cancelled, so the runner guarantees one of them: the parser's, or Cancelled after Stop, or Failed with the exit code and the last stderr line. Lines after the terminal event are drained but ignored.
- *Guards.* No output for 30 minutes fails the run. A CLI still running 10 s after its result (hooks, flushes) is closed.
- *Permission picker, default Accept edits (owner, 2026-12-10).* Ask first = claude `default` / agy with no `--mode`; Accept edits = `acceptEdits` / `accept-edits`; Plan only = `plan`. Print mode can't ask, so anything the mode doesn't allow is refused; the hub lists those as "Refused" lines from `permission_denials` / `denied_actions`.
- *The UI never names a path or flag.* Only the tool, chat id, prompt and mode cross from the UI; the folder comes from the hub's index and ids are checked to be plain UUID characters.

**Gotchas.**
- Only chats made with the `agy` CLI can be continued. A chat started in the Antigravity app fails with "trajectory not found" (tested 2026-12-10, nothing was written), because the CLI reads only its own `antigravity-cli/conversations/` folder. The hub shows those chats read-only with a note, instead of letting a send fail.
- `ProviderEvent::Started` from agy has an empty model: agy's stream doesn't name it.
- A Claude Code chat whose folder was deleted can't be continued (the CLI resolves sessions by folder); the hub says so.
- After a Claude Code reply the history is reloaded from the session file and the live copy is dropped; Antigravity history is decoded too (T-024), so its live copy is dropped once the reloaded file ends with the reply.
- Newer Chromium returns a Promise from `scrollIntoView`, so an arrow-expression effect `useEffect(() => el.scrollIntoView())` hands React a non-function cleanup and crashes on the next render. Effects use braces.

**Likely questions.**
- *Can a reply leave processes behind?* No: every run is in its own kill-on-close job, terminated on Stop, after exit, and when the hub dies. `process.rs` tests start a grandchild that holds the output pipe and check that Stop and dropping the job both end it; the real-CLI smoke test (`cargo test real_cli_smoke -- --ignored`) checks Stop on both CLIs.
- *Why one process per reply instead of a long-lived session?* Simpler lifecycle and no idle processes eating RAM between replies; the cost is the CLI's start-up per reply.
- *Can the hub's turns break the chat in the tool?* No more than replying in the tool itself: the CLI writes the turns, not the hub.

## Starting a chat from the hub (T-011)
**What it is for.** Make "New chat" start a real Claude Code or Antigravity conversation in a project folder the owner picks, stream its first reply, and turn into an ordinary continued chat (T-010) in the sidebar and chat view. Core: `src-tauri/src/chats/runs.rs`, `providers/claude_cli.rs`, `providers/antigravity.rs`, `lib.rs`. UI: `src/components/NewChatControls.tsx`, `src/components/ChatView.tsx`, `src/chats/liveRuns.ts`, `src/chats/ProjectsTree.tsx`, `src/App.tsx`.

**How it connects.** `useNewChatPicks` loads `list_models` once per session (retrying on menu open if `antigravityError` occurred) and saves the owner's picks (`hub.newChat` in `localStorage`). Sending calls `startNewChat`, which allocates a temporary `new:N` key in `liveRuns.ts` and invokes `start_chat(tool, model, effort, folder, prompt, mode)`. When the CLI emits `ProviderEvent::Started` with its new `session_id`, `launch` fills in `Run.chat_id`, and `adopt` moves the live state from `new:N` to `<tool>:<session_id>` and notifies `ChatView` via `onNewChat(oldKey, chat)`. `ChatView` opens the adopted chat only if the owner is still watching `oldKey`. When the reply ends, `launch` rescans `ChatsState` (waiting for child exit if the file/DB hasn't flushed yet) before emitting the final event and `chats-changed`, so `ChatView` can load the transcript and `ProjectsTree` shows the new chat.

**Decisions.**
- *Claude Code CLI aliases instead of versioned IDs.* `fable`, `opus`, `sonnet`, and `haiku` always resolve to the latest model in Claude Code (`--model <alias> --effort <level>`), avoiding stale hardcoded version strings.
- *Antigravity models from `agy models`, grouped into families.* `parse_models` collapses `-low`/`-medium`/`-high`/`-xhigh` variants into one `ModelFamily` with selectable `efforts` (`model_id` maps `(family, effort)` back to the exact `--model` flag). The result is cached in `ChatRuns::agy_models`; transient CLI failures aren't cached on either side so reopening the Model menu retries.
- *Temporary `new:N` key and conditional adoption.* A new chat has no id until the CLI prints its `init` line, so `liveRuns.ts` streams under `new:N` and re-keys in place on `Started`. `ChatView` matches `pendingKeyRef.current === oldKey` before calling `onOpenChat`, so switching to another chat or Extensions mid-boot never hijacks the screen.
- *Hold `loadTranscript` until `doneCount > 0`.* `ChatView` sets `waitingForNew = !!chat?.isNew && live.doneCount === 0` (rather than `running`), so stopping or failing a brand-new chat keeps its `Stopped`/`Failed` line visible instead of triggering a transcript load that wipes live items or fails with "not in the list".
- *Rescan before the terminal event, with an exit fallback.* `launch` rescans `ChatsState` when `Done` arrives; if the new `session_id` isn't in the index yet (e.g. a CLI that flushes on exit), it holds `Done` until the process exits and rescans again before emitting `Done` and `chats-changed`.
- *Validate folder and model server-side.* `plan_new` checks that `folder` is an existing absolute directory (`tauri-plugin-dialog` only returns user-picked paths, with `dialog:allow-open` in capabilities) and checks `model`/`effort` against the catalog so UI input can never inject CLI flags.
- *No-limit RAM ceiling raised to 200 MB (owner, 2026-12-10).* Loading `list_models` eagerly at startup measured 87.1–90.9 MB; the owner kept eager loading and raised the idle RAM target from 90 MB to 200 MB.

**Gotchas.**
- `Run.cancel` starts as `None` while `process::start` runs outside the `runs` mutex; if `cancel_chat_run` arrives during spawn, `cancel_requested` is recorded and `cancel()` runs as soon as `process::start` returns.
- `useNewChatPicks` stores `effort: null` for zero-effort Antigravity models (e.g. `gemini-pro-orchestrator`); `savedPicks()` preserves `null` instead of coercing it to `"medium"`, and `family` gates Claude Code models on `claudeInstalled`.

**Likely questions.**
- *Can a quick follow-up or duplicate run collide before the new chat finishes?* `launch` updates `Run.chat_id` to `session_id` as soon as `Started` arrives, so the busy check covers it once indexed, and frees the slot on `terminal` so a follow-up right after `Done` works.
- *What happens if the user switches tabs while a new chat is starting?* It keeps streaming under `new:N` / its adopted key in `liveRuns.ts`, and appears in the sidebar once `chats-changed` fires, without pulling focus away from the active view.

## Local and API models in chats (T-033, T-034)
**What it is for.** A new chat can run on a model from Ollama, Strata, FreeLLMAPI or the Anthropic API instead of the owner's Claude Code plan. With the engine "Claude Code tools", Claude Code itself runs the chat but talks to that model, so the model gets Claude Code's tools (read, edit, run) in the chosen folder. Core: `src-tauri/src/chats/runs.rs` (`local_sources`, `plan_new_local`, `plan_run`), `src-tauri/src/providers/claude_backend.rs`, `src-tauri/src/chats/backends.rs`; UI: `src/components/NewChatControls.tsx`.

**How it connects.** `list_models` adds the Local · API sources from the same provider probes Settings uses. `start_chat` gets the picked `source` and `engine`, checks them against a fresh probe, builds `claude -p --model <id>`, and calls `claude_backend::apply` to point that one child at the source. When Claude Code reports the new chat's id, `launch` writes id → source and model to `chat-backends.json`. Every later reply (`send_chat_message` → `plan_run`) reads it back and applies the same model and environment. The sidebar tag comes from the same map (`ChatIndex.via`).

**Decisions.**
- *Claude Code as the engine, not the hub's own tool loop:* the chat is then an ordinary Claude Code session, so history, the sidebar, Continue and Claude Code's own tools all work with no new code. The cost is that the model must handle Claude Code's long prompt and tool calls; small models do that badly (Plain chat, T-035, is the answer for those).
- *One environment builder for jobs and chats:* the rules about keys (strip inherited ones, put the saved one only into the child) are written once, in `claude_backend::apply`.
- *The model is remembered by the hub, not by Claude Code:* Claude Code's resume uses the owner's settings model, so without `chat-backends.json` a continued chat would silently switch to the plan model.

**Gotchas.**
- The owner's Agent Progress Mod catches any Claude Code request naming an Ollama model. The hub sets `CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST=1` and `OLLAMA_HOST` (what `ollama launch claude` sets) so the mod leaves these sessions alone.
- Local chat templates reject efforts they don't know (qwen: only xhigh/medium/low), so Ollama children get `--effort medium`.
- All model slots, including the small/fast one, are pinned to the chosen model. Otherwise side requests ask Ollama for a Claude model.

**Likely questions.**
- *Can a key leak?* It goes only into the child's environment, never into args (tested), files or logs. Inherited `ANTHROPIC_*` variables are removed first, so a key in the hub's own environment never reaches a local server.
- *What if Ollama is stopped when I continue?* Claude Code fails to connect, and the chat shows "Failed: …". Nothing falls back to the paid plan.
- *Why does the folder tree show it under Claude Code?* It is a Claude Code chat; the tag says which model it runs on.
## Plain chat, the hub's own chats (T-035)
**What it is for.** Text-only chats with any Local · API model, small ones included, and for now the way to chat with Ollama models. No other tool owns them, so the hub saves them. Core: `src-tauri/src/chats/hub.rs` (store), `chats/runs.rs` (`start_plain_chat`, `reply_hub`, `plain_provider`, `trim_history`, `hub_request`); providers send `TaskRequest.history`.

**How it connects.** A new Plain chat creates its file with the owner's first message, then `launch` runs the provider and sends a `Started` with the hub's chat id first, so the UI adopts it like a new Claude Code chat. A reply loads the file, saves the owner's message, and sends the earlier turns as history. When the run ends, the reply (or what streamed before Stop) is appended and the sidebar rescans.

**Decisions.**
- *One file per chat, not SQLite:* a few small files; written through a temp file and rename so a crash can't leave half a file.
- *History is trimmed only when sent:* the file keeps everything. The newest turn always goes (its end, if it alone is too long), and turns of the same role in a row are joined, because the APIs expect turns to alternate.
- *No cost limit like jobs:* each sent message makes exactly one request, with no tools and no loop, so nothing can run on by itself. Spend shows in Usage.

**Gotchas.** Providers report usage as running totals; record only the change since the last report, or tokens and cost are inflated. Anthropic needs the first message to be the owner's, so a leading assistant turn is dropped from the history.

**Likely questions.**
- *Where are my Plain chats?* In the app data folder's `hub-chats`, one JSON file each. Copy them to back them up.
- *Why does a chat show under "Hub" and not under Ollama?* The group is who owns the chat (the hub); the tag says which model it runs on.

## "This computer" card (T-039)
**What it's for.** Before picking or starting a local model, the owner sees whether it fits: the graphics card and RAM free right now, and what the picked model needs. It sits at the top of the context panel only for Ollama and Strata models, the ones that load on this PC.

**How it connects.** `App` decides which model the card is about: an open chat's own (parsed from its sidebar tag, `localModelOf`), or the new-chat picker's choice, which `ChatView` passes up through `onPickedLocal`. The card calls two core commands in `system.rs`: `system_memory` every 2 s, and `model_memory_need` once per model.

**Decisions.**
- *`nvidia-smi` over NVML or DXGI:* it ships with the NVIDIA driver, needs no new dependency, and answers in about 120 ms. NVML would mean loading `nvml.dll` by hand. DXGI's budget figures aren't "free" in the same sense. The cost is one short process every 2 s, run in a Job Object like every other child process, and only while the card is on screen.
- *Poll only while shown:* the panel hides below 1200 px and the window can be minimized, so the hook checks `matchMedia` and `visibilitychange` and stops the timer. Nothing runs in the core between calls.
- *Strata's need is the model files added up:* `strata models inspect` has no memory estimate. The sum of the distinct files the run config loads matches Strata's own "Needs 32 GB of memory". Strata splits that between graphics memory and RAM, so the hub compares it with both, free. If any file can't be read the figure is dropped rather than shown too low.
- *Ollama's need is the model file:* `/api/tags` gives it, so the card says "for its weights"; the conversation's memory comes on top.
- *Used-memory bars:* the shared `Meter` fills with what's in use and turns amber past 80%, the same as every other bar in the hub. The free amount is the large number above each bar.

**Questions a reviewer may ask.**
- *Why GiB but "GB"?* Windows and Task Manager label GiB as "GB". Every figure on the card uses the same unit, so they compare directly.
- *What if there's no NVIDIA card?* `nvidia-smi` fails, the card says the graphics card's memory can't be read, and shows RAM only. An Ollama model then says the hub can't tell if it fits.
- *Why does a Strata model show the card before Strata serves it?* Since T-041 the picker lists Strata's installed models, served or not, so the card (and its Load switch) shows for any of them.

## Starting Strata models from the hub (T-038)
**What it's for.** The hub starts and stops Strata models itself, with Strata's own Load form choices (version, context, drafting, computer use, loop, read pictures). It stops only what it started: on Stop, after the idle time in Settings, and when the hub ends.

**How it connects.** `providers/strata_runtime.rs` owns the runs and the `strata_models`, `strata_runs`, `strata_load` and `strata_stop` commands, and sends `strata-run` events. It writes the embedded `strata_hub.py` next to the hub's data and runs it with Strata's own Python. `chats::runs::launch` holds a `StrataUse` guard for each chat run on Strata, so the idle stop waits. `lib.rs` runs the leftover cleanup and the idle watcher at startup. The UI is the Load form (`StrataLoadDialog`, opened through `StrataLoadHost`; see T-041).

**Decisions.**
- *Strata's code writes the run config, not the hub:* `strata profile set` takes only serving keys, and `strata launch` takes the form's flags but starts with no `--die-with-pid`. So the helper runs Strata's own `launch` with `Runner.run(start=False)`. Strata applies its current rules and writes the `launch-hub-<id>` profile, and the hub starts it with `runtime start --die-with-pid <hub pid>`. Rejected: copying Strata's rules into the hub, which every Strata update would break. The helper exits 90 if the hook it relies on changes, so the hub says "Strata changed" instead of guessing.
- *Following Strata's updates:* Strata Desktop installs newer Controls under `%LOCALAPPDATA%\Strata\components\control` and points `active.json` at one. `strata.py` hands over to it, and so does the helper, by the same rule (`strata_cli.handover.find_target`). That way the run config comes from the Control that starts the model.
- *Never a download:* `launch --plan` must report nothing to download and a usable engine before anything is written. A missing picture reader gets its own message: turn off Read pictures.
- *A job kept per run:* the shared `process::start` ends everything left in its job when the CLI exits, which would kill the service `runtime start` leaves behind. `run_keeping_job` returns the job, and the run holds it until Stop. A hub crash closes the job, and Strata's `--die-with-pid` drains the model too. `strata-started.json` lists what the hub started, so the next start stops leftovers before any Load is allowed.
- *Every state change is a compare-and-set:* a Stop can arrive at any point of a load. The job is stored only in the step that marks the run ready, and a stop that Strata doesn't confirm leaves the run Ready with the error, still listed.

**Gotchas.**
- Strata answers a stop of a profile that isn't running with an error (exit 3, or exit 5 for an unsaved profile). `runtime status` saying `stopped` counts as stopped.
- Python runs with `-E -s -X utf8`, not `-I`: `-I` drops the script's folder from the import path, and `strata.py` imports from there.
- Lock guards in a `match` scrutinee live to the end of the match: `models()` deadlocked that way once.

**Questions a reviewer may ask.**
- *Can the hub stop a model I started in the Strata app?* No. It has no entry for it, so the switch shows "Started in Strata" and stays disabled.
- *What if Stop is pressed while it loads?* The row shows Stopping. Strata's start can't be interrupted, so the model is stopped as soon as it's ready, which takes up to the load time (about 50 s for the 35B).

## Load switch on the This computer card (T-041)
**What it's for.** One place to load and unload the picked local model, and to see that it needs loading before chatting. Grey "Not loaded", blue "Loading m:ss", green "Loaded".

**How it connects.** `LoadSwitch` in `ThisComputerCard.tsx` reads the state every 2 s while shown: Ollama's `/api/ps` through `ollama_loaded`, Strata through `strata_runs` and its events. `system/localLoad.ts` keeps one Ollama load in flight per model, so a load that Send started also shows on the card. It also opens Strata's form with a window event, which `StrataLoadHost` in App listens for. `ChatView.readyToSend` runs before every Send.

**Decisions.**
- *The card's look stays as it was:* the owner asked for only the switch to be added. The spinner from the mockup was dropped because the title row is about 225 px wide inside and the title wrapped. The state is always shown in words.
- *Ollama keeps its own idle unload:* a manual load leaves `keep_alive` unset, so Ollama unloads after 5 min unused (owner's choice), and a forgotten model doesn't hold graphics memory. Unload sends `keep_alive: 0`.
- *Strata models are plain picker items:* the owner replaced T-038's picker Start buttons. Strata now works like Ollama: pick the model, then load it from the switch, or press Send and the form opens.
- *Send on a model that isn't loaded:* Ollama loads it and sends, because Ollama would load it on the request anyway. Strata opens the form and keeps the message, since a Strata model needs the form's choices first.
- *A window event, not a registered callback:* a hot reload of `localLoad.ts` once left the callback empty in the real app, so Send opened nothing.

**Questions a reviewer may ask.**
- *Why not send the Strata message automatically once it's loaded?* The load can take a minute or more, and the owner may change their mind or the text. The message waits in the box with a note.
- *Why can't the switch be clicked while it's blue?* A load or unload is in flight, and a second one in the other direction would race it. `localLoad` also queues an opposite request behind the running one.
