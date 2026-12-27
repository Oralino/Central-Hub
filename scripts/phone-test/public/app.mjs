// Draws the current screen, handles taps, and runs the test page. Sample screens are in
// screens.mjs; everything that touches the real phone is in phone.mjs.
import { esc, icon, screens, state } from "/screens.mjs";
import * as phone from "/phone.mjs";

const $ = (id) => document.getElementById(id);
const TABS = [
  ["home", "Home", "monitor"],
  ["chats", "Chats", "chat"],
  ["jobs", "Jobs", "jobs"],
  ["needs", "Needs you", "alert"],
  ["more", "More", "more"],
];
const PARENT = { chat: "chats", tools: "chats", job: "jobs", review: "needs", needs: "needs", home: "home", chats: "chats", jobs: "jobs" };
const route = () => location.hash.replace(/^#\/?/, "") || "home";

// ---- The test page ----
const RESULTS = "phone-test.results";
const results = JSON.parse(localStorage.getItem(RESULTS) ?? "{}");
let busy = "";

function record(id, ok, note) {
  results[id] = { ok, note };
  localStorage.setItem(RESULTS, JSON.stringify(results));
  sendResults();
  if (route() === "test") draw();
}
function sendResults() {
  const plain = Object.fromEntries(Object.entries(results).map(([k, v]) => [k, `${v.ok ? "works" : "does not work"}: ${v.note}`]));
  phone.post("/api/results", { phone: phone.phoneId, browser: navigator.userAgent, results: plain }).catch(() => {});
}

const button = (name, label, cls = "") =>
  `<button class="btn ${cls}" data-do="${name}" ${busy === name ? "disabled" : ""}>${busy === name ? "Working..." : label}</button>`;
const ask = (id, question, options) =>
  `<p class="small sec">${question}</p><div class="btns">${options.map(([label, ok]) => `<button class="btn" data-do="say" data-id="${id}" data-ok="${ok}" data-note="${label}">${label}</button>`).join("")}</div>`;

const TESTS = [
  ["installed", "On the home screen", () =>
    phone.isInstalled()
      ? "Opened from the home screen, full screen."
      : phone.isApple
        ? "In Safari, tap Share, then Add to Home Screen. Open it from there and come back to this page."
        : `In ${phone.isFirefox ? "Firefox" : "Chrome"}, open the menu and tap Install or Add to home screen. Open it from there and come back to this page.`, () => ""],
  ["notifications", "Notifications allowed", () => "Lets your PC reach this phone. Do this after opening the app from the home screen.", () => button("notify-on", "Turn on notifications")],
  ["locked", "Notification with the phone locked", () => "Tap the button, then lock your phone. It should arrive after about 10 seconds.", () => button("push-hello", "Send in 10 seconds") + ask("locked", "Did it arrive while locked?", [["Yes", 1], ["No", 0]])],
  ["buttons", "Allow and Deny on a notification", () => phone.isApple ? "iPhones are expected to leave the buttons out, so tapping should open Needs you instead." : "Tap Allow on the notification itself. The app should not need to open.", () => button("push-approval", "Send in 5 seconds") + ask("buttons", "What did you get?", [["Buttons", 1], ["Only a tap", 0]])],
  ["progress", "Live job progress", () => {
    const j = phone.live.job;
    return j?.running ? `Running now: ${j.done} of ${j.total}. Lock your phone and watch the notifications.` : "Starts a pretend job of about 50 seconds. Lock your phone and watch how the notifications behave.";
  }, () => button("start-job", "Start the job") + ask("progress", "How did it look?", [["One, updating", 1], ["Several", 0], ["None", 0]])],
  ["reconnect", "Coming back after a break", () => "Switch to another app or lock the phone for a minute, then come back. This fills in by itself.", () => ""],
  ["unlock", `Risky steps with ${phone.unlockName}`, () => `Your phone makes a passkey, and your PC checks its signature. It asks to save one named "Central phone test"; you can delete it later in your passwords.`, () => phone.hasPasskey() ? button("passkey-check", `Confirm with ${phone.unlockName}`) : button("passkey-set", `Set up ${phone.unlockName}`)],
  ["badge", "Number on the app icon", () => "Puts a 3 on the icon. Go to the home screen to look.", () => button("badge", "Show 3 on the icon") + ask("badge", "Is there a number or a dot?", [["Number", 1], ["Dot", 1], ["Nothing", 0]])],
  ["photo", "Attach a photo", () => "Pick or take one. It stays on this phone.", () => `<label class="btn">Choose a photo<input type="file" accept="image/*" id="photo" hidden></label>`],
];

screens.test = () => {
  const done = TESTS.filter(([id]) => results[id]).length;
  return {
    title: "Test this phone",
    back: "more",
    html: `<p class="sec">${done} of ${TESTS.length} checked. Results are saved on your PC, beside the test.</p>
      <div class="list" style="margin-top:8px">${TESTS.map(([id, title, how, controls], i) => {
        const r = results[id];
        return `<section class="test"><div class="row"><span class="num ${r ? (r.ok ? "ok" : "bad") : ""}">${r ? icon(r.ok ? "check" : "x", 15) : i + 1}</span><h2 class="grow" style="font-weight:500">${title}</h2></div>
          ${r ? `<p class="small ${r.ok ? "ok" : "bad"}">${r.ok ? "Works" : "Doesn't work"}: ${esc(r.note)}</p>` : ""}<p class="small mut">${how()}</p>${controls()}</section>`;
      }).join("")}</div>
      <div style="margin-top:16px">${button("clear-tests", "Clear the results", "wide")}</div>`,
  };
};

/** Runs one test step and writes down a failure instead of losing it. */
async function step(name, id, fn) {
  busy = name;
  draw();
  try {
    const note = await fn();
    if (note) record(id, true, note);
  } catch (e) {
    record(id, false, e.name === "NotAllowedError" ? "Cancelled or not allowed" : e.message);
  } finally {
    busy = "";
    if (route() === "test") draw();
  }
}

// ---- Drawing ----
let shown = "";
function draw() {
  const name = screens[route()] ? route() : "home";
  const s = screens[name]();
  const top = $("main").scrollTop;
  const draft = $("msg")?.value;
  $("top").className = s.back ? "sub" : "";
  $("top").innerHTML = `${s.back ? `<a class="icon" href="#/${s.back}" aria-label="Back">${icon("arrow-left", 22)}</a>` : ""}<h1 class="tr">${s.title}${s.sub ? `<small class="tr">${s.sub}</small>` : ""}</h1>${s.end ?? ""}`;
  $("main").innerHTML = s.html;
  $("dock").innerHTML = s.dock ?? "";
  if (draft && $("msg")) $("msg").value = draft;
  const current = PARENT[name] ?? "more";
  $("tabs").innerHTML = TABS.map(
    ([id, label, i]) => `<a href="#/${id}" ${id === current ? 'aria-current="page"' : ""}>${icon(i, 22)}${label}${id === "needs" && state.needs.length ? `<span class="count">${state.needs.length}<span hidden> waiting</span></span>` : ""}</a>`,
  ).join("");
  $("main").scrollTop = shown === name ? top : 0;
  if (shown && shown !== name) $("main").focus({ preventScroll: true });
  shown = name;
}

let toastTimer;
function toast(text) {
  $("toast").textContent = text;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => ($("toast").textContent = ""), 3500);
}

