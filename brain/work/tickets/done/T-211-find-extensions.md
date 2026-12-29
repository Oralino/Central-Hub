# T-211: Find and add extensions from any chat

- **Type:** feature
- **Status:** done (phase 1; phase 2 is [T-212](T-212-discover-extensions.md), phase 3 is parked in [T-213](../open/T-213-sign-in-once.md))
- **Opened:** 2026-12-29, **Closed:** 2026-12-29
- **GitHub Issue:** -

## Summary
Today Central can add an MCP server or plugin only if the owner already knows its command, URL or `name@marketplace`. The goal: ask any chat ("connect to our Supabase"), get a good suggestion, approve it, and have it work from the next message. The same catalogue can be browsed in the Extensions tab.

Mockup: [find-extensions-proposal.html](../../../design/mockups/find-extensions-proposal.html) ([picture](../../../design/mockups/find-extensions-proposal-v2.png)).

## Research (2026-12-29)
| App | Where it looks | In a chat | Who installs |
|---|---|---|---|
| Claude apps | Anthropic's own directory, ranked by use | Suggests a connector when a request needs one. Can be turned off | The user, then signs in |
| Codex and ChatGPT | One plugin directory for both; a plugin holds skills and MCP servers | The installed CLI (0.180.0) contains `list_available_plugins_to_install` and `request_plugin_install`, and lists `tool_suggest` as stable and on | The user. The CLI's own text says the request isn't available in its terminal UI yet |
| Antigravity | MCP Store in the app, `agy mcp add`, `agy plugin install` | No documented suggestion feature found. Its agent can probably run those commands itself (not tested) | The store's Install button, or the command |
| VS Code | A gallery, searched with `@mcp` | Not looked into | The user, then a trust prompt |

The shared pattern: **a curated list, an agent that may only suggest, and a user who approves.**

