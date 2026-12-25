# T-164: A refused request to Central's local servers can end in a connection reset

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-24, **Closed:** 2026-12-24
- **GitHub Issue:** -

## Summary
Found while running the Rust tests for T-161. `the_agent_check_answers_over_http_for_a_known_run_only` (`src-tauri/src/subagents/tests.rs`) failed with "An existing connection was forcibly closed by the remote host" (10054), then once in 40 runs on its own. It can turn CI red without a reason.

## Cause
The servers answer a refused request (401, 404, 405, 413 or 400) after its header and closed the connection with the body still unread. Windows then resets the connection, and a client that hasn't read the answer yet loses it. Proven with a client that sends its body after the refusal: it failed every time.

## Decision
- **A refusal ends with `close_cleanly`:** say that nothing more comes, then throw away what still arrives until the client closes, for one second at most. Nothing is kept, so a client without a token can't fill the memory.
- One `refuse` function for the hub's servers instead of two copies of the same list. The browser tools' server now uses the shared texts; the status codes are the same.
- **Not changed:** the 503 when too many clients are connected. It is sent from the loop that accepts connections, and waiting there would hold up everyone.
- Rejected: repeating the test when it fails, since real clients can lose the answer too.

## Changes
Branch `feat/T-161-jobs-redesign`, PR [#153](https://github.com/Oralino/Central-Hub/pull/153), so its CI runs with the fix.
- `src-tauri/src/orchestrator/hub_mcp.rs`: `refuse`, `close_cleanly` reads until the end; used for the hub tools, approvals and team tools.
- `src-tauri/src/browser/mcp.rs` and `src-tauri/src/providers/ollama_relay.rs` use them too.

## Verification
- Two new tests, `a_refused_request_gets_its_answer_while_it_still_sends` for the hub's servers and for the relay. The first failed before the fix (10053).
- The test that failed about 1 time in 40 passed 300 of 300 runs, six at a time. All 1119 Rust tests, clippy and `cargo fmt` pass; after one last small change (an interrupted read is tried again) only the 50 tests of these servers ran again.
- Dev app: 20 refused requests with a 256 KB body, sent to the one local server it had open, all got their 401. The other servers are covered by the tests only.
- Independent review (codex-qa): three findings, one fixed, one kept on purpose (the 503), one harmless (texts).
