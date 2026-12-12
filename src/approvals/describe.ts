// Words and paths for showing an approval request (T-065), shared by the dialog, the docked
// card and the chat's timed-out line.
import { useEffect, useState } from "react";
import type { ApprovalRequest } from "./api";

/** `target` relative to the work folder when it is inside it, else as sent. */
export function relativePath(target: string, cwd: string): string {
  const norm = (s: string) => s.replace(/\//g, "\\").replace(/\\+$/, "");
  const root = norm(cwd);
  const t = norm(target);
  if (root && t.toLowerCase().startsWith(`${root.toLowerCase()}\\`)) return t.slice(root.length + 1);
  return target;
}

/** True when an absolute path points outside the work folder (or climbs out with `..`). */
export function outsideFolder(r: ApprovalRequest): boolean {
  if (r.kind !== "file") return false;
  const t = r.target.replace(/\//g, "\\");
  if (t.split("\\").includes("..")) return true;
  const absolute = /^[a-zA-Z]:\\/.test(t) || t.startsWith("\\");
  return absolute && relativePath(r.target, r.cwd) === r.target;
}

/** "Edit src/a.ts", "Bash npm test", "Plan approval". */
export function shortAction(r: ApprovalRequest): string {
  if (r.kind === "plan") return "Plan approval";
  if (r.kind === "file") return `${r.toolName} ${relativePath(r.target, r.cwd)}`;
  return r.target ? `${r.toolName} ${r.target}` : r.toolName;
}

/** What the request does, in words: "an edit", "a command", "a plan". */
export function actionNoun(r: ApprovalRequest): string {
  if (r.kind === "plan") return "plan";
  if (r.kind === "command") return "command";
  if (r.kind === "file") return r.toolName === "Write" ? "write" : "edit";
  return "request";
}

/** "9:42" until `atMs`, ticking every second; null when there is no deadline. */
export function useCountdown(atMs: number | null): string | null {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (atMs === null) return;
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [atMs]);
  if (atMs === null) return null;
  return clock(Math.max(0, atMs - now));
}

/** Milliseconds as m:ss. */
export function clock(ms: number): string {
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** The tool input's text field, if it is a string. */
export function inputText(r: ApprovalRequest, key: string): string | null {
  const v = r.input[key];
  return typeof v === "string" ? v : null;
}
