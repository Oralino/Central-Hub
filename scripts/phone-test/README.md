# Phone app mockup and phone test

A mockup of Central on a phone, and a page that tests what a home-screen app can do on a real one (T-187). Everything shown is sample data: it never reads or changes Central, its chats or its settings.

## Look at it on this PC
`npm run phone:test`, then open http://localhost:4180. A wide window shows the phone's width in the middle.

## Put it on your phone
Notifications and Face ID need a secure address, which Tailscale gives your PC on your own private network.

1. Install Tailscale on the PC (`winget install tailscale.tailscale`, or tailscale.com/download) and on the phone, and sign in to the same account on both.
2. On the PC, run `npm run phone:test` and leave it open.
3. In a second terminal opened as administrator, run `tailscale serve 4180`. The first time, it may print a link to turn on HTTPS for your network: open it, then run the command again. It then prints an address ending in `.ts.net`.
4. Open that address on the phone. iPhone: in Safari, Share, then Add to Home Screen. Android: in Firefox or Chrome, the menu, then Install or Add to home screen.
5. Open "Central test" from the home screen, then go to More, Test this phone, and work down the list.

"Address not found" on the phone: turn on "Use Tailscale DNS" in the Tailscale app, because only Tailscale's DNS knows the address. If it stays, turn off DNS over HTTPS in Firefox.

Only devices on your Tailscale network can open it. Use `tailscale serve`, never `tailscale funnel`, which publishes to the internet. Ctrl-C in both terminals stops it.

## After the test
Answers are in `results.json` in this folder (not committed). Remove the icon from the phone, and delete the "Central phone test" passkey from its passwords.

## Files
- `server.mjs`: serves the files on 127.0.0.1 only, runs the pretend job, sends notifications, checks passkey signatures. Its keys live in memory and change on every start.
- `push.mjs`: Web Push encryption and signing without a library; tested against RFC 8291 in `tests/webPush.test.ts`.
- `public/`: the app. `screens.mjs` is the mockup, `phone.mjs` the phone features, `app.mjs` the taps and the test page, `sw.js` the background part.
