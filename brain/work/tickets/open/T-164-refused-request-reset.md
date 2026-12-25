# T-164: A refused request to Central's local servers can end in a connection reset

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-24, **Closed:** -
- **GitHub Issue:** -

## Summary
Found while running the Rust tests for T-161. `the_agent_check_answers_over_http_for_a_known_run_only` (`src-tauri/src/subagents/tests.rs`) failed with "An existing connection was forcibly closed by the remote host" (10054), then once in 40 runs on its own. It can turn CI red without a reason.

## Cause
Likely: `serve_json_rpc_streaming` (`src-tauri/src/orchestrator/hub_mcp.rs`) answers 401 as soon as it has read the header and closes the connection. With the body still unread, Windows resets the connection, and the client can lose the answer. Not proven yet with a test that fails every time.

## Decision
Open. Likely: read the rest of the body, up to a limit, before closing.

## Changes
-

## Verification
-
