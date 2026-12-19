# T-119: The reply fold can only be closed from its top, and long folds bury their progress texts

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
After T-116 the newest reply's fold stays open and lists every step, so it grows long. To fold it, the owner had to scroll all the way back up to its header. The Working row's button and the fold's header were both called "Steps so far". And the progress texts between steps were lost among dozens of step rows.

## Decision
Owner chose option A from `brain/design/mockups/fold-controls-proposal.html`, refined in `brain/design/mockups/fold-a-live.html`, on 2026-12-15, for both the official and the private build:
- While the fold is open its header sticks to the top of the chat, and a "Collapse steps" button at the end of the body closes it. Collapsing from the bottom scrolls so the closed header lands where the button was, and focuses it.
- Each progress text or thought heads a section with the steps after it, up to the next text. **Every section starts folded** (owner), including the one being worked on, and shows a count ("2 commands · 1 file") with a spinner while one of its steps runs. Steps before the first text stay listed. A text with no steps after it has no chevron.
- The Working row's button is renamed "Jump to steps". It shows only once the reply has taken 5 steps (owner: "not at the start") and only while the fold is open (owner: folded, its header right above the Working row already opens it).
Rejected: a clickable side rule (option B) and a floating pill with an end cap (option C), both in the proposal mockup; the other button names ("Show steps", "Back to the steps").

## Changes
- Merged in PR #111, #112 (2026-12-15).
Branch `fix/T-119-fold-controls`, PR https://github.com/Oralino/Central-Hub/pull/112. Commits: `52d8fe7` feat: fold the reply's steps from the bottom and by section (T-119); `dd6b0fa` docs: add T-119 screenshots from the dev app (T-119). Also merged into the private build.
- `src/ui/ReplyFold.tsx`: sticky header, "Collapse steps", `FoldSection`, `onOpenChange`.
- `src/chats/foldSections.ts` (new): grouping and the count line; `tests/chats/foldSections.test.ts`.
- `src/components/ActivityTrail.tsx`: step `noun` for the count; "Jump to steps" and when it shows.
- `src/components/ChatView.tsx`: the newest fold's open state reaches the Working row; scroll events are ignored while "Jump to steps" scrolls (see Verification).
- `brain/design/COMPONENTS.md` (ReplyFold, Working row), mockups, screenshots `brain/design/evidence/T-119-*.png`.

## Verification
- Checks: typecheck, lint, format, 71 JS tests (3 new). No Rust changed.
- Dev app (`npm run dev:debug`, `cdp.mjs`):
  - A saved Claude Code chat with 36 steps: sections folded with counts; the header stayed pinned while scrolling through the fold; "Collapse steps" (real click) closed it with the header landing where the button was, focused.
  - Live runs on Haiku 5.5 in a throwaway Claude Code chat in a scratch folder (8 to 11 file reads with a progress text between): sections arrived folded, counts and the running spinner updated; "Jump to steps" stayed hidden until the 5th step, also in a new reply while the previous reply's fold was open; folding the fold hid it, reopening brought it back; it went away when the reply ended.
  - Found and fixed: "Jump to steps" did not stay at the steps while the reply streamed. Its smooth scroll's first events were still near the end, which turned following back on (`onFeedScroll`), and the next streamed word pulled the view down. A first fix (stop following on any upward move) broke following: the follow scroll itself moves up 23 px from the very bottom. Final fix: scroll events are ignored until the jump's scroll ends (`scrollend`, or 1.5 s). Re-tested: the fold's top stayed put over 6 s of streaming, also after a double click; following held through a whole run otherwise.
- QA (`qa-checker`): all passed.
- Review (`code-reviewer`): 8 findings. Fixed: the "fold open" state could outlive the newest fold (now reports closed on unmount or when it stops being newest); the scroll-follow regression above; an empty progress text as a section header now reads "Update". Re-review of the fixes: no bug; fixed a second "Jump to steps" click ending the first one's ignore window early. Kept: steps before the first text stay listed (as in the mockup); section open state keyed by position (items only append); `-top-6` tied to the transcript's `pt-6`/`py-6` (commented).
- Not tested: light theme, a narrow window, Codex and Antigravity replies (same fold component), reduced motion.
