# T-067: One browser tab: dev servers and agent-driven pages

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
A web browser inside the artifacts panel that the owner and the chat's agent both use: Claude and the local models (which run through Claude Code) in this ticket; Antigravity is open (see Decision).

## Decision
- **Real engine, not an iframe:** a WebView2 child webview (Tauri `unstable` multiwebview feature) laid over the panel body; the panel reports where the body is on every resize, tab switch and window resize. An iframe was rejected: many sites refuse framing and the hub could not read or act on the page.
- **Agent control:** a localhost Streamable-HTTP MCP server (`hub-browser`, random bearer token, started with the app) reusing the job MCP server's HTTP helpers. Chat commands for Claude Code get `--mcp-config <file> --allowedTools mcp__hub-browser` from `add_chat_tools`. Tools: navigate, read, click, type, scroll, back. Elements are numbered by a script that tags them `data-hub-i`; results come back as text. Page JS runs through WebView2 `ExecuteScript` (already a dependency), so no page can call back into the hub.
- **Safety:** http and https only (also on in-page navigation and new windows); the capability covers only the `main` window so pages get no Tauri IPC; tool output labels page text as untrusted. Tools are pre-approved because everything the agent does shows in the panel.
- **Antigravity:** its CLI has no per-process MCP flag, so for each reply the hub adds `hub-browser` to `<chat folder>/.agents/mcp_config.json` (the file job workers use) and puts it back afterwards: an owner's file is merged and restored byte for byte, a new one deleted, a file that isn't JSON left alone. The guard rides in the run's line parser, so it ends with the run; a crash's leftovers are restored at the next launch from a list in the data folder. The global `~/.gemini` config is never touched. While a reply runs the file holds that run's token, so it shows in `git status` of the folder. Owner decision (2026-12-12): the silent write is fine. As the confirmation step, it only happens after the owner has opened a browser panel in the session (`browser::OPENED`); before that no project folder is touched.
- **Overlays:** the native webview draws above hub UI, so while a dialog, menu, listbox or toast is open the panel takes a still of the page (WebView2 `CapturePreview`), hides the webview and shows the still, then swaps back.
- **Screenshots:** `browser_screenshot` returns the same capture as an MCP image.
- **Downloads:** saved to the Downloads folder under a free name (never overwriting), with a toast.
- **Left out on purpose:** one browser per app; file uploads by the agent (it would let a page-steered agent send arbitrary local files; the owner can still upload by hand).

## Changes
Branch `feat/T-065-unified-browser` (PR #51). Renumbered from T-065 on 2026-12-12: main already has T-065 for approvals.
- Core: `src-tauri/src/browser/` (`mod.rs`, `mcp.rs`, `scripts.rs`, `capture.rs`, `agy.rs`), `chats/runs.rs` (Antigravity guard), `Cargo.toml` (`windows` for the capture stream), `lib.rs`, `providers/claude_cli.rs`, `orchestrator/hub_mcp.rs` (helpers made `pub(crate)`), `Cargo.toml` (`unstable`).
- UI: `src/artifacts/BrowserArtifact.tsx`, `browserEvents.ts`, store, panel, api, dev mock, Artifacts menu; icons `globe`, `arrow-left`, `arrow-right`.

## Verification
- `cargo test`, clippy, fmt, eslint: clean. Unit tests cover address parsing and scheme refusal.
- Run in `tauri dev` with the real MCP server: tools/list, 401 without the token, `browser_navigate` (panel opens by itself), `browser_read` and `browser_click` (followed a link to iana.org) all worked; example.com rendered in the panel.
- Code review fixes: webview-exists check before a page counts as open; open/close serialised and the close deferred on remount; no double navigation on a freshly created browser; loading reset on a failed navigation; exact loopback host test; password values not read; one agent call at a time.
- Added later: unit tests for the Antigravity config guard (merge, restore, shared runs, non-JSON) and base64; live `browser_screenshot` returned the page as a PNG.
- Not yet run: the overlay swap on screen, an Antigravity chat, from a real Claude Code chat (flags come from `add_chat_tools`), the packaged build, RAM with the browser open.
- Known, left for the owner: the agent may navigate to localhost and other local services (needed for testing dev servers).

## Merged with T-066's browser preview (2026-12-12)
One "Browser" tab replaces the separate preview. Decision (owner approved the mockup `brain/design/mockups/unified-browser.png`): dev servers open directly in the native webview, so T-066's loopback proxy and iframe were removed (the port detection and the live-component sandbox stay). Dev tools (Console, Network, Elements, picker) come from `browser/devtools.js`, an initialization script that queues events; the panel drains the queue every 0.7 s. Device sizes are a narrower, centred webview. The agent strip shows each step with Pause agent / Resume / Take over (pausing holds the agent's next tool call; typing in the address bar or clicking the page also pauses). Verified live through WebView2's debugging port: console, network, picker, device sizes, agent click/type/read, pause and resume. Not verified: overlay stills with dev tools open, a real Claude or Antigravity chat, the packaged build.
