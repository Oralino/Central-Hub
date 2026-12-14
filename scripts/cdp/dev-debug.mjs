// `npm run dev:debug`: starts the dev app (`tauri dev`) with the WebView2 debug port open (9223) and its own
// WebView2 profile folder, so it runs beside an installed or release Central Hub without clashing with it
// (two apps cannot share one WebView2 profile with different arguments). Drive it with cdp.mjs.
// Ctrl-C (or killing this process) stops the whole tree: npm, cargo, the app and its WebView2 processes.
import { execFileSync, spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";

const port = process.env.CDP_PORT ?? "9223";
const env = {
  ...process.env,
  // Replaces any WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS already set in the environment.
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
  WEBVIEW2_USER_DATA_FOLDER: process.env.WEBVIEW2_USER_DATA_FOLDER ?? join(tmpdir(), "central-hub-dev-webview"),
};
console.log(`Dev app with debug port ${port}. Test it with: node scripts/cdp/cdp.mjs eval "return document.title"`);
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
process.on("exit", stopTree);
child.on("error", (e) => {
  console.error("Could not start tauri dev: " + e.message);
  process.exit(1);
});
child.on("exit", (code) => {
  stopping = true;
  process.exit(code ?? 0);
});
