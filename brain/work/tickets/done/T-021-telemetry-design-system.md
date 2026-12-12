# T-021: Telemetry brand and design system (DESIGN.md v2)

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
The UI works but looks generic, and the base components are plain: 88 `<button>`s across 18 files each carry their own Tailwind class string, and only `src/extensions/ui.tsx` shares any (BTN_PRIMARY, BTN_SECONDARY, INPUT). The native scrollbar is white on the dark theme. Goal: a complete brand and design system first (logo, colours for both themes, type, spacing, icons, charts, components, voice), approved by the owner, then a migration of the app onto it.

## Decision
- Direction "Telemetry", chosen by Oscar on 2026-12-10 over two others (A "Mission control", B "Atelier") and a rejected generic chat look. Keep v1's structure (sidebar, chat with composer at the bottom, context panel) and screen behaviour; change the look.
- Pure black canvas, Geist and Geist Mono, Newsreader only for the orchestrator's replies, blue reserved for running, fixed provider colours validated for colour-blind separation, hub-drawn interface icons replacing Tabler, official provider logos (Lobe Icons, MIT) on neutral tiles, uppercase section labels with hairline rules, stat cards and thin charts.
- Provider logos: a first pass used hub-drawn provider glyphs; Oscar rejected them on 2026-12-11 ("they must be real"), so the providers' own logos are used. Strata and FreeLLM publish none and keep a monogram.
- New logo mark: "Orbit" (a core inside a ring with one signal-blue satellite). Proposed to replace the T-017 app icon only if the owner agrees.
- Rejected: keeping Segoe UI (too close to stock Windows for the look), blue primary buttons (clash with "running").

## Plan
1. This PR, docs and assets only:
   - DESIGN.md v2 and the brand kit in `brain/design/brand/`: BRAND.md, tokens.json, the generated tokens.css, components.css, logo, icons and provider logos.
   - Guides so that every later UI change, mostly written by agents, follows the system: UI-RULES.md, COMPONENTS.md (26 components with images and props), IMPLEMENTATION.md (migration plan) and UI-REVIEW-CHECKLIST.md.
   - Reference screenshots in `mockups/`, an index in `brain/design/README.md`, a UI section in CLAUDE.md, and AGENTS.md for non-Claude agents.
2. After approval: tokens into `src/styles.css` (`@theme`), fonts bundled, `color-scheme`, shared components in `src/ui/` with an icon component, then screens migrated one PR at a time (sidebar and chat, jobs, roster, usage, extensions, settings).
3. Separate fix: chat titles in the sidebar can show a `<wake reason=…` system prefix; `chats/claude.rs` should strip it like the other wrapper tags.

## Changes
Branch `claude/project-thread-tnytok`. Files: `brain/design/**`, `CLAUDE.md` (UI section and documents table), `AGENTS.md` (new), this ticket, `brain/work/TASKS.md`.

The owner approved the proposal on PR #16 (2026-12-11), and Oscar asked to finish the design in the same PR:
- Shared Dialog, ConfirmDialog, Menu, Toast, Callout, FormField and QuotaRing in `src/ui/`; every dialog, menu, toast and notice in the app now uses them (the per-screen modal shells, popovers and toasts are gone).
- Jobs: a job list with All, Live, Done and Failed filters, and the Timeline. JobsView is split into JobList, JobMetrics, JobTimeline, TaskBoard, AgentPanel, LiveLog and a `useJobFeed` hook for the live state. A finished or failed job raises a toast on any screen.
- Home: shown by a new chat above its composer, so the chat stays the home screen. Greeting, today's tokens, 7-day API spend, tasks merged this session, recent chats; in the context panel, quota rings, the live job and the default team.
- Shared helpers in `src/lib/` (number and time formats, `useLoaded`, `useNow`), replacing three copies of the token formatter.
- Prettier (Tailwind class order plugin) and ESLint, both checked in CI; `scripts/generate-icons.mjs` regenerates the icon component.

- **Merged:** PR [#16](https://github.com/Oralino/Central-Hub/pull/16) (design system and new UI, approved by the owner) and PR [#17](https://github.com/Oralino/Central-Hub/pull/17) (dialogs, menus, toasts, Jobs timeline, Home, lint), both on 2026-12-11. Tooltip, token bars and the heatmap followed in T-042. Plan step 3 (the `<wake` prefix in chat titles) moved to T-045.

## Verification
Contrast checked for every text ink on its surface in both themes (WCAG AA). Provider palette run through a colour-vision check (lightness band, chroma floor, protan/deutan/tritan separation) on the dark card surface and on white. Components rendered and looked at in dark.
