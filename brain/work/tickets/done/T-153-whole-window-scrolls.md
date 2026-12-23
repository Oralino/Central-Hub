# T-153: The whole window gets a scrollbar while a subagent works

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-23 · **Closed:** 2026-12-23
- **GitHub Issue:** -

## Summary
A scrollbar appeared for the whole app and everything could be scrolled away. It came while a subagent was working and went when it finished (owner, in 0.1.7).

## Cause
Screen-reader labels (`sr-only`) are positioned absolutely. The panel's scrolling list was not their positioning parent, the panel around it was, so labels below the visible part of the list counted as content of the window. A working subagent opens the Team row by itself, which adds such a label ("Open subagent:") and makes the list longer.

## Decision
Two fixes, each enough on its own:
- `#root` clips its overflow: the window never scrolls as a whole, only its areas do.
- The panel's scrolling list is the positioning parent of what is in it.

## Changes
Pull request: https://github.com/Oralino/Central-Hub/pull/145

`src/styles.css`, `src/components/SidePanel.tsx`. Branch `feat/T-151-side-panel`.

## Verification
Browser mock, a chat with working subagents and changed files: 284px of extra window scroll without the fixes, 0 with both and with either one alone. In the dev app the window doesn't scroll with every section open. Not reproduced in the released 0.1.7 itself; its Activity panel is built the same way.

## Closed
Merged in [PR 145](https://github.com/Oralino/Central-Hub/pull/145). Commits:
- `736a05e` fix: keep the window from scrolling as a whole (T-153)
