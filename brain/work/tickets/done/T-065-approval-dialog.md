# T-065: "Ask every time" approvals for Claude CLI runs

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
"Ask first" didn't ask: headless Claude Code refused edits and commands and listed them. Make it real for Claude Code chats and Claude Code build-job workers. Each permission request reaches an in-app approval broker, the owner decides in a dialog, and the CLI continues. The mode is renamed "Ask every time" in the UI. Stored enum values stay the same (`ask`). Approved mockup: states a to g of the approval dialog design (kept outside the repo).

## Decision
- **Mode mapping:** Ask maps to `--permission-mode manual`, because Claude CLI 2.1.312 has no `default` mode (spike, 2026-12-12). Other modes are unchanged.
- **Prompt tool:** every Claude Code run in Ask or Plan mode gets `--permission-prompt-tool mcp__hub_approval__approve` plus one `--mcp-config` file. In Plan mode, the plan approval (`ExitPlanMode`) arrives through the same tool. One app-wide localhost MCP server (`approvals/server.rs`) is started on first use and reuses the hub tools' HTTP/JSON-RPC handling (`hub_mcp::serve_json_rpc`). Each run gets its own 32-byte random bearer token, written only to its config file and never logged. The token maps to the chat or worker, so a run can't speak for another. A worker's shared MCP servers are merged into the same config file. Chats keep their own MCP servers: no `--strict-mcp-config` is added.
- **Answers:** allow echoes the original input as `updatedInput`; deny carries a message the agent reads, including the owner's optional reason. For plans, "Approve, ask for each edit" leaves plan mode and asks for each later edit. "Approve, accept edits" also lets the rest of that run's file edits through without asking; commands still ask.
- **Exact rules:** "Allow for this chat/job" saves the tool plus the exact command or exact path, in memory only. Rules apply per chat, or per worker in a job (other workers still ask), and are kept until the hub closes. A later identical request passes without a dialog. No prefixes or wildcards. These can only be allowed once: commands containing pipes, redirects, `;`, `&`/`&&`, backticks, `$(`, line breaks or a delete verb (rm, del, rmdir, rd, erase, Remove-Item, ri); paths outside the work folder or containing `..`; plans; and other tools.
- **Timeouts:** Settings > Build-job workers > Approval timeout offers 2, 10 (default) or 30 minutes, or Never auto-deny. When the time runs out, the request is denied and the agent is told it timed out. Plans wait at least 30 minutes, then the agent is told to keep planning. While a request waits, the run's 30-minute idle watchdog is paused (`process::start_with_hold`).
- **Lifecycle:** Stop on a chat or worker (including the max-runtime limit) denies its pending requests before the process tree is killed. When a run's stream ends (process exit), its session closes: pending requests are denied, the token is forgotten and the config file is deleted. Quitting the app (`RunEvent::Exit`) denies everything pending and refuses new requests. Config files left behind by a crash are deleted at the next start.
- **UI:** a modal for the chat in view, with focus on Deny (or Keep planning). Esc and the close button deny; a backdrop click does nothing (new `Dialog` prop `backdropClose`). Y/A/N (S for plans) work after 600 ms, and not while the reason box has focus. A docked card with a queue count covers job workers and chats not in view, with Deny and Review only. A chat shows a "Denied (no answer)" line plus a Callout after a timeout.
- **CLI wait limit (QA 1):** Claude Code abandons an MCP tool call after about 60 s. Runs with the prompt tool get `MCP_TOOL_TIMEOUT` set from the timeout setting at spawn: the longest wait (plans: 30 min or more) plus a minute, and 24 h for "never". A timeout changed later applies to the next run.
- **Accept edits stays in the work folder (QA 2):** after "Approve, accept edits", only edits to paths inside the work folder pass; outside, `..` and drive-relative paths still ask.
- **Rules end with their owner:** deleting a chat drops its rules and denies its pending requests (`delete_chat`). Sending a chat in any mode other than Ask drops its rules. Jobs can't be deleted anywhere today; `forget_job` exists and is tested but nothing calls it yet.
- **Timed-out line (mockup e):** a compact "Denied (no answer)" row, then a Callout with Retry, Change timeout (opens Settings on the approval timeout) and Dismiss. In this app a message can only be sent when no reply is running, so Retry is enabled when the chat is idle and shows disabled with a one-line reason while it replies, during a model switch, or when the chat can't take messages. Dev mocks: `e` (can retry) and `e2` (retry unavailable). Jobs have no such line and no way to message a worker.
- **Workers:** Settings > Build-job workers gains "Ask every time". Antigravity and hub tool-loop workers can't ask, so they keep file edits.
- **Rejected / out of scope:** Auto mode and the command guard; OS notifications and taskbar flashing; routing API-loop providers (Anthropic API, Ollama, Strata, FreeLLMAPI tool loop) through the broker (not trivial: the tool loop has no permission step today); saving rules to disk; prefix rules.

## Changes
Branch `feat/T-065-approval-dialog`, PR #48 (merged 2026-12-12).
- New: `src-tauri/src/approvals/{mod.rs,server.rs,session.rs,tests.rs}`, `src/approvals/{api.ts,client.ts,devMock.ts,store.ts,describe.ts,ApprovalDialog.tsx,ApprovalHost.tsx}`.
- Changed: `providers/claude_cli.rs` (manual mode, `add_approval_tool`), `providers/process.rs` (`start_with_hold`), `orchestrator/hub_mcp.rs` (shared `serve_json_rpc`), `orchestrator/launchers.rs`, `chats/runs.rs` (`cli_start`), `store/model.rs` (`approval_timeout_minutes`), `lib.rs`, `src/App.tsx`, `src/components/ChatView.tsx`, `src/settings/*`, `src/ui/Dialog.tsx`.
- Dev mocks: `?approvals=a,c` (or `?approval=a`) in the URL, or `window.__hubApprovals.show("a")`, in dev builds (browser or `npm run tauri dev`). States: a, b, c, d, e, g. Open a Claude Code chat first so a, b, d and e belong to the chat in view.

## Verification
- `cargo test`: broker unit tests (allow, deny, reason, timeout, never, rules, unsaveable commands, cancel, shutdown, server token and contract), the CLI arg builder, and the settings default.
- `cargo test approvals::tests::live_claude_cli -- --ignored --nocapture` against the real `claude` CLI with Haiku in a temp folder: allowed Write creates the file, denied Write leaves none, and the config files are gone afterwards.
- Updated onto main after T-064: 414 Rust tests pass (6 ignored), the live Haiku test passes, frontend format, lint, typecheck and build pass. QA passed; two minor notes stay open: the path check is textual (a junction inside the work folder counts as inside after "accept edits"), and the per-run token file keeps the default Windows ACL.
- Screenshots: `brain/work/tickets/shots/T-065/`.
