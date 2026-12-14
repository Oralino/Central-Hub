// `npm run dev:debug`: starts the dev app (`tauri dev`) with the WebView2 debug port open (9223) and its own
// WebView2 profile folder, so it runs beside an installed or release Central Hub without clashing with it
// (two apps cannot share one WebView2 profile with different arguments). Drive it with cdp.mjs.
import { spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";

const port = process.env.CDP_PORT ?? "9223";
const env = {
  ...process.env,
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
  WEBVIEW2_USER_DATA_FOLDER: process.env.WEBVIEW2_USER_DATA_FOLDER ?? join(tmpdir(), "central-hub-dev-webview"),
};
console.log(`Dev app with debug port ${port}. Test it with: node scripts/cdp/cdp.mjs eval "return document.title"`);
const child = spawn("npm", ["run", "tauri", "dev"], { env, stdio: "inherit", shell: true });
child.on("exit", (code) => process.exit(code ?? 0));
