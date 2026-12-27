# T-187: Central on the phone

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-27, **Closed:** 2026-12-27
- **GitHub Issue:** -
- **PR:** #168, merged as `89eb0a6`

## Summary
A companion app for iPhone and Android with every Central feature that makes sense on a phone, connected to the owner's PC. When the desktop app changes, the phone gets the matching feature. This ticket covers the mockup, a test on the owner's real phone and the live chat sync. The steps are [T-188](T-188-phone-connection.md) (connection), [T-189](T-189-phone-screens-and-tools.md) (screens and tools) and [T-190](T-190-phone-notifications.md) (notifications).

## Decision
Owner, 2026-12-27:
- **Home-screen app first**, served by Central itself, so the phone always runs the same version as the desktop. A native app (widgets, live progress on the lock screen, buttons on iPhone notifications) may follow; on iPhone it needs the paid Apple program.
- **Connection: Tailscale.** Rejected: home Wi-Fi only (no secure address, stops working away from home) and a relay server of our own (hosting is out of scope).
- **Access: everything.** Risky steps (terminal, merges, deletes, Full access, settings) ask for Face ID or fingerprint by default; a setting turns that off.

### Build
1. **PC side:** a server in the Rust core on 127.0.0.1, off by default, reached through `tailscale serve`. Phones are paired with a QR code and can be removed from the desktop. Every command is refused for phones unless a list allows it, and risky ones need a fresh passkey signature checked on the PC. Always-hard area.
2. **Shared code:** the UI calls the core through `invoke` and `listen` in about 25 files. On the phone those go over the live connection instead, so screens reuse the same `api.ts` files, types and stores.
3. **Screens, in order:** Needs you, chats and notifications; then jobs, review and merge; then usage, roster, extensions, settings and local models; then terminal, files and browser.
4. **Keeping up with the desktop:** one list gives every core command a phone decision: yes, yes with confirmation, or no with a reason. A test fails when a command is missing from it, so a new desktop feature can't be merged without that decision. A rule in CLAUDE.md says the same for screens.
5. **Desktop only:** window and tray, the folder picker dialog, opening files in Windows apps.

## Changes
Branch `feat/T-187-phone-app`:
- Mockup and phone test: `scripts/phone-test/`, removed again on 2026-12-27 (owner) because the real app replaces it. It is in commit `9fddf98`.
- PC side & Settings > Phones: `src-tauri/src/phone/` (`mod`, `server`, `policy`, `pairing`, `passkey`, `tailscale`, `grants`, `push`), `src-tauri/src/browser/phone.rs`, `src-tauri/src/notify/mod.rs`, `src/phones/`, `src/ui/QrCode.tsx`, `src/settings/SettingsView.tsx`.
- Phone web app & tools: `phone.html`, `public/phone-sw.js`, `src/phone/` (Home, Chats, Jobs, Needs you, More, Usage, Roster, Extensions, This computer, Settings, This phone, push notifications, Files/Changes/Terminal/Browser tools, ConfirmSheet), `src/artifacts/TreeArtifact.tsx`, `src/artifacts/DocumentArtifact.tsx`.
- Live bidirectional chat sync (desktop <-> phone): `src-tauri/src/providers/mod.rs` (`RunStarted`, `Steered`), `src-tauri/src/chats/runs.rs` (bounded live run ledger, `list_active_chat_runs`, sequenced `ChatEvent`, `chats-changed` on terminal), `src-tauri/src/lib.rs`, `src-tauri/src/phone/policy.rs`, `src/chats/api.ts`, `src/chats/devMock.ts`, `src/chats/liveRuns.ts` (`syncLiveRuns`, `ensureLiveRuns`, `onRemoteSwitch`, seq & steer deduplication), `src/App.tsx`, `src/components/ChatView.tsx`, `src/phone/PhoneApp.tsx`, `src/phone/ChatsScreen.tsx`, `src/phone/HomeScreen.tsx`.
- Tests: 37 Rust tests in `phone` / `browser::phone`, `live_ledger_coalesces_stream_and_retains_background_runs_until_removed` in `chats::runs`, `tests/phoneTransport.test.ts`, `tests/phoneTools.test.ts`, `tests/phoneConfirmWords.test.ts`, `tests/phones.test.ts`.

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

