# T-047: Queue a message while its Strata model loads

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-12
- **Renumbered:** opened as T-044; renumbered 2026-12-11 (PR #26 also uses T-044).
- **GitHub Issue:** -

## Summary
Sending on a Strata model that isn't loaded opened the Load form but kept the message in the composer with "Load the model first", so the owner had to send again after loading. Goal: the message goes into the chat at once with a waiting line, and sends by itself once the model is ready.

## Decision
Owner approved the mockup on 2026-12-11 (shown in chat, three states):
1. Waiting: the message shows as the user's bubble, the composer clears, and a pulsing "Waiting for <model> to load · m:ss" line offers "Open Load form" and "Cancel". The Load form still opens as before.
2. Ready: the message sends by itself and the normal reply stream takes over.
3. Not sent: if the load fails, the Load form is closed without loading, or Cancel is pressed, the bubble shows "Not sent: the model wasn't loaded", with "Try again" (opens the Load form again) and "Edit message" (puts the text back in the composer).
- One queued message per chat; works for new chats and open chats. Ollama is unchanged (it already loads and sends by itself).

## Changes
- `src/components/ChatView.tsx`: `readyToSend` returns `"queue"` for a Strata model that isn't serving (opens the Load form unless that model is already loading); `sendTextChecked` then stores the message (`QueuedSend`) and clears the draft instead of keeping it in the composer. An effect listens to `strata-run` events and the Load form's close, sends the message when the run is `ready`, and marks it not sent on `failed`, on closing without loading, or when a different model was loaded. New `QueuedMessage` and `WaitingTimer` (Badge with the running dot). Sending again while a message waits is refused with a note.
- `src/strata/StrataLoadDialog.tsx`, `StrataLoadHost.tsx`, `src/system/localLoad.ts`: `onClose(startedId?)` and the `hub:strata-load-closed` event (`StrataLoadClosed`), so the chat knows whether a load started.
- Merged via [PR #29](https://github.com/Oralino/Central-Hub/pull/29): `9edcbe5` (`feat: switch models with handoff, queued Strata send, chat tasks, and full-access mode (T-046, T-047, T-048, T-049)`), merge commit `2405f90`.

### Review fixes (2026-12-11)
`code-reviewer` found 1 high and 5 medium issues; fixed:
- The queue lived in ChatView state, which unmounts on Jobs or Settings, so a waiting message was lost. It now lives in `src/chats/queuedSend.ts` (a small store with its own Strata listeners), which also makes the send run exactly once (the store changes before React re-renders).
- A failed run left from an earlier load no longer fails a new queue (only live failures from this load count).
- Closing a Load form opened elsewhere fails the message only if no load of that model is under way.
- A queued new chat that sends after the user opened another chat starts in the background instead of pulling them away.
- A "Not sent" message no longer blocks new sends.

## Verification
- `npm run typecheck`, `lint`, `format:check`, `build` pass.
- Dev mock in the browser (`npm run dev`, mock Strata load of 8 s): send on unloaded `qwen4-35b-a3b-ud-iq4_xs` shows the bubble and waiting line behind the Load form (`../shots/T-047/a-waiting-with-load-form.jpg`); Cancel in the form gives "Not sent: the model wasn't loaded" (`b-not-sent.png`); Try again, Load model: waiting badge counts (`c-waiting.png`), then the message sends by itself and the reply streams (`d-sent-after-load.jpg`). No console errors.
- After the review fixes, on the mock: a "Not sent" message survives a trip to Jobs and back; Try again, Load model, then leaving for Jobs during the load: the message still sends (the new chat appears in the list). `typecheck`, `lint`, `format:check`, `build` pass.
- Live in the Tauri app (2026-12-11): send on unloaded Strata unloaded Ollama in 2 s, queued the message, opened the Load form; the real load took about 60 s and the message sent by itself (`../shots/T-047/e-live-strata-sent.png`).
