// Drives the running dev app (or any Chromium page) over the Chrome DevTools Protocol, so a change can be
// tested with real clicks and key presses. Start the app with `npm run dev:debug`; see README.md here.
//   node scripts/cdp/cdp.mjs eval "<js>"       run JS in the page as an async function body: write `return <value>`
//                                              to print something; `inv(cmd, args)` calls a Tauri command (app only)
//   node scripts/cdp/cdp.mjs click <x> <y>     real mouse click at CSS pixels
//   node scripts/cdp/cdp.mjs key <name>        real key press of a named key: Enter, Escape, Arrow keys, Tab, Backspace, Home, End
//   node scripts/cdp/cdp.mjs text "<text>"     type characters into the focused element
//   node scripts/cdp/cdp.mjs shot <file.png>   screenshot
//   node scripts/cdp/cdp.mjs align ["<selector>"]  what is out of line, cut off or overlapping in that part, in the
//                                              open dialog, or in the whole window (align.mjs)
//   node scripts/cdp/cdp.mjs ax "<selector>"   accessible role, name and state of the first match
// Env: CDP_PORT (default 9223), CDP_URL (only pages whose URL contains this, default any).
// Exits with code 1 and a message on any failure (no app on the port, a CDP error, a call that takes over 15 s).
import { writeFileSync } from "node:fs";
import { collect, findMisaligned, report } from "./align.mjs";

const [cmd, ...args] = process.argv.slice(2);
const port = process.env.CDP_PORT ?? 9223;
const TIMEOUT_MS = 15000;

function fail(message) {
  console.error("cdp: " + message);
  process.exit(1);
}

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
const COMMANDS = ["eval", "click", "key", "text", "shot", "ax", "align"];
if (!COMMANDS.includes(cmd))
  fail(`Unknown command "${cmd ?? ""}". Use ${COMMANDS.join(", ")} (see the top of this file).`);
if ((cmd === "eval" || cmd === "text" || cmd === "shot" || cmd === "ax") && !args[0]) fail(`${cmd} needs an argument.`);
if (cmd === "click" && (args.length < 2 || args.slice(0, 2).some((a) => !Number.isFinite(Number(a)))))
  fail("click needs two numbers: x y.");
if (cmd === "key" && !(args[0] in KEYS)) fail(`key supports ${Object.keys(KEYS).join(", ")}; use text for characters.`);

let pages;
try {
  pages = await (await fetch(`http://127.0.0.1:${port}/json/list`, { headers: { connection: "close" } })).json();
} catch {
  fail(`Nothing is listening on port ${port}. Start the app with npm run dev:debug and wait for its window.`);
}
const page = pages.find((t) => t.type === "page" && t.url.includes(process.env.CDP_URL ?? ""));
if (!page) fail(`No page on port ${port} matches CDP_URL "${process.env.CDP_URL ?? ""}".`);

const ws = new WebSocket(page.webSocketDebuggerUrl);
const waiting = new Map();
const logs = [];
let nextId = 0;
const rejectAll = (why) => {
  for (const w of waiting.values()) w.reject(new Error(why));
  waiting.clear();
};
ws.onclose = () => rejectAll("The page closed the connection (a reload or crash).");
ws.onerror = () => rejectAll("Could not talk to the page.");
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (d.id && waiting.has(d.id)) {
    waiting.get(d.id).resolve(d);
    waiting.delete(d.id);
  } else if (d.method === "Runtime.exceptionThrown") {
    logs.push("exception: " + (d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text));
  } else if (d.method === "Runtime.consoleAPICalled" && d.params.type === "error") {
    logs.push("console.error: " + d.params.args.map((a) => a.value ?? a.description).join(" "));
  }
};
await new Promise((resolve, reject) => {
  ws.onopen = resolve;
  setTimeout(() => reject(new Error("Timed out connecting to the page.")), TIMEOUT_MS).unref();
}).catch((e) => fail(e.message));

// Sends one CDP call; rejects on a CDP error, a closed page or a 15 s silence.
const send = (method, params = {}) =>
  new Promise((resolve, reject) => {
    const id = ++nextId;
    const timer = setTimeout(() => {
      waiting.delete(id);
      reject(new Error(`${method} timed out after ${TIMEOUT_MS / 1000} s.`));
    }, TIMEOUT_MS);
    waiting.set(id, {
      resolve: (d) => {
        clearTimeout(timer);
        if (d.error) reject(new Error(`${method}: ${d.error.message}`));
        else resolve(d.result);
      },
      reject: (e) => {
        clearTimeout(timer);
        reject(e);
      },
    });
    ws.send(JSON.stringify({ id, method, params }));
  });

try {
  await send("Runtime.enable");
  if (cmd === "eval") {
    const res = await send("Runtime.evaluate", {
      expression: `(async()=>{const inv=window.__TAURI_INTERNALS__?.invoke; ${args[0]}})()`,
      awaitPromise: true,
      returnByValue: true,
    });
    const err = res.exceptionDetails;
    if (err) process.exitCode = 1;
    const out = err ? (err.exception?.description ?? err.text) : res.result?.value;
    console.log(
      out === undefined ? "undefined (add `return <value>` to print something)" : JSON.stringify(out, null, 1),
    );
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
    // Named keys only: the page sees the right key from the virtual key code. Characters go through `text`.
    const key = args[0];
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
  } else if (cmd === "align") {
    const res = await send("Runtime.evaluate", {
      expression: `(${collect})(${JSON.stringify(args[0] ?? null)})`,
      awaitPromise: true,
      returnByValue: true,
    });
    const err = res.exceptionDetails;
    if (err) throw new Error(err.exception?.description ?? err.text);
    if (res.result.value.error) throw new Error(res.result.value.error);
    console.log(report(res.result.value, findMisaligned(res.result.value)));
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
  }
  // Give errors the page raises in reaction to the input a moment to arrive.
  if (cmd !== "eval") await new Promise((r) => setTimeout(r, 300));
} catch (e) {
  console.error("cdp: " + e.message);
  process.exitCode = 1;
}
if (logs.length) console.log("PAGE ERRORS:\n" + logs.join("\n"));
// No process.exit here: on Windows, Node crashes when it is forced out while sockets are still closing.
ws.close();