let opener = null;
function openSheet(html) {
  opener = document.activeElement;
  $("sheet").innerHTML = `<div class="panel stack" role="dialog" aria-modal="true" aria-labelledby="sheet-title">${html}</div>`;
  $("sheet").hidden = false;
  $("app").inert = true;
  $("sheet").querySelector("button")?.focus();
}
function closeSheet() {
  $("sheet").hidden = true;
  $("app").inert = false;
  if (opener?.isConnected) opener.focus();
}

/** A risky step: always names what happens, then asks for Face ID unless the setting is off. */
let pending = null;
function confirmRisky(title, detail, label, danger, run) {
  pending = run;
  openSheet(`<h2 id="sheet-title">${title}</h2><p class="sec">${detail}</p>
    ${state.confirm && !phone.hasPasskey() ? `<p class="small mut">The first time, your phone asks to save a passkey named "Central phone test".</p>` : ""}
    <div class="btns"><button class="btn" data-do="close">Cancel</button><button class="btn ${danger ? "danger" : "primary"}" data-do="confirm">${state.confirm ? `${label} with ${phone.unlockName}` : label}</button></div>`);
}
const choices = (title, options, chosen) =>
  openSheet(`<h2 id="sheet-title">${title}</h2><div class="list">${options.map(([t, s]) => `<button class="item" data-do="close"><span class="grow"><span class="t">${t}</span><span class="s">${s}</span></span>${t === chosen ? icon("check") : ""}</button>`).join("")}</div>`);

