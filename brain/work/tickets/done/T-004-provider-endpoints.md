# T-004: Check Ollama, Strata and Codex endpoints

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-09 · **Closed:** 2026-12-09
- **GitHub Issue:** -

## Summary
Confirm which endpoints Ollama and Strata expose, whether Claude Code can use them as harness A, and how the Codex CLI runs headless.

## Decision
- **Ollama 0.40.19:** Anthropic Messages API at `/v1/messages` and OpenAI API at `/v1`, plus native `/api/*`. Claude Code works against it (`ollama launch claude` is an official integration). The server is not always running, so the hub checks `/api/version` and can start it.
- **Strata:** Anthropic Messages API at `http://127.0.0.1:8080` (Claude Code tested by Strata) and OpenAI Responses API at `/v1` (Codex tested). `strata connect <harness> --output json` gives the exact env vars and limits for the running launch; the hub reads that instead of hard-coding.
- **Codex CLI (not installed):** `codex exec --json` streams JSONL (`thread.started`, `turn.started`, `turn.completed` with token usage, `turn.failed`, `item.*`, `error`). Flags and ChatGPT-plan sign-in to verify after install.
- **Rule:** provider settings go only into each worker process's environment. Never `strata connect --write` or edits to `~/.claude/settings.json` / `~/.codex/config.toml`, which would change the owner's own tools.

## Changes
`brain/engineering/ARCHITECTURE.md` (Provider endpoints, limits). Branch `spike/T-003-T-004`. Commits: `git log --grep=T-004`.

## Verification
- Started `ollama serve` briefly: `/api/version` 0.40.19; `POST /v1/messages` with an unknown model returned an Anthropic-format `not_found_error`; `/v1/models` listed the local models. Stopped the server afterwards (it was not running before).
- `strata connect claude-code --output json` and `strata connect codex --output json` (read-only, key masked).
- Codex from the official docs: https://developers.openai.com/codex/noninteractive
