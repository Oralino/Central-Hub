// The words and badge for one tool's update state in Settings > Tools (T-132). Used by
// ToolsSection.tsx; apart from it so the texts can be tested without a page.
import type { ToolSetupStatus } from "./api";

export interface ToolStateView {
  badge: string;
  tone: "neutral" | "accent" | "success" | "warning";
  icon: "check" | "alert" | "bolt" | "clock" | "download" | "refresh";
  /** Version, what an update waits for, or why it failed. */
  detail: string;
  /** Offer "Update now". */
  canUpdate: boolean;
}

export function checkedAgo(at: number, now: number): string {
  const min = Math.floor((now - at) / 60_000);
  if (min < 1) return "checked just now";
  if (min < 60) return `checked ${min} min ago`;
  return `checked ${Math.floor(min / 60)} h ago`;
}

export function toolStateView(tool: ToolSetupStatus, auto: boolean, now: number): ToolStateView {
  // `--version` prints more than the number ("codex-cli 0.177.4", Strata's Python path).
  const version = tool.update?.installed ?? tool.version?.match(/\d+(\.\d+)+/)?.[0] ?? tool.version;
  const current = version ? `Version ${version}` : "Version unknown";
  const joinDetail = (parts: (string | null | undefined)[]) =>
    parts
      .filter((p): p is string => Boolean(p))
      .reduce((acc, part) => (!acc ? part : `${acc}${/[.!?]$/.test(acc) ? " " : ". "}${part}`), "");
  const view = (
    badge: string,
    tone: ToolStateView["tone"],
    icon: ToolStateView["icon"],
    detail: (string | null | undefined)[],
    canUpdate = false,
  ): ToolStateView => ({ badge, tone, icon, detail: joinDetail(detail), canUpdate });

  if (tool.installing) return view("Installing…", "accent", "bolt", [current]);
  if (!tool.installed) return view("Not found", "neutral", "alert", ["No path set"]);
  const u = tool.update;
  if (!u) return view("Installed", "success", "check", [current, "No update source, so it is updated by hand."]);
  const step = version && u.latest ? `${version} → ${u.latest}` : current;
  switch (u.state) {
    case "checking":
      return view("Checking…", "neutral", "refresh", [current]);
    case "upToDate":
      return view("Up to date", "success", "check", [
        u.checkedAt ? `${current}, ${checkedAgo(u.checkedAt, now)}` : current,
      ]);
    case "available":
      return view("Update available", "neutral", "download", [step, u.message], true);
    case "waiting":
      return view("Update waiting", "neutral", "clock", [step, u.message]);
    case "updating":
      return view("Updating…", "accent", "bolt", [step]);
    case "failed":
      return view(
        "Update failed",
        "warning",
        "alert",
        [step, u.message, auto ? "Central tries again at the next check." : null],
        true,
      );
    default:
      return view("Installed", "success", "check", [current, u.message]);
  }
}
