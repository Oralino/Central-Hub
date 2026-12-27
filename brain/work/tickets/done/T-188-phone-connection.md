# T-188: Phone connection, pairing and the first live screens

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-27, **Closed:** 2026-12-27
- **GitHub Issue:** -
- **PR:** #168, merged as `89eb0a6`

## Summary
Step 1 of the phone app ([T-187](T-187-phone-app.md)): Central serves the phone app on the owner's Tailscale network, pairs phones, gates every command, asks for a fingerprint or face on risky ones, and shows Needs you with real data. Off by default.

## Decision
- **One gate, existing commands.** The core runs the same Tauri commands for the phone as for the window (`Webview::on_message` on the main webview). In front of it, `phone/policy.rs` lists every command as `Yes`, `Confirm` or `Desktop(reason)`. Unknown commands and all plugin commands are refused, and a test fails when a registered command has no entry.
- **Listens on 127.0.0.1 only.** `tailscale serve` adds HTTPS and the private address. Never `funnel`.
- **A cookie, not a token in the page.** Pairing sets an HttpOnly, Secure, SameSite=Strict cookie. The PC keeps only its SHA-256.
- **The confirmation is tied to the action.** The PC's challenge remembers the phone, the command and the exact arguments, works once and expires after 2 minutes. The passkey's signature over it is checked on the PC, never trusted from the page.
- **The phone looks like Tauri to the shared code.** `src/phone/transport.ts` installs `window.__TAURI_INTERNALS__`, so every `api.ts` file works unchanged.

### Contract between the phone page and the PC
Same origin. All bodies are JSON. The page is `/phone.html`, also served at `/`.

| Request | Answer |
|---|---|
| `GET /phone/api/session` | `{ paired, name, confirm, passkey, version }`; `paired: false` alone when the cookie is missing or removed |
| `POST /phone/api/pair` `{ code, name }` | 200 `{}` and the cookie, or 403 `{ error }` |
| `POST /phone/api/invoke` `{ cmd, args, proof? }` | 200 `{ result }`; 400 `{ error }` with the command's own error value; 401 not paired; 403 `{ error, desktopOnly: true }`; 428 `{ confirm: { challenge, credentialId } }` or `{ setup: true }` when no passkey exists yet |
| `POST /phone/api/passkey/start` `{}` | `{ challenge, userId, credentialId }` (credentialId null when there is none yet) |
| `POST /phone/api/passkey/finish` `{ id, clientData, publicKey, proof? }` | 200 `{}`. Replacing a passkey needs `proof` from the old one, over a challenge from `invoke`-style 428 |
| `GET /phone/api/events?boot=&since=` | Server-sent events |
| `POST /phone/api/unpair` `{}` | 200 `{}`, this phone is forgotten and the cookie cleared |

`proof` is `{ challenge, id, clientData, authData, signature }`. Binary values are base64url without padding; `publicKey` is SPKI DER.

Events: first `{ "type": "hello", "boot", "lastId", "gap" }`, then `{ "id", "name", "payload" }` for each core event (`chat-event`, `job-event`, `approval-requested` and so on). The phone rejoins with the last `boot` and `id` it saw. `gap: true` means events were lost (Central restarted, or the phone was away too long): reload everything on screen. `{ "type": "ping" }` arrives every 10 s (a message, because browsers hide comment lines from the page), so 25 s of silence means the connection is gone.

The pairing code is 8 characters, from `ABCDEFGHJKMNPQRSTVWXYZ23456789`, valid for 10 minutes, once, and cancelled after 5 wrong tries. The QR code holds `https://<pc>.ts.net/#pair=CODE`. An iPhone keeps a home-screen app's storage apart from Safari's, so there the page explains installing first and the code is used inside the installed app.

### Which commands ask first
Merges, deletes, pull requests, keys, settings, tools, extensions, updates, skipping review or QA, Full access in a chat, a retry or a message steered into a running reply, and starting a job while workers have Full access or with review or QA off. Answering an agent's request does not: quick Allow and Deny is the point of the app. Files, terminal and browser take a folder or an id from the page, so they have their own rules ([T-189](T-189-phone-screens-and-tools.md)).

## Changes
Branch `feat/T-187-phone-app`.
- PC side: `src-tauri/src/phone/` (`mod`, `server`, `policy`, `pairing`, `passkey`, `tailscale`), commands in `lib.rs`, `ring` and `base64` in `Cargo.toml` (already in the lock file).
- Phone side: `phone.html`, `src/phone/`, `public/phone*`, a second page in `vite.config.ts`, Button size `touch`.
- Tests: 22 in Rust, `tests/phoneTransport.test.ts`.
- Mockup of Settings, Phones: [phones-settings.png](../../../design/mockups/phones-settings.png) (waits for the owner).

## Verification
2026-12-27, in the dev app through its debug port, with headless Chrome at phone size as the phone, over the real Tailscale address:
- Turned on, paired with a link, and saw the real chats and jobs. The cookie isn't readable by the page, and a request without it gets 401.
- `terminal_open`, `phone_set_confirm` and a plugin command were refused.
- A risky command (with a job id that doesn't exist) opened the confirm sheet. Cancel ran nothing; confirming with a simulated fingerprint ran exactly that command.
- Removing the phone while it was connected put it back on the pairing screen. Turning access off closed the port and removed the Tailscale address.
- Checks: typecheck, lint, format, frontend tests, build, clippy, all 1172 Rust tests.
- Review by Codex (GPT-6-Luna): three findings. Two fixed (retrying with Full access, starting jobs while workers have it), one kept on purpose (answering requests, see above). A follow-up finding about unreadable settings was wrong: they already ask.

Not tested yet: this step on the owner's real phone, an iPhone, light theme, a real waiting request in Needs you, and long chats over a weak connection.
