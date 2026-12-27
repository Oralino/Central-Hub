// The phone screens as sample data and HTML. Nothing here comes from the owner's PC. Each screen is
// { title, sub?, back?, html, dock?, flush? }; app.mjs draws it and handles the taps (data-do).
import icons from "/icons.mjs";
import { live, unlockName } from "/phone.mjs";

export const icon = (name, size = 20) =>
  `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${icons[name] ?? ""}</svg>`;
export const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

const LOGOS = { claude: ["claude-code"], gemini: ["antigravity"], strata: ["strata"], codex: ["codex-on-dark", "codex-on-light"], ollama: ["ollama-on-dark", "ollama-on-light"] };
const logo = (p) =>
  LOGOS[p].map((f, i) => `<img src="/providers/${f}.svg" alt="" class="${LOGOS[p].length > 1 ? (i ? "on-light" : "on-dark") : ""}">`).join("");
const mark = (p) => `<span class="mark">${LOGOS[p] ? logo(p) : icon(p, 18)}</span>`;
const badge = (kind, text, i) => `<span class="badge ${kind}">${i ? icon(i, 13) : kind === "run" ? '<i class="dot live"></i>' : ""}${text}</span>`;
const item = (href, lead, title, sub, end = icon("chev-r", 16)) =>
  `<a class="item" href="#/${href}">${lead}<span class="grow"><span class="t tr">${title}</span><span class="s tr">${sub}</span></span><span class="mut row">${end}</span></a>`;
const h = (text, end = "") => `<h2 class="h">${text}<span>${end}</span></h2>`;
const act = (name, label, cls = "", extra = "") => `<button class="btn ${cls}" data-do="${name}" ${extra}>${label}</button>`;

/** What the owner changed while looking around. Lives until the app is closed. */
export const state = {
  needs: ["command", "finish"],
  messages: [],
  stepsOpen: false,
  merged: false,
  job: "tasks",
  tool: "overview",
  filter: "all",
  confirm: localStorage.getItem("phone-test.confirm") !== "off",
  light: localStorage.getItem("phone-test.light") === "on",
};

const TASKS = ["Read the checkout page", "Move the form into its own component", "Add the address fields", "Check the card number while typing", "Write the tests", "Fix the narrow layout", "Review the changes", "Merge into the job branch"];
const strip = (done, running = 1) => `<div class="strip" aria-hidden="true">${TASKS.map((_, i) => `<i class="${i < done ? "d" : i < done + running ? "r" : ""}"></i>`).join("")}</div>`;

const CHATS = [
  ["claude", "Make the checkout page faster on phones", "acme-shop", badge("warn", "Needs you", "alert")],
  ["gemini", "Compare three date pickers", "acme-shop", badge("run", "Working")],
  ["claude", "Why does the invoice total round wrong?", "billing-api", "42m"],
  ["strata", "Summarise the meeting notes", "No project", "2h"],
  ["codex", "Add a dark theme to the docs", "docs-site", "Yesterday"],
];
const chatRow = ([p, title, project, end], i) =>
  item("chat", mark(p), title, project, i === 0 && !state.needs.includes("command") ? badge("run", "Working") : end);
const greeting = () => ["Good morning", "Good afternoon", "Good evening"][Math.min(2, Math.max(0, Math.floor((new Date().getHours() - 6) / 6)))];

const NEEDS = {
  command: `<div class="card stack"><div class="row">${mark("claude")}<span class="grow"><span class="t">Run a command</span><span class="small mut" style="display:block">Make the checkout page faster on phones</span></span><span class="mut small">2m</span></div>
    <div class="box code">npm install zod</div>
    <div class="btns">${act("deny", "Deny")}${act("allow", "Allow once", "primary")}</div>
    <button class="btn" data-do="allow-always">Always allow npm install in this project</button></div>`,
  finish: `<div class="card stack"><div class="row">${mark("jobs")}<span class="grow"><span class="t">Checkout redesign is ready</span><span class="small mut" style="display:block">Job 142: 8 tasks done, review and QA passed</span></span><span class="mut small">9m</span></div>
    <a class="btn primary" href="#/review">Review 6 changed files</a></div>`,
};

const jobNow = () => live.job?.running ? live.job : { running: true, done: 3, total: 8, current: TASKS[3] };