function answer(text) {
  state.needs = state.needs.filter((n) => n !== "command");
  toast(text);
  draw();
}

// ---- Taps ----
const actions = {
  close: closeSheet,
  confirm: async () => {
    const run = pending;
    try {
      // Making the passkey already asks for the face or finger, so the first time that is the check.
      if (state.confirm) await (phone.hasPasskey() ? phone.confirmWithPasskey() : phone.setUpPasskey());
    } catch (e) {
      return toast(e.name === "NotAllowedError" ? "Not confirmed, nothing changed" : e.message);
    }
    closeSheet();
    run();
  },
  pick: (d) => {
    state[d.key] = d.value;
    draw();
  },
  steps: () => {
    state.stepsOpen = !state.stepsOpen;
    draw();
  },
  allow: () => answer("Allowed once"),
  "allow-always": () => answer("npm install is now allowed in acme-shop"),
  deny: () => answer("Denied"),
  reset: () => {
    state.needs = ["command", "finish"];
    state.merged = false;
    draw();
  },
  send: () => {
    const text = $("msg").value.trim();
    if (!text) return;
    state.messages.push(text);
    $("msg").value = "";
    draw();
    $("main").scrollTop = $("main").scrollHeight;
  },
  attach: () => choices("Attach", [["Take a photo", "Uses the camera"], ["Photo library", "Pictures and screenshots"], ["File from this phone", "Copied to your PC"], ["File in this project", "On your PC"]]),
  model: () => choices("Model", [["Opus 5.6", "Claude Code, 56% left"], ["Sonnet 5.6", "Claude Code, 56% left"], ["Gemini Neon", "Antigravity, 91% left"], ["Local light coder", "Strata, not loaded"]], "Opus 5.6"),
  mode: () => choices("What the agent may do", [["Ask", "Asks before each change"], ["Accept edits", "Edits files, asks before commands"], ["Plan", "Reads only"], ["Full access", `Asks for ${phone.unlockName} when you turn it on`]], "Accept edits"),
  "new-chat": () => choices("New chat in", [["acme-shop", "C:/Projects/acme-shop"], ["billing-api", "C:/Projects/billing-api"], ["docs-site", "C:/Projects/docs-site"], ["No project", "A loose chat"]]),
  "new-job": () => choices("New job in", [["acme-shop", "Checkout team"], ["billing-api", "Checkout team"], ["docs-site", "Docs team"]]),
  merge: () =>
    confirmRisky("Merge into main?", "Adds 6 changed files from hub/job-142 to main in acme-shop on your PC. Nothing is pushed to GitHub.", "Merge", false, () => {
      state.merged = true;
      state.needs = state.needs.filter((n) => n !== "finish");
      toast("Job 142 merged into main");
      draw();
    }),
  "stop-job": () => confirmRisky("Stop this job?", "Stops 3 agents. Finished tasks stay in the job branch, and unfinished work is kept in its worktrees.", "Stop job", true, () => toast("Only a mockup, the job keeps going")),
  "remove-phone": () => confirmRisky("Remove Old tablet?", "It loses access at once and has to be paired again.", "Remove", true, () => toast("Old tablet removed")),
  comment: () => toast("Opens a comment on the line you tap"),
  file: (d) => toast(`Opens the changes in ${d.name}`),
  later: () => toast("Only drawn in this mockup"),
  ext: (d, el) => el.setAttribute("aria-checked", el.getAttribute("aria-checked") !== "true"),
  light: () => {
    state.light = !state.light;
    localStorage.setItem("phone-test.light", state.light ? "on" : "off");
    theme();
    draw();
  },

  // The test page
  say: (d) => record(d.id, d.ok === "1", d.note),
  "notify-on": () => step("notify-on", "notifications", async () => (await phone.turnOnNotifications(), "Allowed, and your PC has this phone's address")),
  "push-hello": () => step("push-hello", "locked", () => push("hello", 10)),
  "push-approval": () => step("push-approval", "buttons", () => push("approval", 5)),
  "start-job": () => step("start-job", "progress", async () => void (await phone.post("/api/job"))),
  "passkey-set": () => step("passkey-set", "unlock", async () => void (await phone.setUpPasskey())),
  "passkey-check": () => step("passkey-check", "unlock", async () => (await phone.confirmWithPasskey(), "Your PC checked the signature")),
  badge: () =>
    step("badge", "badge", async () => {
      if (!navigator.setAppBadge) throw new Error("This browser can't put a number on the icon");
      await navigator.setAppBadge(3);
    }),
  "clear-tests": () => {
    for (const k of Object.keys(results)) delete results[k];
    localStorage.removeItem(RESULTS);
    navigator.clearAppBadge?.().catch(() => {});
    checkInstalled();
    draw();
  },
};
// The switch in Settings shares its name with the sheet's button, so it is told apart by its role.
const setConfirm = () => {
  const set = (on) => {
    state.confirm = on;
    localStorage.setItem("phone-test.confirm", on ? "on" : "off");
    draw();
  };
  if (!state.confirm) return set(true);
  confirmRisky("Turn off confirmation?", "Anyone holding this phone unlocked can then use the terminal, merge and delete on your PC without another check.", "Turn off", true, () => set(false));
};

