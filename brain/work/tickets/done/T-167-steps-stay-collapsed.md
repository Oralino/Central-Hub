# T-167: The steps list reopens after the owner collapses it

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-24 · **Closed:** 2026-12-24
- **GitHub Issue:** -

## Summary
A collapsed steps list opened again when the reply finished, on every new turn and after switching chats. On finishing, the reopened list also pushed the view up, off the end of the answer.

## Cause
`ReplyFold` kept the choice in component state, dropped it when `running` changed, and opened the running and newest folds by default.

## Decision
Remember the choice: collapsing a fold that opens by itself (running or newest reply) keeps those closed in every chat and after a restart, until the owner opens one. Older replies' folds don't change the setting. The Tasks box is unchanged.

## Changes
`src/chats/foldPreference.ts` (new), `src/ui/ReplyFold.tsx`, `tests/chats/foldPreference.test.ts`, `brain/design/COMPONENTS.md`. Branch `fix/T-167-steps-stay-collapsed`. PR https://github.com/Oralino/Central-Hub/pull/156. Screenshots: `T-167-img/`. Numbered T-157 in its first commit; renumbered because `main` had taken that id.

## Verification
- Reproduced before the fix in the browser mock: the fold reopened on finish and the view ended 172px short of the end.
- Dev app, a Haiku test chat in an empty scratch folder: collapsed mid-reply, it stayed closed when the reply ended, view at the end; a second reply finished while another chat was open, still closed; other chats' newest folds closed too; an older fold opened and closed without changing the setting; closed after a page reload; opening the newest one cleared the setting. The test chat was deleted.
- After merging `main` (0.1.11): `typecheck`, `lint`, `format:check`, `npm test` (188 passed), `build`: pass; collapse rechecked in the dev app and the browser mock. No Rust change, cargo checks not run.
- Review: by the lead, as the chat's team was switched off; nothing found.
- Not tested: light theme, narrow window, the packaged installer.
