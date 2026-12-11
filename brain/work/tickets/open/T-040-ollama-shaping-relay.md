# T-040: Shaping relay so Claude Code tools work on Ollama models

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-11 · **Closed:** -
- **GitHub Issue:** -

## Summary
Claude Code pointed straight at Ollama (T-034) fails on Qwen models. The chat template rejects the requests as Claude Code sends them: "System message must be at the beginning", Ollama 500. Claude Code sends its system prompt as several blocks, Ollama turns each into its own system message, and Qwen's template allows only one, first. The owner chose (2026-12-11) a small relay in the hub between Claude Code and Ollama that reshapes each request. Until it lands, Ollama models offer only Plain chat ("Coming soon for Ollama models." in the Engine picker). Always-hard areas: a local server the hub runs, streaming, and process lifecycle (no orphan listener).

## Decision (proposed)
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

## Changes
- Planned: `src-tauri/src/providers/ollama_relay.rs` (server, shaping, tests with recorded Claude Code bodies), `claude_backend.rs` (Ollama base URL is the relay), `chats/runs.rs` (engines), `ARCHITECTURE.md`, `WALKTHROUGH.md`.

## Verification
- Planned: unit tests on shaping (fixtures from a real Claude Code request, with no secrets); the T-034 real test on `qwen38-27b-64k` returns the secret word, then a Continue; streaming arrives token by token; stopping a chat closes the relay's upstream request; `code-reviewer` and `qa-checker`.
