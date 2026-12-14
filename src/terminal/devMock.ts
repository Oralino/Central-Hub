// A fake shell for browser preview (npm run dev) without the Tauri backend: prints a prompt, echoes
// what is typed and answers a few words. It stands in for the Rust `terminal` module only.
import type { UnlistenFn } from "@tauri-apps/api/event";
import type { TerminalInfo } from "./api";

interface MockShell {
  line: string;
  cwd: string;
  busy: boolean;
}

const shells = new Map<string, MockShell>();
const outputListeners = new Set<(id: string, data: string) => void>();
const exitListeners = new Set<(id: string, code: number) => void>();

const DIM = "\x1b[90m";
const GREEN = "\x1b[32m";
const RED = "\x1b[31m";
const WARN = "\x1b[33m";
const BLUE = "\x1b[34m";
const RESET = "\x1b[0m";

function emit(id: string, data: string) {
  for (const l of outputListeners) l(id, data);
}

function prompt(sh: MockShell): string {
  return `${GREEN}PS${RESET} ${DIM}${sh.cwd}>${RESET} `;
}

function run(id: string, sh: MockShell, command: string) {
  const [word, ...rest] = command.trim().split(/\s+/);
  switch (word) {
    case "":
      break;
    case "exit":
      emit(id, `${DIM}logout${RESET}\r\n`);
      shells.delete(id);
      for (const l of exitListeners) l(id, 0);
      return;
    case "ls":
      emit(id, `${BLUE}src${RESET}  ${BLUE}tests${RESET}  Cargo.toml  README.md\r\n`);
      break;
    case "colors":
      emit(
        id,
        `${GREEN}ok${RESET} ${RED}error${RESET} ${WARN}warning${RESET} ${BLUE}path${RESET} ${DIM}dim${RESET}\r\n`,
      );
      break;
    case "flood": {
      let out = "";
      for (let i = 1; i <= 400; i++) out += `line ${i} of a long output, with some text to fill the row nicely\r\n`;
      emit(id, out);
      break;
    }
    case "wide":
      emit(id, `${"0123456789".repeat(24)}\r\n`);
      break;
    case "unicode":
      emit(id, "caf\u00e9 \u20ac \u2713 \u{1F600}\r\n");
      break;
    case "busy":
      sh.busy = true;
      emit(id, `${DIM}running... (press Ctrl+C or Stop)${RESET}\r\n`);
      window.setTimeout(() => {
        sh.busy = false;
      }, 10_000);
      break;
    default:
      emit(id, `${DIM}mock shell:${RESET} you typed "${[word, ...rest].join(" ")}"\r\n`);
  }
  emit(id, prompt(sh));
}

export async function terminalOpen(
  id: string,
  cwd: string | null,
  _cols: number,
  _rows: number,
): Promise<TerminalInfo> {
  if (shells.has(id)) throw new Error("That terminal is already open.");
  const shell: MockShell = { line: "", cwd: cwd ?? "C:\\Users\\you", busy: false };
  shells.set(id, shell);
  // A Terminals dock shell (T-094) is the owner's shell in a held worker's worktree (the shell id
  // is hashed by then, so the folder tells them apart).
  const banner = shell.cwd.includes("\\hub\\job-")
    ? `${DIM}Mock shell in a held worker's worktree. The worker is paused until you hand it back. Try: ls, colors, exit${RESET}`
    : `${DIM}Mock shell for browser preview. Try: colors, flood, wide, unicode, busy, exit${RESET}`;
  window.setTimeout(() => emit(id, `${banner}\r\n${prompt(shell)}`), 30);
  return { shell: "PowerShell", cwd: shell.cwd };
}

export async function terminalWrite(id: string, data: string): Promise<void> {
  const sh = shells.get(id);
  if (!sh) throw new Error("That terminal is not open.");
  for (const ch of data) {
    if (ch === "\r") {
      emit(id, "\r\n");
      const command = sh.line;
      sh.line = "";
      run(id, sh, command);
      if (!shells.has(id)) return;
    } else if (ch === "\x7f") {
      if (sh.line.length > 0) {
        sh.line = sh.line.slice(0, -1);
        emit(id, "\b \b");
      }
    } else if (ch === "\x03") {
      sh.line = "";
      sh.busy = false;
      emit(id, `^C\r\n${prompt(sh)}`);
    } else if (ch >= " " && !ch.startsWith("\x1b")) {
      sh.line += ch;
      emit(id, ch);
    }
  }
}

export async function terminalResize(_id: string, _cols: number, _rows: number): Promise<void> {}

export async function terminalClose(id: string): Promise<void> {
  shells.delete(id);
}

export async function terminalIsBusy(id: string): Promise<boolean> {
  return shells.get(id)?.busy ?? false;
}

export async function onTerminalOutput(handler: (id: string, data: string) => void): Promise<UnlistenFn> {
  outputListeners.add(handler);
  return () => outputListeners.delete(handler);
}

export async function onTerminalExit(handler: (id: string, code: number) => void): Promise<UnlistenFn> {
  exitListeners.add(handler);
  return () => exitListeners.delete(handler);
}

export async function openExternal(uri: string): Promise<void> {
  if (/^https?:\/\//i.test(uri)) window.open(uri, "_blank", "noopener,noreferrer");
}
