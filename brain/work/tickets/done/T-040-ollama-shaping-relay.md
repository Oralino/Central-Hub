# T-040: Shaping relay so Claude Code tools work on Ollama models

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
Claude Code pointed straight at Ollama (T-034) fails on Qwen models. The chat template rejects the requests as Claude Code sends them: "System message must be at the beginning", Ollama 500. Claude Code sends its system prompt as several blocks, Ollama turns each into its own system message, and Qwen's template allows only one, first. The owner chose (2026-12-11) a small relay in the hub between Claude Code and Ollama that reshapes each request. Until it lands, Ollama models offer only Plain chat ("Coming soon for Ollama models." in the Engine picker). Always-hard areas: a local server the hub runs, streaming, and process lifecycle (no orphan listener).

## Decision
- **Rules:** the same reshaping as the owner's Agent Progress Mod (`team-progress/hooks/ollama/request.ts`, `shapeForOllama`), which is proven against these models:
  - system blocks joined into one string, and system messages inside the conversation folded into it;
  - the billing block removed (it breaks Ollama's prefix cache);
  - Claude-only fields removed (`metadata`, `data_flow`, `diagnostics`, `context_management`);
  - only tools with an `input_schema` kept (web search handled as the mod does).
- **Shape:**
  - One relay per hub, on `127.0.0.1` with a random port, started when the first Ollama tools chat starts and stopped with the hub.
  - Claude Code's `ANTHROPIC_BASE_URL` points at the relay; the relay forwards to Ollama's `/v1/messages` and streams the SSE answer back unchanged.
  - Only `POST /v1/messages` (and `count_tokens`, if Claude Code asks for it) is relayed; anything else gets a 404.
  - Bound to loopback only, and it accepts requests carrying the per-run token the hub gives the child.
- **Then:** `local_sources` gives Ollama both engines again, and T-034's real test (the NOTE.txt chat, three runs so far) runs again.
- **Rejected:** changing the owner's mod (it only shapes its own routed agents, and the hub's sessions are marked as launcher sessions so it leaves them alone); patching Ollama.

- **As built (2026-12-11):**
  - A raw byte relay. It reads the request, shapes the JSON, writes one HTTP/1.1 request to Ollama (`Connection: close`) and copies Ollama's response bytes back as they arrive. Headers, chunked framing and SSE are untouched, so no SSE parser is needed.
  - It forwards only `anthropic-version`, `anthropic-beta` and `accept`; the token never reaches Ollama.
  - Each child gets its own token, valid until the hub exits, and tokens are never logged. Ollama itself is open on loopback, so the token keeps other local programs off the relay rather than off Ollama.
  - The relay is a thread of the hub, not a process, so it can't outlive the hub.
  - `thinking` is dropped, as the mod does. `output_config.effort` stays, since `apply` already pins `--effort medium` (T-034).
  - **Found in the real test:** the mod (0.10.0) leaves a session alone only when `CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST=1` and `ANTHROPIC_BASE_URL` has the same origin as `OLLAMA_HOST` (`isLauncherSession`). So `OLLAMA_HOST` is the relay's address too. Without that, the mod denied the request: "is an Ollama model but Ollama could not be used".
  - Build-job workers on Ollama go through `apply` as well, so they use the relay too.

## Changes
- Branch `feat/T-040-ollama-relay`, PR #27 (https://github.com/Oralino/Central-Hub/pull/27), merged as `b3e491d`. Commits: `68fa704` feat: shaping relay so Claude Code tools work on Ollama models (T-040); `cfa9c59` docs: add the Engine picker screenshot for T-040 (T-040).
- `src-tauri/src/providers/ollama_relay.rs` (new): `Relay`, `endpoint`, `shape`, and 9 tests:
  - shaping on a body shaped like Claude Code's;
  - refusals, and a bad token refused before the body is read;
  - a stream copied back unchanged, with the token not forwarded;
  - a closed client closing the upstream request;
  - one shared relay with a new token per call, replaced when its thread dies.
- `providers/claude_backend.rs`: Ollama children get the relay URL and their own token, with `OLLAMA_HOST` set to the relay.
- `chats/runs.rs`: Ollama offers both engines again.
- `orchestrator/hub_mcp.rs`: `generate_hex_token`, `constant_time_eq` and `find_header_end` are now `pub(crate)` so the relay can share them.
- `src/chats/devMock.ts` and `api.ts`: the mock offers both engines, and the "Coming soon" note is gone.
- `ARCHITECTURE.md`.

## Verification
- `cargo test`: 280 passed (16 more full runs were clean). One run failed while `tauri dev` was rebuilding at the same moment, and its output didn't name the test. `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` are clean.
- Real app (`tauri dev`, driven over the debug port 9223), Ollama `qwen38-27b-64k`, a throwaway folder with NOTE.txt, Plan mode:
  - Run 1, before the `OLLAMA_HOST` fix: denied by the mod, as described above.
  - Run 2: Claude Code called `Read` on NOTE.txt and answered "The secret word in `NOTE.txt` is **LIGHTHOUSE-42**." It took 45 s from cold, and Ollama's prefix cache served 22.8k of 23k input tokens.
  - Continue in the same session: the reply streamed as about 130 text deltas, with the first token 21 s after send (the model had unloaded) and the rest within 3 s.
  - Stop during a long reply: `cancelled` within 0.3 s, and GPU use dropped from 97% to 3% within 2 s, so Ollama stopped generating.
  - The Engine picker on an Ollama model offers "Claude Code tools" and "Plain chat" (screenshot: `../shots/T-040/engine-ollama.png`).
- **`code-reviewer`:** nothing blocking. Fixed after the review:
  - the token, path and method are checked before any of the body is read, and the body grows as it arrives instead of reserving the declared length (stops a 32 × 32 MiB memory hold);
  - reading a request has one overall 30 s deadline (408), not 30 s per read;
  - handler threads use `Builder::spawn`, a drop guard frees each connection slot, and `endpoint` replaces a relay whose accept thread died.
  - The NOTE.txt chat was rerun after these fixes and passed (34 s).
- **`qa-checker`:** typecheck, lint, format check, build and the secret, leftovers and attribution scans all pass.

## Known limits
- A child's Bash tool inherits `OLLAMA_HOST` (the relay), so an agent running `ollama list` gets a 401 from the relay instead of Ollama. This is the price of the mod's launcher check.
- Tokens stay valid until the hub exits; they aren't revoked when the child ends.
- The disconnect watcher starts once the body has been sent upstream, so a client that leaves during that write is noticed when the write ends.
- `count_tokens` is forwarded; if Ollama doesn't serve it, Claude Code gets Ollama's 404.