const DIFF = `<div class="code diff"><div class="at">src/checkout/AddressFields.tsx, line 12</div><div>  export function AddressFields() {</div><div class="del">-   const [zip, setZip] = useState();</div><div class="add">+   const [zip, setZip] = useState("");</div><div class="add">+   const valid = /^\\d{5}$/.test(zip);</div><div>    return (</div><div class="del">-     &lt;input value={zip} /&gt;</div><div class="add">+     &lt;Field label="ZIP code" value={zip}</div><div class="add">+       error={!valid &amp;&amp; "Five digits"} /&gt;</div><div>    );</div><div>  }</div></div>`;
const FILES = [["src/checkout/AddressFields.tsx", "+38 -4"], ["src/checkout/Checkout.tsx", "+12 -96"], ["src/checkout/CardNumber.tsx", "+54"], ["tests/checkout.test.tsx", "+71"], ["src/checkout/checkout.css", "+9 -3"], ["package.json", "+1"]];
const changedFiles = () => FILES.map(([f, n]) => `<button class="item" data-do="file" data-name="${f}"><span class="mut">${icon("diff", 18)}</span><span class="grow tr mono small">${f}</span><span class="mono small sec">${n}</span></button>`).join("");

const meter = (label, used, note) =>
  `<div class="stack" style="gap:6px;padding:12px 0"><div class="row"><span class="grow">${label}</span><span class="mono small ${used >= 75 ? "warn" : "sec"}">${used}% used</span></div><div class="meter"><i class="${used >= 75 ? "w" : ""}" style="width:${used}%"></i></div><span class="small mut">${note}</span></div>`;
const toggle = (name, label, note, on) =>
  `<div class="item"><span class="grow"><span class="t">${label}</span><span class="s">${note}</span></span><button class="switch" role="switch" aria-checked="${on}" aria-label="${label}" data-do="${name}"></button></div>`;

const TOOLS = {
  overview: () => `${h("Context")}${meter("This chat", 41, "82k of 200k tokens, $1.12 so far")}${h("Now", "2 of 4 steps")}
    <ul class="list"><li class="item">${icon("check", 18)}<span>Measure the page</span></li><li class="item">${icon("check", 18)}<span>Shrink the images</span></li><li class="item run"><i class="dot live"></i><span>Check the form's input</span></li><li class="item mut"><i class="dot"></i><span>Measure again</span></li></ul>
    ${h("Team", "1 working")}<div class="list">${item("chat", mark("gemini"), "Gemini coder", "Writing the size checks", badge("run", "Working"))}${item("chat", mark("codex"), "Codex reviewer", "Waiting for the changes", "")}</div>`,
  changes: () => `<div class="list">${changedFiles()}</div>`,
  files: () => `<div class="field">${icon("search", 18)}<input placeholder="Find a file" aria-label="Find a file"></div><div class="list" style="margin-top:8px">${["src", "public", "tests"].map((f) => `<button class="item" data-do="later">${icon("folder", 18)}<span class="grow">${f}</span>${icon("chev-r", 16)}</button>`).join("")}${["package.json", "README.md"].map((f) => `<button class="item" data-do="later">${icon("file", 18)}<span class="grow">${f}</span></button>`).join("")}</div>`,
  terminal: () => `<div class="code box" style="min-height:300px">PS acme-shop&gt; npm test\n\n<span class="ok">PASS</span>  checkout.test.tsx\n<span class="ok">PASS</span>  cart.test.tsx\n\nTests: 24 passed, 24 total\nTime:  3.1 s\n\nPS acme-shop&gt; _</div>`,
  browser: () => `<div class="field small">${icon("globe", 18)}<span class="grow tr mono">localhost:3000/checkout</span>${icon("refresh", 18)}</div><div class="card stack" style="margin-top:12px;min-height:300px"><strong>Checkout</strong><div class="field">Name</div><div class="field">Address</div><div class="btn">Pay $48.00</div></div><p class="small mut" style="margin-top:8px">A live picture of the page on your PC. Taps and typing go to that page.</p>`,
};

