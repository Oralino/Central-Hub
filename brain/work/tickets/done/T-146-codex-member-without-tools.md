# T-146: A Codex member sometimes says it has no tools

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
A Codex member (GPT-6-Luna) at Low effort sometimes answers at once that it can't read files here, without one tool step, so its work never happens. Seen in 5 of 6 runs at Low (four QA runs of six-file tasks and one of two with a small task) in the T-144 live tests, and once on 2026-12-22 before T-144. The same small task at High used its tools both times.

## Cause
Not known. The tools are there (the other members of the same run used them), so it looks like the model giving up at Low effort. QA without an effort of its own defaults to Low (`subagents::default_effort`).

## Decision
Closed by the owner on 2026-12-28 without a code change. Not re-tested, so it may still happen; reopen if it does. Ideas that were not tried: say in the brief which tool reads files, or default Codex QA to Medium.
