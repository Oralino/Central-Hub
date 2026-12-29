# T-214: A plugin that needs a sign-in is treated as ready

- **Type:** bug
- **Status:** in progress (fixed and tested, in [#183](https://github.com/Oralino/Central-Hub/pull/183) with T-212)
- **Opened:** 2026-12-29, **Closed:** -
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
- "Skip for now" works during the check and the sign-in. The card or reminder then offers it again.

Rejected: installing Codex plugins through its app-server, which names the missing apps in its answer. The preview shows the `codex plugin add` command, and that is what should run.

## Phone
Asking whether a sign-in is needed is allowed; signing in stays on the PC, as for servers. The card then says to finish on the PC. Not tested on a phone.

## Known limits
- Codex plugins with an online server but no ChatGPT app (Sentry) get no sign-in: `codex mcp login` doesn't know the plugin's server.
- Adding a Claude Code plugin again asks for the sign-in again, even if Claude Code still has the old one. Servers do the same.
- For Codex, only plugins from its official list are checked.

## Changes
Branch `feat/T-212-discover`. New: `src-tauri/src/extensions/plugin_signin.rs`. Changed: `signin.rs`, `plugins.rs`, the phone policy, `ReviewDialog.tsx`, `SuggestionCard.tsx`, `SignInNotes.tsx`, `suggest.ts`, `api.ts`, the browser mock.

## Verification (2026-12-29)
Dev app through the debug port, with the real Linear plugin:
- **Claude Code chat (Sonnet, Low):** card, sign-in completed by the owner, the chat carried on by itself and called Linear (no issues in the account).
- **Codex chat (GPT-6-Luna, Low):** card, app connected by the owner, noticed within seconds, the chat carried on and reached Linear. Its search failed because the model sent an empty query.
- **Discover:** Antigravity's reminder names `/mcp` and "linear". Skip during the sign-in (Claude Code) and during the check (Codex) each left a reminder. Codex's "Sign in", with the app connected, finished in a second without a browser.
- **A plugin with only skills** (playground): no reminder.
- No login or Codex process was left behind. Afterwards: signed out of Linear in Claude Code, plugins uninstalled, both chats archived, configs as before. The Linear app stays connected in the owner's ChatGPT account.

Not tested: a real phone, the light theme, finishing the sign-in in Antigravity, a plugin with several online servers, Notion and Slack.

Checks: `cargo fmt`, clippy, `cargo test`, `npm run lint`, `format:check`, `npm test`, `npm run build`: all pass. Review and QA by Gemini Hydrogen: no bugs. Fixed after it: the check couldn't be skipped, and Skip was ignored while servers were asked. Left: four extra seconds on the five-minute limit. Fixes re-checked by the same reviewer.

Screenshots: [waiting for Codex](../img/T-214-codex.png), [reminders](../img/T-214-notes.png).
