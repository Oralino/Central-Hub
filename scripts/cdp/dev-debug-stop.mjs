// `npm run dev:debug:stop`: stops the dev app started by `npm run dev:debug`, and nothing else.
// It kills only the process tree of the dev-debug.mjs process recorded in the pid file, after checking that
// the pid is still a node process running scripts/cdp/dev-debug.mjs. NEVER stop the dev app by image name
// (`taskkill /IM central-hub.exe`, `pkill central-hub`): that also kills an installed or release Central Hub.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const pidFile = join(tmpdir(), "central-hub-dev-debug.pid");
if (!existsSync(pidFile)) {
  console.log("No dev app recorded (dev:debug is not running, or it already stopped). Nothing was touched.");
  process.exit(0);
}
const pid = Number(readFileSync(pidFile, "utf8").trim());

// Image name and command line of `p`: null when the lookup itself failed, "" when no such process exists.
function lookup(p) {
  try {
    return execFileSync(
      "powershell",
      [
        "-NoProfile",
        "-Command",
        `$q = Get-CimInstance Win32_Process -Filter 'ProcessId=${p}'; if ($q) { $q.Name + '|' + $q.CommandLine }`,
      ],
      { encoding: "utf8" },
    ).trim();
  } catch {
    return null;
  }
}

const info = Number.isInteger(pid) && pid > 0 ? lookup(pid) : "";
if (info === null) {
  console.error("Could not check the recorded process (PowerShell failed). Nothing was killed; try again.");
  process.exit(1);
}
if (!/^node(\.exe)?\|.*scripts[/\\]cdp[/\\]dev-debug\.mjs/i.test(info)) {
  rmSync(pidFile, { force: true });
  console.log("The recorded process is gone or is not dev-debug.mjs (stale pid file removed). Nothing was killed.");
  process.exit(0);
}
try {
  execFileSync("taskkill", ["/pid", String(pid), "/T", "/F"], { stdio: "ignore" });
} catch {
  // It exited between the check and the kill.
}
rmSync(pidFile, { force: true });
console.log(`Stopped the dev app (process tree of pid ${pid}). Other Central Hub processes were not touched.`);
