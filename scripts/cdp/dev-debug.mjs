// `npm run dev:debug`: starts the dev app (`tauri dev`) with the WebView2 debug port open (9223) and its own
// WebView2 profile folder, so it runs beside an installed or release Central Hub without clashing with it
// (two apps cannot share one WebView2 profile with different arguments). Drive it with cdp.mjs.
// Ctrl-C (or killing this process) stops the whole tree: npm, cargo, the app and its WebView2 processes.
// Started in the background (for example by an agent)? Stop it with `npm run dev:debug:stop`, which reads the
// pid file written below and kills only this tree. Never kill by image name: that also hits a release app.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const port = process.env.CDP_PORT ?? "9223";
// Session variables of a Claude Code chat (id, messaging socket and token, child flags). When an agent
// starts the dev app they are in this environment, and the app and every CLI it runs would inherit them
// and act as a child of that chat. Dropped here; the app drops them for its own CLIs too (T-104).
const PARENT_SESSION_ENV = [
  "CLAUDECODE",
  "CLAUDE_CODE_ENTRYPOINT",
  "CLAUDE_CODE_SESSION_ID",
  "CLAUDE_CODE_MESSAGING_SOCKET",
  "CLAUDE_CODE_MESSAGING_TOKEN",
  "CLAUDE_CODE_CHILD_SESSION",
  "CLAUDE_CODE_CHILD_NOTES_DIR",
  "CLAUDE_CODE_SESSION_ATTENDED",
  "CLAUDE_CODE_AUTO_MODE_SERVER",
  "CLAUDE_PID",
];
const env = {
  ...process.env,
  // Replaces any WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS already set in the environment.
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
  WEBVIEW2_USER_DATA_FOLDER: process.env.WEBVIEW2_USER_DATA_FOLDER ?? join(tmpdir(), "central-hub-dev-webview"),
};
for (const key of PARENT_SESSION_ENV) delete env[key];
console.log(`Dev app with debug port ${port}. Test it with: node scripts/cdp/cdp.mjs eval "return document.title"`);
const pidFile = join(tmpdir(), "central-hub-dev-debug.pid");
// Refuse a second dev app while the recorded one is alive: it would overwrite the pid file, and the first could
// then no longer be stopped with `npm run dev:debug:stop`.
if (existsSync(pidFile)) {
  const other = Number(readFileSync(pidFile, "utf8").trim());
  let alive = false;
  try {
    if (Number.isInteger(other) && other > 0 && other !== process.pid) alive = process.kill(other, 0);
  } catch {
    // No such process: the file is stale.
  }
  if (alive) {
    console.error(`A dev app is already running (pid ${other}). Stop it first: npm run dev:debug:stop`);
    process.exit(1);
  }
}
writeFileSync(pidFile, String(process.pid));
const child = spawn("npm", ["run", "tauri", "dev"], { env, stdio: "inherit", shell: true });

let stopping = false;
// Kills the process tree (a plain kill would leave the app and cargo running on Windows).
function stopTree() {
  if (stopping) return;
  stopping = true;
  try {
    if (process.platform === "win32")
      execFileSync("taskkill", ["/pid", String(child.pid), "/T", "/F"], { stdio: "ignore" });
    else child.kill("SIGTERM");
  } catch {
    // Already gone.
  }
}
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"])
  process.on(signal, () => {
    stopTree();
    process.exit(0);
  });
process.on("exit", () => {
  stopTree();
  rmSync(pidFile, { force: true });
});
child.on("error", (e) => {
  console.error("Could not start tauri dev: " + e.message);
  process.exit(1);
});
child.on("exit", (code) => {
  stopping = true;
  process.exit(code ?? 0);
});