const composer = () => `<div class="composer"><textarea rows="1" placeholder="Message Central" aria-label="Message" id="msg"></textarea>
  <div class="row"><button class="icon" data-do="attach" aria-label="Attach a photo or file">${icon("paperclip")}</button>
  <button class="pick" data-do="model" aria-haspopup="dialog">${logo("claude")}<span class="tr">Opus 5.6</span>${icon("chev-d", 14)}</button>
  <button class="pick" data-do="mode" aria-haspopup="dialog"><span class="tr">Accept edits</span>${icon("chev-d", 14)}</button><span class="grow"></span>
  <button class="sendbtn" data-do="send" aria-label="Send">${icon("send", 18)}</button></div></div>`;

const tabsFor = (name, options, current) =>
  `<div class="seg" role="group" aria-label="${name}">${options.map(([v, l]) => `<button data-do="pick" data-key="${name}" data-value="${v}" aria-pressed="${v === current}">${l}</button>`).join("")}</div>`;

export const screens = {
  home() {
    const j = jobNow();
    const n = state.needs.length;
    return {
      title: "Central",
      end: `<button class="icon" data-do="new-chat" aria-label="New chat">${icon("plus", 22)}</button>`,
      html: `<p class="mut">${greeting()}</p><p class="big">${n ? `${n} ${n === 1 ? "thing is" : "things are"} waiting for you` : "Nothing needs you"}</p>
        ${n ? `<a class="btn primary" style="margin-top:12px" href="#/needs">See what's waiting</a>` : ""}
        ${h("Running now")}<a class="card stack" style="display:flex;color:inherit;text-decoration:none" href="#/job"><div class="row"><span class="grow tr">Checkout redesign</span>${j.running ? badge("run", `${j.done} of ${j.total}`) : badge("ok", "Done", "check")}</div>${strip(j.done)}<span class="small mut tr">${esc(j.current)}</span></a>
        ${h("Pick up where you left off")}<div class="list">${CHATS.slice(0, 4).map(chatRow).join("")}</div>
        <p class="small mut" style="margin-top:20px">412k tokens today, $3.10 on the API in 7 days, 14 tasks merged</p>`,
    };
  },
  chats: () => ({
    title: "Chats",
    end: `<button class="icon" data-do="new-chat" aria-label="New chat">${icon("plus", 22)}</button>`,
    html: `<div class="stack"><div class="field">${icon("search", 18)}<input placeholder="Search all chats" aria-label="Search all chats"></div>
      ${tabsFor("filter", [["all", "All"], ["acme-shop", "acme-shop"], ["billing-api", "billing-api"], ["docs-site", "docs-site"]], state.filter)}</div>
      <div class="list" style="margin-top:8px">${CHATS.filter((c) => state.filter === "all" || c[2] === state.filter).map(chatRow).join("")}</div>`,
  }),
  chat: () => ({
    title: "Faster checkout page",
    sub: "acme-shop, branch faster-checkout",
    back: "chats",
    end: `<a class="icon" href="#/tools" aria-label="Changes, files, terminal and browser">${icon("panel", 22)}</a>`,
    dock: composer(),
    html: `<div class="chat"><div class="me">Make the checkout page faster on phones. The images look like the slow part.</div>
      <div><button class="fold" data-do="steps" aria-expanded="${state.stepsOpen}">${icon(state.stepsOpen ? "chev-d" : "chev-r", 16)}Worked for 1m 48s, 9 steps</button>
      ${state.stepsOpen ? `<div class="steps">Read src/checkout/Checkout.tsx<br>Ran npm run build<br>Edited 6 images<br>Read src/checkout/checkout.css</div>` : ""}
      <p class="ai">The images were most of it. I replaced six large ones, and the page now loads in 1.2 seconds instead of 3.8. The form also needs a small library to check its input, so I'm asking before I install it.</p></div>
      ${state.needs.includes("command") ? NEEDS.command : `<p class="small mut">You answered the request to run npm install zod.</p>`}
      ${state.messages.map((m) => `<div class="me">${esc(m)}</div><p class="ai">This is the mockup, so your message went nowhere. In the real app the reply appears here word by word.</p>`).join("")}</div>`,
  }),
  tools: () => ({
    title: "Faster checkout page",
    sub: "acme-shop",
    back: "chat",
    dock: state.tool === "terminal" ? `<div class="keys">${["Esc", "Tab", "Ctrl", "Up", "Down", "|", "/", "-"].map((k) => `<button data-do="later">${k}</button>`).join("")}</div><div class="field"><input class="mono" placeholder="Type a command" aria-label="Command" autocapitalize="off" autocorrect="off" spellcheck="false">${icon("send", 18)}</div>` : "",
    html: `${tabsFor("tool", [["overview", "Overview"], ["changes", "Changes"], ["files", "Files"], ["terminal", "Terminal"], ["browser", "Browser"]], state.tool)}<div style="margin-top:16px">${TOOLS[state.tool]()}</div>`,
  }),
  jobs: () => {
    const j = jobNow();
    return {
      title: "Jobs",
      end: `<button class="icon" data-do="new-job" aria-label="New job">${icon("plus", 22)}</button>`,
      html: `${h("Running")}<div class="list">${item("job", mark("jobs"), "Checkout redesign", `acme-shop, ${j.done} of ${j.total} tasks, $2.40`, badge("run", "Running"))}</div>
        ${h("Finished")}<div class="list">${item("review", mark("jobs"), "Invoice PDF export", "billing-api, 5 tasks, $1.85", state.merged ? badge("ok", "Merged", "check") : badge("warn", "Review", "eye"))}${item("job", mark("jobs"), "Search page filters", "acme-shop, 6 tasks", badge("ok", "Merged", "check"))}${item("job", mark("jobs"), "Upgrade the test runner", "docs-site, stopped at task 2", badge("bad", "Failed", "alert"))}</div>`,
    };
  },
  job() {
    const j = jobNow();
    const tasks = TASKS.map((t, i) => {
      const s = i < j.done ? `<span class="ok">${icon("check", 18)}</span>` : i === j.done ? `<span class="run row" style="width:18px;justify-content:center"><i class="dot live"></i></span>` : `<span class="mut row" style="width:18px;justify-content:center"><i class="dot"></i></span>`;
      return `<li class="item">${s}<span class="grow"><span class="t">${t}</span><span class="s">${i < j.done ? "Done" : i === j.done ? "Working now" : "Waiting"}, ${["Sonnet coder", "Gemini coder"][i % 2]}</span></span></li>`;
    }).join("");
    const body = {
      tasks: `<ul class="list">${tasks}</ul>`,
      agents: `<div class="list">${item("job", mark("claude"), "Opus 5.6 (lead)", "Planning and reviewing, 88k tokens", badge("run", "Working"))}${item("job", mark("claude"), "Sonnet coder", "Task 3, 41k tokens", "Idle")}${item("job", mark("gemini"), "Gemini coder", "Task 4, 63k tokens", badge("run", "Working"))}</div>`,
      log: `<div class="code box">14:02:11  lead     assigned task 4\n14:02:13  gemini   reading CardNumber.tsx\n14:02:31  gemini   editing CardNumber.tsx\n14:02:58  gemini   running npm test\n14:03:04  gemini   24 passed</div>`,
    }[state.job];
    return {
      title: "Checkout redesign",
      sub: "Job 142 in acme-shop",
      back: "jobs",
      html: `<div class="stack"><div class="row"><span class="big grow">${j.done} of ${j.total} done</span>${j.running ? badge("run", "Running") : badge("ok", "Done", "check")}</div>${strip(j.done)}<p class="small mut">12 minutes, 192k tokens, $2.40 of your $10.00 limit</p>
        ${tabsFor("job", [["tasks", "Tasks"], ["agents", "Agents"], ["log", "Log"]], state.job)}</div>${body}
        <div style="margin-top:16px">${act("stop-job", `${icon("stop", 18)}Stop job`, "danger wide")}</div>`,
    };
  },
  review: () => ({
    title: "Review changes",
    sub: "6 files, 185 added, 103 removed",
    back: "needs",
    dock: state.merged ? `<p class="ok row" style="min-height:44px">${icon("check", 18)}Merged into main</p>` : `<div class="btns">${act("comment", "Add comment")}${act("merge", "Merge", "primary")}</div>`,
    html: `<div class="row" style="flex-wrap:wrap">${badge("ok", "Review passed", "check")}${badge("ok", "24 tests passed", "check")}</div><div class="list" style="margin-top:8px">${changedFiles()}</div>${h("AddressFields.tsx")}<div class="box" style="padding:0;overflow:hidden">${DIFF}</div>`,
  }),
  needs: () => ({
    title: "Needs you",
    html: state.needs.length ? `<div class="stack">${state.needs.map((n) => NEEDS[n]).join("")}</div>` : `<div class="stack" style="align-items:center;text-align:center;padding-top:60px"><span class="ok">${icon("check", 32)}</span><p>Nothing needs you</p><p class="small mut">Requests from agents and finished jobs show up here, and as a notification.</p>${act("reset", "Show the samples again")}</div>`,
  }),
  more: () => ({
    title: "More",
    html: `<div class="list">${item("test", mark("phone"), "Test this phone", "Check what works before we build it")}</div>${h("Central")}
      <div class="list">${item("usage", mark("usage"), "Usage and plans", "Claude Code 44% used, resets 7:51 PM")}${item("roster", mark("roster"), "Roster", "Your team of agents")}${item("extensions", mark("extensions"), "Extensions", "MCP servers, plugins, skills, agents")}${item("computer", mark("cpu"), "This computer", "Memory and local models")}${item("settings", mark("settings"), "Settings", "Phone access, notifications, theme")}</div>`,
  }),
  usage: () => ({
    title: "Usage and plans",
    back: "more",
    html: `${h("Plans")}<div class="list">${meter("Claude Code, 5 hours", 44, "Resets at 7:51 PM")}${meter("Claude Code, week", 78, "Resets on Thursday")}${meter("Antigravity, 5 hours", 9, "Resets at 9:20 PM")}</div>
      ${h("Today")}<p class="big">412k <span class="small mut">tokens</span></p><div class="list" style="margin-top:8px">${item("usage", mark("claude"), "Claude Code", "Included in the plan", '<span class="mono small">268k</span>')}${item("usage", mark("gemini"), "Antigravity", "Included in the plan", '<span class="mono small">121k</span>')}${item("usage", mark("strata"), "Strata", "On this PC", '<span class="mono small">23k</span>')}</div>`,
  }),
  roster: () => ({
    title: "Roster",
    back: "more",
    html: `${h("Checkout team")}<div class="list">${item("roster", mark("claude"), "Lead: Opus 5.6", "Plans, reviews and merges")}${item("roster", mark("claude"), "Sonnet coder", "Writer, medium effort")}${item("roster", mark("gemini"), "Gemini coder", "Writer")}${item("roster", mark("codex"), "Codex reviewer", "Read only")}</div><div style="margin-top:16px">${act("later", `${icon("plus", 18)}Add agent`, "wide")}</div>`,
  }),
  extensions: () => ({
    title: "Extensions",
    back: "more",
    html: `<div class="field">${icon("search", 18)}<input placeholder="Search extensions" aria-label="Search extensions"></div>${h("MCP servers")}<div class="list">${toggle("ext", "Browser tools", "Claude Code, Codex", true)}${toggle("ext", "GitHub", "Claude Code", true)}</div>${h("Skills")}<div class="list">${toggle("ext", "Release notes", "Claude Code", false)}</div>`,
  }),
  computer: () => ({
    title: "This computer",
    back: "more",
    html: `<div class="list">${meter("Graphics memory", 62, "14.9 of 24 GB")}${meter("Memory", 48, "30.6 of 64 GB")}</div>${h("Local models")}<div class="list">${item("computer", mark("strata"), "Local light coder", "Strata, needs 18 GB", "Not loaded")}</div><div style="margin-top:16px">${act("later", "Load model", "wide")}</div>`,
  }),
  settings: () => ({
    title: "Settings",
    back: "more",
    html: `${h("Phone access")}<div class="list">${toggle("confirm", `Confirm risky steps with ${unlockName}`, "Terminal, merges, deletes, Full access and settings", state.confirm)}
      <div class="item">${mark("phone")}<span class="grow"><span class="t">This phone</span><span class="s">Added today</span></span></div>
      <div class="item">${mark("tablet")}<span class="grow"><span class="t">Old tablet</span><span class="s">Last used 3 weeks ago</span></span><button class="btn" data-do="remove-phone">Remove</button></div></div>
      ${h("Notifications")}<div class="list">${toggle("ext", "Needs you", "Requests from agents", true)}${toggle("ext", "Finished and failed jobs", "One notification per job", true)}${toggle("ext", "Job progress", "Updates every few tasks", false)}</div>
      ${h("Look")}<div class="list">${toggle("light", "Light theme", "Dark is the default", state.light)}</div>`,
  }),
};
