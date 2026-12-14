# T-097 QA report

Scope: branch `feat/T-097-chat-declutter`, worktree `D:\Projects\_worktrees\ch-T-097-chat-declutter`. No code was edited or committed. Dev mock at http://localhost:5198/ (Vite restarted once mid-run; the mock's chat state was reset by that restart and by page reloads).
Screenshots: `D:\Projects\_worktrees\ch-T-097-chat-declutter\brain\work\tickets\shots\T-097\qa\` (qa-a … qa-m).

## Automated checks
- `npm run typecheck`: exit 0, no errors.
- `npm run lint`: exit 0, no errors.
- `npm run format:check`: "All matched files use Prettier code style!"
- `npm test`: 66 pass, 0 fail.
- `npm run build`: built in 576 ms (only INEFFECTIVE_DYNAMIC_IMPORT warnings, which are not from T-097).

## Results (a to m)

a. **PASS.** Chat A had the bar open. The new chat B, which has edits, started hidden: `.hub-bar` transform `matrix(1,0,0,1,0,53)`, lip at 0. Evidence: qa-d, DOM values.

b. **FAIL.** Opened the bar in chat A, switched to chat B, then back to A (sidebar Chats list). After each switch the DOM has **0** `.hub-bar` and **0** `.hub-lip` elements, while the Outputs panel still says "4 files". Waited 4 s extra; still absent. Also B had no bar after the switch to it. Steps: send "please edit the cart files", open the lip, New chat, send an edit, then click A or B in the Chats list. Expected: each chat's bar comes back in its saved open/closed state. Actual: no bar and no lip in either chat. Evidence: qa-e, qa-f. Possible cause: the file list is built from live run events and not rebuilt when a chat is re-selected. The mock may contribute; the owner should confirm.

c. **PASS.** With the bar hidden, a new edit in chat B gave the lip a `span.run-dot` with aria-label "New edits". A 6 s rAF sample showed the bar stayed at translate 53 the whole time. Caveat: the lip first showed "4 files" with no numbers and only later "4 files +59 −14", because line counts load after the reply. Evidence: qa-d, DOM samples.

d. **PARTIAL.**
   - The file list toggle opens and closes (4 rows). **PASS.**
   - Clicking `src/queue/retry.rs` opened the side panel on that file (tab "retry.rs"). **PASS.** Evidence: qa-h.
   - Review opened the "Changes · acme-shop" panel, which lists **6 files, +60 −20**. The bar says **4 files, +59 −14**. The two counts disagree (see bug 2). Evidence: qa-i.
   - Previews menu: **NOT TESTABLE.** The mock never starts a dev server and never edits a component `.tsx` file, so the Previews control (single or menu) never appears.

e. **PASS, with one FAIL item.** Sampled per animation frame with requestAnimationFrame for both directions.
   - Both bar and lip move only on y; x stayed 0 in every sample. **PASS.**
   - The message box top stayed at **1082.2 px** in every sample, in both open and hide. **PASS.**
   - Open: the lip drops from 0 to 34 while the bar rises from 53 to 0 (small overshoot to -3.5), then settles. The first-edit reveal (lip rising from 34 to 0 with -2.2 overshoot) also checked.
   - Hide: the bar goes 0 to 53 from about 680 ms. The lip starts rising at about **889 ms**, when the bar is at 32 of 53, and reaches 0 at about 1076 ms.
   - **FAIL (minor):** the spec says "the lip waits for the bar to go before rising". The lip starts about 90 ms before the bar lands, so the two motions overlap.

f. **NOT TESTABLE.** Set permissions to "Ask every time" and sent an edit prompt. The mock's `refused` event (ask mode, Bash) does not render any visible approval card or "Allowed N commands" row: no approval text was found in the DOM. Evidence: qa-j and qa-l.

g. **PASS.**
   - While running: fold open with a live status row ("Working… 0:10", "Reading ChatView.tsx") and the live thought. Evidence: qa-b (earlier run).
   - When done: one closed row "Worked for 14s · Thought 7s · Edited 4 files · Read 1 file · Ran 2 commands · peak 368 MB RAM", outside the answer. Click opens it (aria-expanded true, thought shown) and a second click closes it (aria-expanded false). Evidence: DOM.

h. **NOT TESTABLE (reload).** After a page reload the mock's chats are gone (the chat list stays empty even after the Refresh button), so a finished chat cannot be reopened after reload here.
   - Partial evidence, in-session: when chat B was re-selected, its first reply's fold had lost its detail and read only "Thought 7s", with no duplicate rows and the answer kept. See bug 3. Evidence: qa-f.

i. **PASS.**
   - Failure: prompt "please fail the build" ends with "Failed: Claude Code stopped (exit code 1): No conversation found. Send the message again to retry." as its own paragraph outside the fold. Evidence: qa-m (DOM and screenshot).
   - Stop: prompt "please explain the router", Stop pressed at 2 s. Result: "Stopped. Everything Claude Code started for this reply was closed." as its own paragraph outside the fold; the composer returned to Send. DOM values.

j. **PARTIAL PASS.**
   - Hidden bar: `inert` ancestor present and bar buttons have no reachable focus. Shift+Tab from the lip skipped the hidden bar and reached the fold row. **PASS.**
   - Shown bar: Shift+Tab from the composer reached "Hide changed files"; Enter on it hid the bar. **PASS.**
   - Lip: Enter on the lip opened the bar. **PASS.**
   - Fold row: Space opened it (aria-expanded true), Enter closed it (false). **PASS.**
   - Not verified: a plain Tab press landing on the lip (I focused it by script and used Shift+Tab from elsewhere).

k. **PASS.** `emulateMedia({reducedMotion:'reduce'})`: `matchMedia` true; computed `transition-duration` 0s, property none. A sampled hide and show each switched in one frame (bar 0 to 53 at 3 ms, lip 0 to 34 at 839 ms), with no intermediate values. Evidence: DOM samples.

l. **PASS.** A chat with no edits ("please fail the build" and "please explain the router") has 0 `.hub-bar` and 0 `.hub-lip` in the DOM. Evidence: qa-m and DOM counts.

m. **PASS.** Console over the whole session: only the favicon.ico 404 (expected). 0 warnings, no React warnings, no other errors.

## Other bugs noticed (ranked by user impact)
1. **Check b:** the changed-files bar and lip disappear every time the user switches chats, even though the chat still has its edits (Outputs "4 files"). This is the most visible problem found.
2. **Review count mismatch:** the bar says "4 files +59 −14", Review opens "6 files +60 −20". Users will read this as a bug. The owner should decide whether Review is the whole git working tree, and make the labels say so.
3. **Fold detail loss on rebuild:** after a second reply, the first reply's fold reads only "Thought 7s". The "Edited 4 files · Read 1 file · Ran 2 commands" summary disappears when the chat is rebuilt from history. The mock stores no tool events, so this may be mock-only; confirm with the real backend.
4. **Hidden-state chat id reuse (mock-only, probably):** after the mock restart, a new chat got id `claudeCode-new-1`, whose `hub.changedBar` entry was still `true` from an earlier session, so the new chat opened with the bar already open. Check that real chat ids are unique so the saved state cannot leak between chats.
5. **Bar list overlap:** with four changed files open, the last list row sits under the message box (partly hidden by the composer).
6. **Dev mock seeds history:** every new acme-shop chat starts with the same chart-heavy history above the user's message. Mock artifact, not a product bug, but it makes new-chat screenshots noisy.
