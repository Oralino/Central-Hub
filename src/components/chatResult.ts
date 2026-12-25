// What a chat produced, for Overview's Result box (T-083, T-151). Free of React, so it can be tested.

/** The tools whose step names a file the agent wrote or edited. */
const WRITERS = new Set(["Write", "Edit", "MultiEdit", "NotebookEdit"]);

const norm = (p: string) => p.replace(/\\/g, "/").toLowerCase();

export function splitPath(path: string): { dir: string; name: string } {
  const clean = path.replace(/\\/g, "/");
  const i = clean.lastIndexOf("/");
  return i < 0 ? { dir: "", name: clean } : { dir: clean.slice(0, i), name: clean.slice(i + 1) };
}

/**
 * Files the agent wrote or edited that git's list (`changed`, relative paths) doesn't hold: outside the
 * repository, ignored, or in a folder without one. Newest first, each once; `created` when any step
 * wrote the whole file.
 */
export function otherOutputs(
  steps: { tool: string; detail: string; denied?: boolean }[],
  changed: string[],
): { path: string; created: boolean }[] {
  const known = changed.map(norm);
  const out = new Map<string, { path: string; created: boolean }>();
  for (let i = steps.length - 1; i >= 0; i--) {
    const { tool, detail, denied } = steps[i];
    if (denied || !WRITERS.has(tool) || !detail || detail.endsWith("…")) continue;
    const key = norm(detail);
    if (known.some((k) => key === k || key.endsWith(`/${k}`))) continue;
    const seen = out.get(key);
    if (seen) seen.created ||= tool === "Write";
    else out.set(key, { path: detail, created: tool === "Write" });
  }
  return [...out.values()];
}
