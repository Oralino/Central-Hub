# T-213: Sign in once for every model

- **Type:** feature
- **Status:** open, parked (owner, 2026-12-29); nothing built, and the design below is not approved
- **Opened:** 2026-12-29, **Closed:** -
- **GitHub Issue:** -

## Summary
Phase 3 of [T-211](../in-progress/T-211-find-extensions.md). Today three tools mean three sign-ins for one online MCP server, and Antigravity's can't be started from Central. The goal: Central signs in itself, keeps the sign-in in Windows Credential Manager, and every chat can use the server.

Mockup: [sign-in-once-proposal.html](../../../design/mockups/sign-in-once-proposal.html) ([picture](../../../design/mockups/sign-in-once-proposal.png)).

**Why parked:** each tool normally keeps its own sign-in, so this saves little for a large, risky part to maintain. Pick it up again if several online services are used across all three tools, sign-ins keep running out, or Antigravity's sign-in is a real nuisance.

## Research (2026-12-29)
### The spec
Current version: [2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization). An app needs an identity at each service, in this order of preference: one agreed beforehand, a public file describing the app ("client ID metadata document"), or registering itself on the spot. [Registering on the spot is deprecated](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration) but stays for at least twelve months. PKCE, the `resource` parameter and checking `iss` are part of the flow. A service may choose not to give a renewal token.

### Real servers
Read from their public metadata, plus one real registration as "MCP client" with a `127.0.0.1` return address. **No sign-in was completed**, so token lifetimes and the approval pages are not tested.

| Server | Registering itself | Metadata file | Sign-out address |
|---|---|---|---|
| Linear, Notion, Todoist, Sentry, Vercel, Canva | accepted | yes | yes |
| Atlassian, Stripe | accepted | no | yes |
| Supabase | accepted, and gives a client secret to keep | no | none listed |
| Figma | refused (403) | no | yes |
| GitHub, Slack | not offered | no | none listed |

So 9 of 12 work without any agreement. All 12 list PKCE (S256) and renewal tokens. The test left an unused "MCP client" registration at those nine.

### Central's code
- `subagents/parent.rs` already hands a chat its own server per run, in all three tools. It fills Antigravity's `mcpServers` with exactly one entry, so that must become a list.
- `ollama_relay.rs` is a working example of a loopback relay with per-run tokens.
- The HTTPS client (`providers/mod.rs`, `http`) reads answers line by line. Whether it can pass on response headers (`Mcp-Session-Id`, `WWW-Authenticate`) is to be checked when building.
- One Credential Manager entry holds at most 2,560 bytes. Tokens can be longer, so they must be split over entries.
- Codex chats run with `approvalPolicy: "never"`, where Central's own server needed `default_tools_approval_mode = "approve"` to work at all.

## Decision (proposed)
1. **A small relay inside Central, not handing out the token.** Each chat gets `http://127.0.0.1:<port>/<server>` and a token that is only valid for that reply. Central adds the real one.

   | | Hand the token to each tool | Relay |
   |---|---|---|
   | Long replies | goes stale, the tool can't renew it | renewed in between |
   | Who sees the token | every agent process | only Central |
   | Turning off or signing out | from the next reply | at once |
   | Cost | little code | more code; every call goes through Central |

2. **Registering itself first, the metadata file later.** The file needs a public web address for Central, and six of the nine servers would use it. Registration covers all nine today.
3. **Figma, GitHub and Slack keep each tool's own sign-in,** and Central says why.
4. **The owner picks who signs in** when adding. Central is preselected; "each tool by itself" remains for use outside Central.
5. **Chats only at first.** Build jobs run unattended, so they stay out until the owner asks for them. Chats opened from the phone run on the PC and get the servers; signing in and out stays on the PC.
6. **The chat's permission mode holds in the relay.** In Plan, only tools the server marks as read-only pass. In Ask, the tools' own question comes first; Codex can't ask, so there it is read-only as well. Auto, Accept edits and Full access let calls through. The read-only mark comes from the server itself, so it is a guard against mistakes, not against a dishonest server.
7. **Sign out** withdraws access at the service where it offers that, deletes the entry, and cuts running chats off. **Remove** does the same and forgets the server.
8. **Moving an existing server over** is a button with a preview. The tool's own entry is turned off, not removed.

### Safety rules
- Tokens, renewal tokens and client secrets only in Credential Manager. Never in configs, logs, previews, errors, the page or the agent's view.
- The token goes only to the exact server address it was made for, over `https`, and never along a redirect to another host.
- The return address listens on `127.0.0.1` only while a sign-in is open, takes one answer, and checks `state`, PKCE and `iss`.
- Metadata comes from the server, so its addresses are checked (`https`, no private or local hosts) before Central calls or opens them.
- One renewal at a time per server, **also between an installed and a dev Central**: both share Credential Manager, and a renewal token often works only once.

## Phases
1. **Core and one server:** sign-in, storage, renewal and relay, tried with one server in all three tools. Suggestion: Linear, which offers everything; Supabase second, for the client secret.
2. **Screens:** adding, the Extensions group, signing in again, signing out, moving over.
3. **Later, each on request:** the metadata file, build jobs, and typed keys kept in Credential Manager instead of tool configs.

## Questions for the owner
1. The relay, and with it: these servers only work in chats run through Central?
2. Build jobs left out for now?
3. Linear as the first server? The owner would approve the sign-in once.

## Known limits
- Chats without tools (Plain) and Central API chats don't get these servers.
- One account per server.
- If Central closes, running chats lose the server.

## Changes
None in the app yet.

## Verification
Design only. The mockup was rendered in the dark theme at 1280 px.
