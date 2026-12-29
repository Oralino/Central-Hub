# T-211: Find and add extensions from any chat

- **Type:** feature
- **Status:** in progress (plan and mockup approved by the owner 2026-12-29; building phase 1)
- **Opened:** 2026-12-29, **Closed:** -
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

## To check before building phase 1
- GitHub's terms for using its registry from another app. If they don't allow it, use the official registry limited to names with a confirmed web domain.
- How Antigravity signs in to a server: `agy mcp` has no login command.
- Whether Codex's own `request_plugin_install` appears in Central's chats, which would mean two kinds of card.
- Whether local models on the Claude Code engine load the owner's Claude Code servers.

## Changes
None yet: only this ticket and the mockup.

## Verification
The registry answers and command lists above were read on the owner's PC on 2026-12-29. No app code was written or tested.
