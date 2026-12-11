# Agent instructions

Central Hub's project rules live in [CLAUDE.md](CLAUDE.md); they apply to every coding agent working in this repository (Claude Code, Antigravity, Codex, Ollama-backed workers and others). Read it first.

## Writing UI
Before changing anything under `src/` that renders UI, read [brain/design/UI-RULES.md](brain/design/UI-RULES.md). In short:
- Use the components in `src/ui/` ([catalogue](brain/design/COMPONENTS.md)) and design tokens only. No raw hex colours, Tailwind palette colours, arbitrary values, hand-rolled buttons or other icon libraries.
- Blue means running. State colours always come with an icon or word. Providers are shown with their official logos.
- Match the reference screens in [brain/design/mockups/](brain/design/mockups/).
- Paste the ticked [UI review checklist](brain/design/UI-REVIEW-CHECKLIST.md) and screenshots into the pull request.