Sources: [Claude directory](https://claude.com/docs/connectors/directory), [Codex plugins](https://developers.openai.com/codex/plugins), [Antigravity MCP](https://antigravity.google/docs/mcp), [VS Code MCP](https://code.visualstudio.com/docs/agent-customization/mcp-servers), [MCP Registry API](https://modelcontextprotocol.io/registry/registry-aggregators), [its moderation policy](https://modelcontextprotocol.io/registry/moderation-policy), [its name rules](https://modelcontextprotocol.io/registry/authentication).

### Catalogues tried
| Catalogue | Result | Use |
|---|---|---|
| GitHub MCP Registry (`api.mcp.github.com/v0.1`) | 1,453 servers, no key needed. "supabase" gives 2 results, the official one first | Main list for MCP servers |
| Claude plugin marketplace (`marketplace.json`, already on this PC) | 316 plugins with category and a fixed commit | Main list for Claude Code plugins |
| Official MCP Registry (`registry.modelcontextprotocol.io/v0.1`) | "supabase" gives 14 results, mostly third-party. Its policy says to assume "minimal-to-no moderation" | Community search only |
| Anthropic's registry API (`api.anthropic.com/mcp-registry`) | Answered with an empty list on every try | Not used |
| Codex plugins (`codex plugin list --available --json`) | No answer within 45 s | Probe again when building |

### What Central already has
- Preview, backup, atomic write and Undo for Claude Code and Antigravity configs; plugin install through a tool's own command (`extensions/writer.rs`). **Codex is read-only.**
- A local MCP server that gives every Claude Code, Codex and Antigravity chat Central's own tools (`subagents/server.rs`, `parent.rs`), without touching their configs.
- One process per reply, so a new server loads with the next message.
- A Connectors section that knows "needs sign-in", for Claude Code only.

So the missing parts are the catalogue, the two chat tools, the card, Codex writing and sign-in.

## Decision (approved 2026-12-29)
1. **One catalogue in Central, for every model.** Relying on each app's own would give three different lists, and nothing for local models.
2. **Search happens on this PC.** Central downloads the curated lists about once a day and searches the copy, so chats don't send search words anywhere. Community search is the exception; it is off in chats by default and says so.
3. **The agent gets two tools:** `hub_find_extensions(query)` and `hub_suggest_extension(id, reason)`. Neither installs anything. The card and the review screen are filled from the catalogue by id, never with a command or URL the agent wrote.
4. **The owner always approves,** in every permission mode including Auto and Full access. Approval uses the existing `plan_change` and `apply_change`.
5. **The chat's own tool is ticked, others are optional.** Each tool keeps its own sign-in, so each one ticked can mean one more sign-in, until phase 3.
6. **After adding, Central sends the chat a short follow-up** so the agent continues without the owner repeating the question.

Rejected: letting the agent run `claude mcp add` itself (no preview, backup or Undo, and it could be talked into it by a web page); the official registry as the main list (too many lookalikes); a separate Discover item in the sidebar (it belongs with Extensions).

### Safety rules
- **Show everything that will run:** full command, URL, and every variable and header name. VS Code's install screen hid some of these and needed a security fix (CVE-2026-41613).
- **Fix the version.** The fake `postmark-mcp` package was clean for 15 versions and stole email from the 16th. An update is a new preview.
- **Three labels:** "Reviewed" (a catalogue reviewed it), "Publisher checked" (the registry confirmed the web domain in its name) and "Not reviewed". None claims it is safe.
- **Catalogue text is untrusted.** It is shortened, shown as plain text and given to the agent as data. Links must be `https`.
- **Keys go in the review screen, never the chat.** The UI only sees their names afterwards, as today.
- **Nothing starts before approval,** not even to list its tools.
- **Phone:** searching is allowed; adding keeps `apply_change`'s confirm rule. The card needs a phone version.

## Phases
Each is its own ticket and pull request, and useful alone.

**Phase 1, ask in a chat.** Catalogue download, copy and search; the two tools; the card; the review screen; writing Codex's `config.toml`; sign-in by running `claude mcp login` or `codex mcp login`; the follow-up message; the switch in Settings.

**Phase 2, Discover.** Installed and Discover in the Extensions tab; plugins for all three tools; community search; "Add your own" from a pasted link, command or JSON; updates with a preview.

**Phase 3, sign in once.** Central signs in itself, keeps the token in Windows Credential Manager and passes the server to each chat it starts. One sign-in then covers every model, and no key sits in a config file. The largest and riskiest part, so it comes last and gets its own design.

## Who builds it (owner, 2026-12-29: use the team)
Every member runs at Low effort. Check quota with `hub_list_models` at the start of each phase.

| Part | Who | Why |
|---|---|---|
| Design, Codex config writer, install and sign-in path, chat tools | Lead | Always-hard areas in CLAUDE.md |
| Catalogue parser and search with tests; card, review screen and Discover from `src/ui/` | `gemini-coder` (Gemini Neon) | Clear briefs on separate files, 90% of its weekly quota left |
| Drafts of docs and the changelog text | `local-light-coder` (local) | Free. Load it first |
| Review and QA of the finished diff | `sonnet-coder` (GPT-6-Luna) | A different provider from both writers. 23% of its monthly quota left; `codex-qa-2` (Gemini Hydrogen) is the fallback |
| Checks and dev-app tests | Lead | CLAUDE.md, Verification |

The catalogue and the UI can be built at the same time once the lead has fixed the types between them.

## Questions answered while building phase 1
- **GitHub's terms** don't forbid it: no clause against a cached daily download through the API, only against excessive use. The full list is 25 MB because it holds READMEs, so it is fetched only when a search needs it, and 1.5 MB is kept.
- **Antigravity sign-in:** no command for it. Its chats answer "Unauthorized" until the owner signs in with `/mcp` in `agy`. The card says so and has an "I've signed in" button.
- **Codex's own suggestion card** did not appear in any test chat.
- **Local models:** not tested, none was loaded. A local model on the Claude Code engine gets the tools the same way; Central API chats and Plain chats don't.

## Changes in the plan
- **Sign-in for Claude Code** needs a terminal, so it runs in a hidden pseudo console.
- **Undo** on a card falls back to removing just that server: Claude Code rewrites `~/.claude.json` on every run, so a byte-exact Undo is nearly always refused there.
- **"sse" entries** whose address doesn't end in `/sse` count as the current transport. GitHub's list mislabels Microsoft Learn, Todoist, Intercom and others, which hid them from Codex and Antigravity.
- **On and off for Codex servers** in the Extensions tab was added (owner, 2026-12-29: test servers should be turned off, not removed).
- **A server the tool already has** is refused with a pointer to Extensions, not added twice.
- **Follow-up message:** only once the chat's own tool is signed in.
- **Fixed on the way:** new online servers for Antigravity were written as `url`; its own command writes `serverUrl`.

## Phone
The card and review screen work in the phone's chat. Adding asks for the fingerprint (`apply_change`). Sign-in opens a browser on the PC, so it is desktop only; the card says to finish there.

## Known limits
- Linear and Slack have no entry in GitHub's list (Claude Code gets their plugins). Notion's entry is SSE only, so Claude Code only. Community search (phase 2) would fill this in.
- Some entries list their own arguments in the wrong place (Supabase's `npx` option); left empty, they are not used.
- The Backups dialog doesn't list Codex's backups yet.

## Changes
Pull request [#182](https://github.com/Oralino/Central-Hub/pull/182). Commits: `50c3169` plan and mockup, `90e8eb2` find and add extensions from any chat.

Branch `feat/T-211-find-extensions`. New: `src-tauri/src/extensions/{catalogue,codextoml,signin,suggest}.rs`, `src/extensions/{ReviewDialog,SuggestionCard,DiffBlock}.tsx`, `src/extensions/suggest.ts`. Changed: the extension writer and scanner, `subagents/{mod,parent,server}.rs`, the chat view, Settings, the phone policy. Gemini Neon wrote the catalogue and the screens; the lead wrote the rest and revised both.

## Verification (phase 1, 2026-12-29)
Dev app through the debug port, with real chats in a `-scratch` folder (13, all archived):
- Asked in plain words, chats on Claude Code (Sonnet), Codex (GPT-6-Luna) and Antigravity (Gemini Neon) each searched and suggested. The first round picked a weak match on Codex and none on Antigravity; after the ranking and "sse" fixes both suggested Microsoft Learn. Claude Code was not asked again after the ranking change.
- Added Microsoft Learn to all three from one review screen; the Codex chat carried on by itself. Then each tool made a real lookup through it.
- Undo: Codex's and Antigravity's files came back byte for byte, Claude Code's servers were the same as before.
- Context7 through `npx`: worked in Claude Code and Codex. Codex missed it on the first run (slow download), hence the longer start limit; that limit was not re-tested with an empty cache. Antigravity started it, but the model left out an argument.
- Sign-in with Supabase: completed by the owner for Claude Code ("Connected", then signed out). For Codex it was started and cancelled, not completed. Cancelling left no process behind. Claude Code's own error text shows when it fails.
- Dismiss, show again, duplicate, Esc, and the Settings switch (saved both ways).
- Light theme, a 360 px window and the required-key message: in the browser mock.

Tested later, in [T-212](T-212-discover-extensions.md): a plugin from a card, a server with a key, a local model, background work, and Codex with an empty download cache, where the longer start limit turned out not to be enough (fixed there). Still open: a real phone and Antigravity's sign-in.

Checks: `cargo fmt`, clippy, `cargo test`, `npm run lint`, `format:check`, `npm test`, `npm run build`: all pass. Review and QA by GPT-6-Luna: sign-in processes now always run in a job, and "Skip for now" can't skip two sign-ins. One finding (garbled bullets) was false. A third, short round passed the last fixes.

Screenshots: [card](../img/T-211-card.png), [duplicate](../img/T-211-duplicate.png), [key, light](../img/T-211-key-light.png), [narrow](../img/T-211-narrow.png), [setting](../img/T-211-setting.png).
