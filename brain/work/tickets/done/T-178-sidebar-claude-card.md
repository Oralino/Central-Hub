# T-178: Explore and Claude artifacts in a card of their own

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
Explore and Claude artifacts are pages from claude.ai, but sat among Central's own pages in the sidebar.

## Decision
They get their own sidebar box between Central's pages and Projects, titled "From Claude" with the same `SectionHeader` as Projects (owner, from a mockup, 2026-12-26). In themes without a background, where boxes aren't drawn, the title's line separates them.

## Changes
Branch `fix/T-176-keep-unmerged-work`. `src/components/Sidebar.tsx`, `DESIGN.md`. PR #164 (merged). Commits: 51afa23 "feat: give Claude's own pages their own sidebar card (T-178)".

## Verification
- Dev app over the debug port: Explore, Claude artifacts and Usage open and show as current; the title lines up with Projects; at 600px height every box still fits and Projects scrolls. Seen in a theme with a background and in Charcoal without one.
- Lint, typecheck, format and frontend tests pass. Review by Codex (GPT-6-Luna): no findings.
- Not tested: light theme.
