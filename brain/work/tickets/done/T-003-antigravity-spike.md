# T-003: Spike: how to drive Antigravity

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-09 · **Closed:** 2026-12-09
- **GitHub Issue:** -

## Summary
Find a way for the hub to send tasks to Antigravity: a scriptable interface if one exists, otherwise desktop automation.

## Decision
Use Antigravity's own headless CLI, `agy` (v1.5.27, installed with the app at `~\.gemini\bin\agy.exe`). The app folder itself has no CLI, which is why the first check missed it.
- Print mode: `agy -p "<task>" --output-format stream-json --model <id> --effort <level> --mode <accept-edits|auto|plan>`, run in the worker's worktree.
- `agy acp` starts an Agent Client Protocol stdio server; an option for long multi-turn sessions, to decide when building the adapter.
- `agy models` lists models (Gemini 4 Neon/Carbon/Hydrogen, Gemini orchestrators, Claude Opus/Sonnet 5.5); `agy usage` shows 5-hour and weekly quota.

Rejected: desktop automation of the Antigravity window (fragile, slow, can't report usage). Not needed now.

## Changes
`brain/engineering/ARCHITECTURE.md` (Provider endpoints), `brain/product/REQUIREMENTS.md` (provider table). Branch `spike/T-003-T-004`. Commits: `git log --grep=T-003`.

## Verification
- `agy --help`, `agy help acp`, `agy models`, `agy usage` run read-only.
- One test prompt in an empty scratch folder (`--model gemini-4-carbon-low --mode plan --output-format stream-json`): exit 0, events `init` → `step_update` (text deltas, a tool step, per-step usage) → `result` with status SUCCESS and total usage. About 23k input tokens of base prompt per run.