- 2026-12-27, full dev app (`npm run dev:debug`, debug port 9223) + headless Chrome at 390 x 844 with a virtual WebAuthn authenticator over the real Tailscale address:
  - Settings > Phones: off state, turning access on, generating QR and 8-char pairing code, live update on pair, removing phone (immediately disconnects phone to PairScreen), turning access off (closes server and removes Tailscale address).
  - Phone screens: Home, Chats, Jobs, Needs you, More, Usage, Roster, Extensions, This computer, Settings, This phone, Chat, and Chat Tools all rendered with zero horizontal overflow (`overflowX=0`) and zero JS runtime errors.
  - Passkey setup, Files single-tap open (`README.md` with `DocumentArtifact` sidebar hidden on narrow screens), Terminal open through named `ConfirmSheet` and fingerprint into `xterm`, Browser hidden-page capture (`drawn()` returned real 1280x800 PNG) and touch tap, and `artifact_revert_hunk` confirmation + cancel blocking execution.
  - Checks: `npm run typecheck`, `npm run lint`, `npm run format:check`, all 225 `npm test`, `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, all 1187 Rust tests (37 phone/browser tests re-run after fixes).
  - Independent review + QA searches by Codex Reviewer (`GPT-6-Luna`) across Rust core, phone frontend, service worker, and Settings > Phones: fixed `artifact_revert_hunk`, `artifact_reapply_hunk`, and `delete_chat_attachment` confirmation gates + `ConfirmSheet` copy, added error backoff to `BrowserScreen` polling, guarded `window.innerWidth` in `Menu.tsx`, and capitalized the fingerprint setup toast. Follow-up review passed with no remaining issues.
- 2026-12-27, live bidirectional chat sync in dev app (`npm run dev:debug`, port 9223) + paired headless Chrome at 390 x 844 over Tailscale using a scratch chat in `~/central-scratch` (archived afterward, temporary test phone removed):
  - Phone -> Desktop: sending from Phone immediately showed the prompt, Stop button (running state), live reply, and finished transcript on Desktop without refreshing.
  - Desktop -> Phone: sending from Desktop immediately showed the prompt, Stop button, live reply, and finished transcript on Phone without refreshing.
  - Mid-run catch-up: reloading Phone mid-run hydrated the active run from `list_active_chat_runs` and completed cleanly; Phone Home showed the blue `Running` badge with `overflowX=0` and zero JS errors on both desktop and phone.
  - Checks: `npm run typecheck`, `npm run lint`, `npm run format:check`, all 225 `npm test`, `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, all 1188 Rust tests (`live_ledger_coalesces_stream_and_retains_background_runs_until_removed` included).
  - Review + QA searches by Codex Reviewer (`GPT-6-Luna`): caught a `steer_read`-before-`steered` race in `src/chats/liveRuns.ts` where a late remote steer could be dropped; fixed by separating `seenSteerIds` from `recentReadSteers` and passing `fromSnapshot` on snapshot replay, re-verified in dev app + phone, and signed off in follow-up review.

- 2026-12-27, review of PR #168 before merging. Fixed:
  - An attachment could be saved outside the allowed folders: the check read the folder from one place and the command from another. A request that names both is refused, and so is a header given twice.
  - A message steered into a reply and never read went back into the queue of every open device, so it could be sent twice. Only the device that sent it queues it now. If that device's page was reloaded or closed meanwhile, the message is lost, like the rest of its queue.
  - Steering a reply that has Full access, and starting a job with review or QA off, ask for a fingerprint.
  - A chat started on the PC said "This chat isn't on your PC any more" on the phone until its first reply ended. The list is refreshed at the chat's first output.
  - Over-engineering: doubled set-up, base64 and subagent code merged, unused options and exports removed.
- 2026-12-27, the same fixes in the dev app with headless Chrome (390 x 844) as the phone, over the Tailscale address, with real replies in `~/central-scratch` (chats archived, test phones removed):
  - The three attachment requests got 400, 403 and 403. A job without review and an unknown reply to steer got 428 (fingerprint).
  - Steering: one message from the phone and one from the desktop into the same Claude reply. Each showed once on both, and the model repeated both. With Full access the phone asked first, then the message went in.
  - Switching from Claude Haiku to Gemini Neon on the phone: the open chat moved to the new session on the desktop and the phone, with the answer on both. This started the switch command from the phone's page, not through its model menu.
  - A photo picked in the phone's message box was saved in the chat's folder, and the model named its colour.
  - Checks: typecheck, lint, format, 234 frontend tests (9 new for the live sync in `tests/chats/liveSync.test.ts`), build, `cargo fmt`, clippy, 1189 Rust tests.

- 2026-12-27: the owner tested the finished build on their own phone, live sync included, and everything worked.

Not tested: an iPhone (none available); a photo from a real phone's camera; tapping a notification on the real phone with the Firefox tab closed.
