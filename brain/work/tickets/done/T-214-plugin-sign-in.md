# T-214: A plugin that needs a sign-in is treated as ready

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-29, **Closed:** 2026-12-29
- **GitHub Issue:** -

## Summary
Some plugins bring their own online server or app (Linear and others). After adding one, Central showed no sign-in and told the chat to continue. Claude Code then sent the owner to `/mcp` in a terminal, and Codex only said it saw no Linear tools.

## Cause
Only an option that runs online got a sign-in. A plugin was always recorded as "not needed", without looking at what it brings.

## Decision
After a plugin is installed, Central looks at what it brings and asks for the sign-in before the chat goes on. How depends on the tool:

| Tool | What needs it | How |
|---|---|---|
| Claude Code | each online server that answers 401 or 403 | `claude mcp login plugin:<plugin>:<server>`, in the hidden console as for servers |
| Codex | a ChatGPT app the account hasn't connected | Codex names the page on chatgpt.com; Central opens it and asks Codex (`app/installed`) until it is connected |
| Antigravity | an online server that answers 401 or 403 | the owner, from `/mcp` in `agy` |

- A server that is down doesn't count as needing a sign-in: the plugin's skills still work.
- Only `https://chatgpt.com/` pages are opened. Names from plugin files must be plain letters, digits, dots, dashes and underscores.
- Claude Code is asked first (`claude mcp get`) whether it still has a sign-in, for plugins and servers. Only then does a browser open.
- `<plugin>` in the login is the name in the plugin's own manifest: Notion's is `Notion`, listed as `notion`.
- A Codex plugin with an online server but no ChatGPT app: the chat goes on, and the card or reminder says that only the plugin's skills work and how to add the server itself.
- "Skip for now" works during the check and the sign-in. The card or reminder then offers it again.

Rejected: installing Codex plugins through its app-server, which names the missing apps in its answer. The preview shows the `codex plugin add` command, and that is what should run.

## Phone
Asking whether a sign-in is needed is allowed; signing in stays on the PC, as for servers. The card then says to finish on the PC.

## Known limits
- Codex doesn't load the online server of Sentry's and Cloudflare's plugins, the only two of 26 without a ChatGPT app. Neither `codex mcp login` nor a sign-in through a running session finds it: [openai/codex 34859](https://github.com/openai/codex/issues/34859), still open.
- Antigravity has no login command; [its docs](https://antigravity.google/docs/mcp/?tab=cli) describe the `/mcp` menu only.
- For Codex, only plugins from its official list are checked.

## Changes
Pull request [#183](https://github.com/Oralino/Central-Hub/pull/183), with T-212. Commits: `dff435e` test results and ticket, `c763b73` ask for the sign-in, `0113a12` skip one Claude Code still has, `d6a8651` phone test, `6c0a94b` phone fixes.

Branch `feat/T-212-discover`. New: `src-tauri/src/extensions/plugin_signin.rs`. Changed: `signin.rs`, `plugins.rs`, the phone policy, `ReviewDialog.tsx`, `SuggestionCard.tsx`, `SignInNotes.tsx`, `suggest.ts`, `api.ts`, the browser mock.

## Verification (2026-12-29)
Dev app through the debug port, with the real Linear plugin:
- **Claude Code chat (Sonnet, Low):** card, sign-in completed by the owner, the chat carried on by itself and called Linear (no issues in the account).
- **Codex chat (GPT-6-Luna, Low):** card, app connected by the owner, noticed within seconds, the chat carried on and reached Linear. Its search failed because the model sent an empty query.
- **Discover:** Antigravity's reminder names `/mcp` and "linear". Skip during the sign-in (Claude Code) and during the check (Codex) each left a reminder. Codex's "Sign in", with the app connected, finished in a second without a browser.
- **A plugin with only skills** (playground): no reminder.
- No login or Codex process was left behind. Afterwards: signed out of Linear in Claude Code, plugins uninstalled, both chats archived, configs as before. The Linear app stays connected in the owner's ChatGPT account.

Second round, after research into how others handle the gaps:
- **Phone:** a simulated one (phone-sized Chrome with a virtual fingerprint, paired to the dev app and removed again), on the real phone page and server. A failing fingerprint changed nothing. A good one added Linear; the card said to finish on the PC and the chat waited. After the owner signed in on the PC, the phone showed the chat carrying on and counting the issues. Discover fits at 390 px.
- **Adding Linear to Claude Code again while signed in:** no browser.
- **Sentry in Codex:** the note shows, also when "Sign in" is asked for after a skipped check (by command).
- **Notion and Slack in Claude Code:** both ask for the sign-in. Notion's login first got the wrong name; fixed, and it then waited for the browser. Neither was completed.

- **The owner's phone** (Galaxy S25 Ultra, Firefox, connected to the dev app; taps over wireless debugging, the fingerprint by the owner): Linear added from the card, the chat waited, the owner signed in on the PC, and the phone showed the answer without a reload. Discover: browse, search and an open row.
- **Second round on that phone:** Sentry's server added from Discover, with its reminder to finish on the PC (sign-in not completed). A typed command added through Add your own, then removed under Installed. A fingerprint given too late was refused and changed nothing. Adding a server twice was refused. The light theme on Installed and the review screen.
- **Found there and fixed:** the keyboard turned `npx` into `Npx` (`exactText` in `src/ui/Field.tsx`, now on every extension field that takes a command, address, name or key). "Show in folder" did nothing on the phone (hidden). The tint of a changed line was too short for long lines (not looked at again with a long line). "this PC" reads wrong on a phone ("your PC").

Not tested: the light theme on other screens, finishing the sign-in in Antigravity, a plugin with several online servers.

Checks: `cargo fmt`, clippy, `cargo test`, `npm run lint`, `format:check`, `npm test`, `npm run build`: all pass. Review and QA by Gemini Hydrogen: no bugs. Fixed after it: the check couldn't be skipped, and Skip was ignored while servers were asked. Left: four extra seconds on the five-minute limit. Second round: "Sign in" hid the Codex note after a skipped check, fixed. Fixes re-checked by the same reviewer.

Screenshots: [waiting for Codex](../img/T-214-codex.png), [reminders](../img/T-214-notes.png), [phone](../img/T-214-phone.png).
