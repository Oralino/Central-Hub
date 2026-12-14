# T-096: Model menu gets an API tab

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-13 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
Anthropic API and OpenAI API were listed under the Local tab, but they are hosted and paid per token. The model menu now has three tabs: Model (Claude Code, Antigravity), Local (Ollama, Strata) and API (Anthropic API, OpenAI API, FreeLLM).

## Decision
Mockup approved 2026-12-13: `brain/design/mockups/model-menu-api-move-proposal.html`. FreeLLM goes under API because it is hosted. Each tab's search covers only its own providers. Only the menu grouping changes; chat storage, picking and options are untouched.

## Changes
`src/components/ModelControl.tsx`. Branch `feat/T-096-model-menu-api-tab`.

## Verification
typecheck, lint, format check.
