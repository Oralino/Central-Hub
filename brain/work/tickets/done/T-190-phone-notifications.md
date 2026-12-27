# T-190: Notifications on the phone

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-27, **Closed:** 2026-12-27
- **GitHub Issue:** -
- **PR:** #168, merged as `89eb0a6`

## Summary
Step 3 of the phone app ([T-187](T-187-phone-app.md)): a paired phone gets the notifications Windows shows, can answer Allow or Deny on them, and can follow a running job's count. Written afterwards on 2026-12-27: the commit named this ticket before the file existed.

## Decision
- **Straight to the phone maker's push service** (Apple, Google, Mozilla, Microsoft). Each message is encrypted for one phone, so the service can't read it. The signing key is in Windows Credential Manager. Rejected: a relay of our own (hosting is out of scope).
- **Only known push services are called**, because the address comes from the phone.
- **The same notifications as Windows**, through one `ToastSender` for each. They are held back only while the owner is at the Central window: it has the focus and the PC was used in the last two minutes.
- **Allow and Deny only for a command or a file.** A plan or a question has to be read first.
- **A job is one quiet notification that updates**, and only on phones that ask for it.

## Changes
Branch `feat/T-187-phone-app`, PR #168. Commit: `f0e5bc6` (with T-189).
- `src-tauri/src/phone/push.rs`, `src-tauri/src/notify/mod.rs`, `public/phone-sw.js`, `src/phone/push.ts`, `src/phone/PhoneScreen.tsx`.

## Verification
- Rust tests: the encryption matches the example in RFC 8291, only push services are called, the signature is this PC's.
- The phone test in [T-187](T-187-phone-app.md#verification), on a Galaxy S25 Ultra: a notification about 1 s after sending with the phone locked, Allow reached the PC, and one job stayed one notification. Android holds them back in deep sleep; none were lost.

Not tested: an iPhone, and whether tapping a notification opens the home-screen app when no Firefox tab has the address open.
