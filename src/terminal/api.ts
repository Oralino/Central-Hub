// Contract between the terminal artifact and the Rust `terminal` module (T-076).
// Shells live in Rust (`src-tauri/src/terminal/`); only the owner's keystrokes reach them.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";

export interface TerminalInfo {
  /** Friendly shell name for the bar ("PowerShell", "Command Prompt"). */
  shell: string;
  /** The folder the shell was started in. */
  cwd: string;
}

export function terminalOpen(id: string, cwd: string | null, cols: number, rows: number): Promise<TerminalInfo> {
  return invoke<TerminalInfo>("terminal_open", { id, cwd, cols, rows });
}

export function terminalWrite(id: string, data: string): Promise<void> {
  return invoke("terminal_write", { id, data });
}

export function terminalResize(id: string, cols: number, rows: number): Promise<void> {
  return invoke("terminal_resize", { id, cols, rows });
}

export function terminalClose(id: string): Promise<void> {
  return invoke("terminal_close", { id });
}

export function terminalIsBusy(id: string): Promise<boolean> {
  return invoke<boolean>("terminal_is_busy", { id });
}

export function onTerminalOutput(handler: (id: string, data: string) => void): Promise<UnlistenFn> {
  return listen<{ id: string; data: string }>("terminal-output", (e) => handler(e.payload.id, e.payload.data));
}

export function onTerminalExit(handler: (id: string, code: number) => void): Promise<UnlistenFn> {
  return listen<{ id: string; code: number }>("terminal-exit", (e) => handler(e.payload.id, e.payload.code));
}

/** Opens a link from the terminal in the real browser. Only http and https. */
export async function openExternal(uri: string): Promise<void> {
  let url: URL;
  try {
    url = new URL(uri);
  } catch {
    return;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return;
  await openUrl(url.href);
}