/** Asks the PC to send; the phone's answer to "did it arrive" is what counts as the result. */
async function push(kind, delay) {
  const { sent } = await phone.post("/api/push", { kind, delay });
  const refused = sent.find((s) => s.status !== 201);
  if (refused) throw new Error(`The push service answered ${refused.status || "nothing"}. ${refused.detail}`);
}

document.addEventListener("click", (e) => {
  if (e.target === $("sheet")) return closeSheet();
  const el = e.target.closest("[data-do]");
  if (!el) return;
  if (el.dataset.do === "confirm" && el.getAttribute("role") === "switch") return setConfirm();
  void actions[el.dataset.do]?.(el.dataset, el);
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !$("sheet").hidden) closeSheet();
});
document.addEventListener("input", (e) => {
  if (e.target.id !== "msg") return;
  e.target.style.height = "auto";
  e.target.style.height = `${e.target.scrollHeight}px`;
});
document.addEventListener("change", (e) => {
  if (e.target.id !== "photo" || !e.target.files[0]) return;
  const file = e.target.files[0];
  record("photo", true, `${file.type || "picture"}, ${Math.round(file.size / 1024)} KB`);
});
window.addEventListener("hashchange", () => {
  closeSheet();
  draw();
});

// ---- Start ----
function theme() {
  document.documentElement.classList.toggle("dark", !state.light);
  document.querySelector('meta[name="theme-color"]').content = state.light ? "#ffffff" : "#000000";
}
function checkInstalled() {
  if (phone.isInstalled()) record("installed", true, "Opened from the home screen");
}
phone.onLive((type, data) => {
  if (type === "online") {
    $("offline").hidden = data;
    $("offline").innerHTML = data ? "" : `${icon("alert", 18)}<span>Can't reach your PC. Check that it's on, the test is running, and Tailscale is on here. Trying again...</span>`;
    // The PC forgets phones when the test restarts, so give it this one's address again.
    if (data && phone.pushSupported() && Notification.permission === "granted" && results.notifications?.ok) phone.subscribe().catch(() => {});
    if (data) sendResults();
  }
  if (type === "away" && data.seconds >= 5)
    record("reconnect", data.missing === 0, `Away ${data.seconds} s, ${data.updates} updates caught up in ${data.took} ms, ${data.missing} missing`);
  if (type === "answer") {
    record("buttons", true, `${data.answer === "allow" ? "Allow" : "Deny"} reached your PC from the notification`);
    answer(data.answer === "allow" ? "Allowed from the notification" : "Denied from the notification");
  }
  if (type === "job" && ["home", "jobs", "job", "test"].includes(route())) draw();
});
navigator.serviceWorker?.addEventListener("message", (e) => {
  if (e.data.open) location.hash = e.data.open.replace(/^\/#/, "");
});
theme();
draw();
checkInstalled();
phone.connect();
if ("serviceWorker" in navigator) navigator.serviceWorker.register("/sw.js").catch((e) => console.warn(e));
