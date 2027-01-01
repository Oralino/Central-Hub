# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-225 Add overlap, squeeze, truncation and oval checks to the alignment checker](tickets/in-progress/T-225-align-extra-checks.md): catch text over text, squeezed descriptions, cut-off names with free room and squashed circles in `cdp.mjs align`
- [T-224 Line up every screen](tickets/in-progress/T-224-align-every-screen.md): every screen, window and menu measured, with a before and after
- [T-223 Small alignment faults in Extensions and the sidebar](tickets/in-progress/T-223-alignment-faults.md): buttons without a border line up with what is above them
- [T-222 A checker that finds misaligned UI](tickets/in-progress/T-222-alignment-checker.md): agents measure a screen instead of trusting their eyes
- [T-221 Old extension cards show in other chats while a message is sent](tickets/in-progress/T-221-old-extension-cards.md): cards stay in the chat they were made in
- [T-219 A linked web image in Markdown puts a link inside a link](tickets/in-progress/T-219-linked-image-nested-link.md): badges in a README log errors, and the click target is unclear
- [T-218 Text size changes the width instead of how much fits on a line](tickets/in-progress/T-218-text-width.md): the chat keeps its width at every text size, and the other text settings reach everything they name
- [T-217 A reply's time moves to the next short reply](tickets/in-progress/T-217-reply-time-moves.md): every reply keeps its own time
- [T-216 A steered message leaves the chat when the reply ends](tickets/in-progress/T-216-steered-messages-stay.md): it stays in the history, the search and the handoff
- [T-215 A chat forgets its model and thinking level](tickets/in-progress/T-215-chat-keeps-model-and-level.md): every reply runs at the level that was picked, and the button says so
- [T-210 Embedded Gemini web view in the sidebar](tickets/in-progress/T-210-gemini-web.md): isolated `gemini.google.com` web view under "From Google" so consumer Gemini quota can be used inside Central
- [T-209 Auto permission mode, the default for every chat](tickets/in-progress/T-209-auto-permission-mode.md): safe work runs without asking, and the team follows the chat
- [T-207 The agent's messages move into the steps while a reply runs](tickets/in-progress/T-207-messages-stay-put.md): messages keep their place, with one line of work between them

- [T-208 The phone's chat jumps to the top, scrolls sideways and forgets the task list](tickets/in-progress/T-208-phone-chat-position.md): the chat stays at its newest message, and the files tab no longer covers the tasks

## Open
- [T-213 Sign in once for every model](tickets/open/T-213-sign-in-once.md): Central signs in to online servers and shares them with every chat; parked, not worth its cost for now
- [T-206 Remove the release start point after 0.1.16](tickets/open/T-206-remove-last-release-sha.md): else the notes of later releases can start at the wrong commit
