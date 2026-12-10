# T-002: Draft DESIGN.md with UI mockups

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-09 · **Closed:** 2026-12-09
- **GitHub Issue:** -

## Summary
Set the visual direction for the MVP screens and record it in DESIGN.md, with mockups approved by the owner before any UI code.

## Decision
- Chat-first app: the main screen is a chat with the assistant (the orchestrator), like Claude Desktop, with model and thinking pickers per chat. Added by the owner after mockup v1, which was job-first.
- Sidebar with project folders holding chats, like Claude Desktop; a project links to a code folder (owner request after v2).
- Project instructions are the folder's own CLAUDE.md / AGENTS.md / GEMINI.md / .agents/rules; when none exist the hub offers to write one with the assistant or import one (owner decision).
- Colour means provider or status only; the assistant speaks in serif. Theme follows Windows light/dark.
- Rejected: job dashboard as home (v1), and a separate project-instructions box inside the hub (duplicates CLAUDE.md).

## Changes
`brain/design/DESIGN.md` (new content), `brain/product/REQUIREMENTS.md` (chat window, project folders, project instructions). Branch `feat/T-002-design`. Commits: `git log --grep=T-002`.

## Verification
Owner reviewed mockups v1, v2, v3 and the missing-instructions panel in chat and approved writing DESIGN.md. Colour pairs checked with a WCAG contrast script: all text pairs 5.0:1 or higher.
