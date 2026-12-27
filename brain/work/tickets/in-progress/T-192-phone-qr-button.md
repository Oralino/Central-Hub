# T-192: A Phone button with a QR code

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-27
- **Closed:** -
- **GitHub Issue:** -

## Summary
Adding a phone should be quick. A Phone button at the bottom of the side panel's rail opens a popup with a QR code. The code holds `https://<pc>.ts.net/#pair=CODE`, so scanning it pairs the phone. The phone then offers to install Central.

The popup also covers these states:
- Phone access is off: a button turns it on.
- The code ran out: a button makes a new one.
- Something is wrong, such as Tailscale missing: a button opens Settings, Phones.
- A phone has just paired.

## Decision
- A scan can't install an app by itself, because phones forbid it. Chrome takes one tap on "Install Central" when it has made its install offer. Without the offer, the screen shows the browser's menu steps. Firefox has no install offer.
- An iPhone sees its steps before pairing, because its home-screen app has its own storage.
- A paired phone that scans again also lands on the install screen. The installed app never shows it.
- The button opens a popup instead of a panel tool, so it sits apart at the bottom of the rail.
- The code lives only while the popup is open. It is made when the popup opens and cancelled when it closes, with the existing `phone_start_pairing` and `phone_stop_pairing` commands.
- The phone has no version of the button, because it is for adding phones from the PC.
- Mockup: [phone-qr-button.png](../../../design/mockups/phone-qr-button.png), approved by the owner 2026-12-27.

## Changes
Branch `feat/T-192-phone-qr-button`.

- `src/components/PanelRail.tsx`: the Phone button on the rail.
- `src/phones/PhoneButton.tsx`: the popup with the QR code.
- `src/phone/InstallScreen.tsx`: the install screen (route `#/install`).
- `src/phone/install.ts`: catches Chrome's install offer from page load.
- `src/App.tsx`, `src/phone/PhoneApp.tsx`, `src/phone/routes.ts`, `src/phone/PairScreen.tsx`, `src/phone/main.tsx`.
- `brain/design/brand/icons/qr.svg`, `src/ui/icons.tsx`: the icon.
- `tests/phoneInstall.test.ts`: tests for the install route and the install offer.
- `brain/design/COMPONENTS.md`: the Phone button under Rail.

## Verification
2026-12-27, in the dev app with headless Chrome (390 x 844) as the phone, over the Tailscale address:
- The button opens the popup with a code. Escape, a click outside and the button each close it, and the code is gone from the PC each time.
- Opening the QR code's address and tapping Pair paired the phone. The popup said so, and the phone showed Install Central from Chrome's own offer. After the button, "Use it here" goes to Home. Accepting used a stand-in offer, because headless Chrome can't install.
- A paired phone that opens the address again lands on the install screen.
- The test phone was removed afterwards.

In the browser mock: access off and turning it on, a problem and its settings link, a code that ran out and a new one, light theme, Firefox's steps, and the iPhone screen.

Checks: typecheck, lint, format, 236 frontend tests, build. No Rust code changed, so the Rust checks were not run again.

Review by Gemini Hydrogen: two small findings, both fixed, retested and confirmed (an old error stayed on screen, a refused install prompt went unhandled).

![The popup on the PC, and the phone in Chrome and Firefox](../shots/T-192/phone-button.png)

Not tested: scanning with a real phone's camera, a real install, an iPhone.
