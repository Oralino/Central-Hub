# T-187: Central on the phone

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-27, **Closed:** -
- **GitHub Issue:** -

## Summary
A companion app for iPhone and Android with every Central feature that makes sense on a phone, connected to the owner's PC. When the desktop app changes, the phone gets the matching feature. This ticket covers the mockup and a test on the owner's real phone; the build follows as its own tickets once both are approved.

## Decision
Owner, 2026-12-27:
- **Home-screen app first**, served by Central itself, so the phone always runs the same version as the desktop. A native app (widgets, live progress on the lock screen, buttons on iPhone notifications) may follow; on iPhone it needs the paid Apple program.
- **Connection: Tailscale.** Rejected: home Wi-Fi only (no secure address, stops working away from home) and a relay server of our own (hosting is out of scope).
- **Access: everything.** Risky steps (terminal, merges, deletes, Full access, settings) ask for Face ID or fingerprint by default; a setting turns that off.

### Proposed build (not approved yet)
1. **PC side:** a server in the Rust core on 127.0.0.1, off by default, reached through `tailscale serve`. Phones are paired with a QR code and can be removed from the desktop. Every command is refused for phones unless a list allows it, and risky ones need a fresh passkey signature checked on the PC. Always-hard area.
2. **Shared code:** the UI calls the core through `invoke` and `listen` in about 25 files. On the phone those go over the live connection instead, so screens reuse the same `api.ts` files, types and stores.
3. **Screens, in order:** Needs you, chats and notifications; then jobs, review and merge; then usage, roster, extensions, settings and local models; then terminal, files and browser.
4. **Keeping up with the desktop:** one list gives every core command a phone decision: yes, yes with confirmation, or no with a reason. A test fails when a command is missing from it, so a new desktop feature can't be merged without that decision. A rule in CLAUDE.md says the same for screens.
5. **Desktop only:** window and tray, the folder picker dialog, opening files in Windows apps.

## Changes
Branch `feat/T-187-phone-app`: `scripts/phone-test/` (server, push, mockup, test page, README), `tests/webPush.test.ts`, `npm run phone:test`, `.gitignore`.

## Verification
2026-12-27, headless Chrome at 390 x 844 with a simulated fingerprint reader:
- 15 screens and 5 chat tools drawn in dark, 3 checked in light: no sideways scrolling, no script errors. Links and buttons are at least 44 px high, apart from tab groups, the terminal keys, Send and switches (30 to 40 px).
- Notifications went through Google's push service and showed: Allow and Deny present, and the job's updates replaced each other as one notification.
- Passkey: the PC checked the signature; with the reader refusing, the merge did not run.
- After a 12 s break, 9 updates were caught up, none missing. With the PC off, the app opened from the phone's own copy and said so, then recovered. This first failed when the app had been opened only once, and is fixed.
- Refused: another host name, a request from another site, a form post, a push address that isn't a known push service.
- `tests/webPush.test.ts`: the encryption gives the same bytes as the example in RFC 8291.
- Review by Codex (GPT-6-Luna): two findings, both fixed and retested. A risky step went ahead when no passkey was set up; the first one now creates the passkey and stops if that is refused. The live stream's cleanup now watches the response.
- The Central dev app was not run: nothing in `src/` or `src-tauri/` changed.

- The Tailscale address works from the PC (valid certificate, live updates, tailnet only) and opens on the owner's Android phone in Firefox. It first said "address not found" because "Use Tailscale DNS" was off on the phone, so the real pairing steps must check for that.

- Real phone, 2026-12-27: Galaxy S25 Ultra, Android 17, Firefox 162, driven over wireless `adb`.
  - Works: installing, notification permission, catching up after 50 s away (37 updates, none missing), Allow and Deny shown on the notification, and a notification about 1 s after sending with the phone locked.
  - Bug found and fixed: every reconnect made a new notification address, so the PC held seven for one phone, six of them dead. The phone now remembers the key it subscribed with, and the PC keeps one address per phone. The owner's first "did not arrive" answers came before this fix.
  - **Late in deep sleep, in Firefox and Chrome alike.** Both showed a notification about 1 s after sending with the phone locked. With deep sleep forced (`dumpsys deviceidle force-idle`), neither showed an urgent one within 12 s, and both did as soon as it ended. None were lost. So changing browser doesn't help. Not measured: how long the delay is in normal use, and whether a native app's urgent messages get through.
  - Works after the fix: tapping Allow on the notification reached the PC, and with the phone locked a 50 s job stayed one notification that updated (0, 2, 4, 6, 8 of 8).
  - Works: the fingerprint, with the signature checked on the PC.
  - Bug found and fixed: in Chrome the background worker never started, because one failed download cancelled its install. Files that fail are now skipped, and turning on notifications reports a worker that doesn't start.
  - Does not work: a number on the app icon (Firefox has no support for it).
  - **Open: a tapped notification opened a Firefox tab** instead of the home-screen app, and Home instead of the job. The address was also open in a tab at the time. To retest with that tab closed.

Not tested yet: photos on the real phone, and an iPhone.
