// Drives the running dev app (or any Chromium page) over the Chrome DevTools Protocol, so a change can be
// tested with real clicks and key presses. Start the app with `npm run dev:debug`; see README.md here.
//   node scripts/cdp/cdp.mjs eval "<js>"       run async JS in the page; `inv(cmd, args)` calls a Tauri command
//   node scripts/cdp/cdp.mjs click <x> <y>     real mouse click at CSS pixels
//   node scripts/cdp/cdp.mjs key <name>        real key press of a named key: Enter, Escape, Arrow keys, Tab, Backspace, Home, End
//   node scripts/cdp/cdp.mjs text "<text>"     type characters into the focused element
//   node scripts/cdp/cdp.mjs shot <file.png>   screenshot
//   node scripts/cdp/cdp.mjs ax "<selector>"   accessible role, name and state of the first match
// Env: CDP_PORT (default 9223), CDP_URL (only pages whose URL contains this, default any).
import { writeFileSync } from "node:fs";

const [cmd, ...args] = process.argv.slice(2);
const port = process.env.CDP_PORT ?? 9223;
const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = pages.find((t) => t.type === "page" && t.url.includes(process.env.CDP_URL ?? ""));
if (!page) throw new Error(`No page found on port ${port}. Is the app running with npm run dev:debug?`);
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));

let nextId = 0;
const logs = [];
const waiting = new Map();
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (d.id && waiting.has(d.id)) {
    waiting.get(d.id)(d);
    waiting.delete(d.id);
  } else if (d.method === "Runtime.exceptionThrown") {
    logs.push("exception: " + d.params.exceptionDetails.exception?.description);
  } else if (d.method === "Runtime.consoleAPICalled" && d.params.type === "error") {
    logs.push("console.error: " + d.params.args.map((a) => a.value ?? a.description).join(" "));
  }
};
const send = (method, params = {}) =>
  new Promise((resolve) => {
    const id = ++nextId;
    waiting.set(id, (d) => resolve(d.result ?? d.error));
    ws.send(JSON.stringify({ id, method, params }));
  });

const KEYS = {
  Enter: 13,
  Escape: 27,
  ArrowDown: 40,
  ArrowUp: 38,
  ArrowLeft: 37,
  ArrowRight: 39,
  Tab: 9,
  Backspace: 8,
  Home: 36,
  End: 35,
};

if (cmd === "eval") {
  await send("Runtime.enable");
  const res = await send("Runtime.evaluate", {
    expression: `(async()=>{const inv=window.__TAURI_INTERNALS__?.invoke; ${args[0]}})()`,
    awaitPromise: true,
    returnByValue: true,
  });
  const out = res.exceptionDetails ? res.exceptionDetails.exception?.description : res.result?.value;
  console.log(JSON.stringify(out, null, 1));
} else if (cmd === "click") {
  const [x, y] = args.map(Number);
  for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
    await send("Input.dispatchMouseEvent", {
      type,
      x,
      y,
      button: "left",
      buttons: type === "mouseReleased" ? 0 : 1,
      clickCount: 1,
    });
  }
} else if (cmd === "key") {
  // Named keys only (the page sees the right key from the virtual key code); type characters with `text`.
  const key = args[0];
  if (!(key in KEYS)) throw new Error("key supports " + Object.keys(KEYS).join(", ") + "; use text for characters.");
  const base = { key, code: key, windowsVirtualKeyCode: KEYS[key] };
  await send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...base });
  // Enter needs its character too, or buttons and forms do not react to it.
  if (key === "Enter") await send("Input.dispatchKeyEvent", { type: "char", text: String.fromCharCode(13), ...base });
  await send("Input.dispatchKeyEvent", { type: "keyUp", ...base });
} else if (cmd === "text") {
  await send("Input.insertText", { text: args[0] });
} else if (cmd === "shot") {
  const res = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(args[0], Buffer.from(res.data, "base64"));
  console.log("saved " + args[0]);
} else if (cmd === "ax") {
  const doc = await send("DOM.getDocument");
  const q = await send("DOM.querySelector", { nodeId: doc.root.nodeId, selector: args[0] });
  if (!q.nodeId) throw new Error("No element matches " + args[0]);
  const ax = await send("Accessibility.getPartialAXTree", { nodeId: q.nodeId, fetchRelatives: false });
  const n = ax.nodes[0];
  const states = (n.properties ?? [])
    .filter((p) => ["checked", "selected", "expanded", "pressed", "disabled"].includes(p.name))
    .map((p) => `${p.name}=${p.value.value}`);
  console.log(JSON.stringify({ role: n.role?.value, name: n.name?.value, states }));
} else {
  throw new Error("Unknown command. Use eval, click, key, text, shot or ax (see the top of this file).");
}
if (logs.length) console.log("PAGE ERRORS:\n" + logs.join("\n"));
ws.close();
