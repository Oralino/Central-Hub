# Testing in the dev app over the debug port

Required for every bug fix and feature (see CLAUDE.md, "Verification"). Owns: how to start the dev app with its debug port and drive it. Rules for when to do it: [CLAUDE.md](../../CLAUDE.md).

1. `npm run dev:debug` starts `tauri dev` with WebView2's debug port on 9223 and its own profile folder, so it can run next to an installed or release Central Hub. Wait for the window.
2. Drive it with `node scripts/cdp/cdp.mjs <command>` (commands at the top of that file): `eval` runs JS as an async function body, so write `return <value>` to see a result (and `inv("command", {args})` calls a Tauri command), `click`, `key` (named keys: Enter, Escape, arrows, Tab, Backspace, Home, End) and `text` (typed characters, for example into a search box) are real input, `shot` takes a screenshot, `ax` reads a control's accessible name and state.
3. Close the app when done: Ctrl-C in the terminal running `dev:debug` stops the whole tree (npm, cargo, the app). Started in the background (an agent, a script)? Run `npm run dev:debug:stop`: it kills only the tree recorded in the pid file. **Never stop the dev app with `taskkill /IM central-hub.exe`, `pkill` or any kill by name or port**: that also kills an installed or release Central Hub (an agent did this on 2026-12-14). Every `cdp.mjs` command exits with code 1 and a message if the app is not running, a call fails, or one takes over 15 s.

Safety: only the WebView2 browser profile is separate. The dev app uses the owner's real app data (chats, settings), configs and Credential Manager entries. Do not send messages in real chats, and cancel any preview dialog that would write to a tool's config unless the test needs the write. While the app runs, any program on this PC can drive it through the debug port (and `eval` can call any Tauri command), so close it when the test is done. `dev:debug` replaces any `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` you already set. For a screen or an agent run that needs a fake back end, the browser mock (`npm run dev`, then open http://localhost:1420 in a browser with `--remote-debugging-port`, and set `CDP_PORT` and `CDP_URL`) is a supplement, not a replacement.

Ports and pages: `CDP_PORT` (default 9223), `CDP_URL` (only pages whose URL contains it).

Known limit: a character key such as `/` cannot be sent as a key press over this port (the page sees an empty key), so shortcuts on character keys are tested by dispatching the event from `eval` (`window.dispatchEvent(new KeyboardEvent("keydown", { key: "/", bubbles: true }))`).
