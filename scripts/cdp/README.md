# Testing in the dev app over the debug port

Required for every bug fix and feature (see CLAUDE.md, "Verification"). Owns: how to start the dev app with its debug port and drive it. Rules for when to do it: [CLAUDE.md](../../CLAUDE.md).

1. `npm run dev:debug` starts `tauri dev` with WebView2's debug port on 9223 and its own profile folder, so it can run next to an installed or release Central. Wait for the window.
2. Drive it with `node scripts/cdp/cdp.mjs <command>` (commands at the top of that file): `eval` runs JS as an async function body, so write `return <value>` to see a result (and `inv("command", {args})` calls a Tauri command), `click`, `key` (named keys: Enter, Escape, arrows, Tab, Backspace, Home, End) and `text` (typed characters, for example into a search box) are real input, `shot` takes a screenshot, `ax` reads a control's accessible name and state, `align` finds misaligned UI (below).
3. Close the app when done: Ctrl-C in the terminal running `dev:debug` stops the whole tree (npm, cargo, the app). Started in the background (an agent, a script)? Run `npm run dev:debug:stop`: it kills only the tree recorded in the pid file. **Never stop the dev app with `taskkill /IM central-hub.exe`, `pkill` or any kill by name or port**: that also kills an installed or release Central (an agent did this on 2026-12-14). Every `cdp.mjs` command exits with code 1 and a message if the app is not running, a call fails, or one takes over 15 s.

Safety: only the WebView2 browser profile is separate. The dev app uses the owner's real app data (chats, settings), configs and Credential Manager entries. Do not send messages in real chats, and cancel any preview dialog that would write to a tool's config unless the test needs the write. While the app runs, any program on this PC can drive it through the debug port (and `eval` can call any Tauri command), so close it when the test is done. `dev:debug` replaces any `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` you already set. For a screen or an agent run that needs a fake back end, the browser mock (`npm run dev`, then open http://localhost:1420 in a browser with `--remote-debugging-port`, and set `CDP_PORT` and `CDP_URL`) is a supplement, not a replacement.

## Finding misaligned UI

`node scripts/cdp/cdp.mjs align` looks at the open dialog, or else the whole window; `align "main"` or any other selector looks at one part. It only reads the page (`align.mjs`, T-222). The first line says what it looked at: check that it is the part you meant.

| Rule | Finds |
|---|---|
| `row` | an icon, label or button that sits 1 to 6 px higher or lower than its neighbour |
| `edge` | things under each other whose left edges are 1 to 12 px apart |
| `end` | things pushed to the right in rows under each other that end 1 to 12 px apart |
| `gap` | one of three or more equal things at another distance than the rest |
| `overlap` | two things in a row that cover each other, or text printed over other text in the same layer |
| `cut`, `spill` | text cut off without "…", or sticking out of its box or the window |
| `squeeze` | text crushed into 3+ narrow lines because a sibling in its flex row took most of the space |
| `trunc` | text cut off with "…" while unused space sits beside it on the same flex row |
| `oval` | a round dot, swatch or circle squashed out of shape |

`OFF` is a likely mistake: fix or explain it. `CHECK` may be meant, such as a row with its own padding. Less than 1 px is ignored as rounding, and large distances count as meant.

It can't see: things in different parts of the screen that should line up, things placed with `position: absolute` among the rest, colours, or whether it looks good. Run it at each width and state that matters, and still open a screenshot.

Ports and pages: `CDP_PORT` (default 9223), `CDP_URL` (only pages whose URL contains it).

Known limit: a character key such as `/` cannot be sent as a key press over this port (the page sees an empty key), so shortcuts on character keys are tested by dispatching the event from `eval` (`window.dispatchEvent(new KeyboardEvent("keydown", { key: "/", bubbles: true }))`).
