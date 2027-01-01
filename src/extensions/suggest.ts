// Pure logic for chat extension suggestions and the review dialog (T-211, T-212).
// Used by SuggestionCard, ReviewDialog, DiscoverView and ChatView; tested in tests/extensions/suggest.test.ts.
import type { CatalogueEntry, InstallOption, Runs, Tool, ToolStatus, Trust } from "./api";

const TOOL_LABEL: Record<Tool, string> = {
  claudeCode: "Claude Code",
  antigravity: "Antigravity",
  codex: "Codex",
  grok: "Grok",
  claudeAi: "claude.ai",
};

/** Tools that can receive an extension from the review dialog, in display order. */
export const REVIEW_TOOLS: Tool[] = ["claudeCode", "codex", "antigravity", "grok"];

/** Maps a chat tool to an extension tool; returns null for hub chats that have no external config. */
export function chatToolToExtensionTool(tool: string): Tool | null {
  if (tool === "claudeCode" || tool === "codex" || tool === "antigravity" || tool === "grok") return tool;
  return null;
}

/** Matches Rust `catalogue::server_name`: turns an entry title into its MCP config key. */
export function serverName(entry: CatalogueEntry): string {
  let out = "";
  let lastDash = false;
  for (const ch of entry.title.toLowerCase()) {
    if ((ch >= "a" && ch <= "z") || (ch >= "0" && ch <= "9") || ch === "_" || ch === "-") {
      if (ch === "-") {
        if (out.length > 0 && !lastDash) {
          out += "-";
          lastDash = true;
        }
      } else {
        out += ch;
        lastDash = false;
      }
    } else if (out.length > 0 && !lastDash) {
      out += "-";
      lastDash = true;
    }
  }
  const finalName = out
    .replace(/^-+|-+$/g, "")
    .slice(0, 64)
    .replace(/-+$/, "");
  return finalName || "server";
}

/** First install option that supports the chat's tool, falling back to the first option overall (T-212). */
export function pickDefaultOption(entry: CatalogueEntry, chatTool: Tool | null): InstallOption | null {
  if (chatTool) {
    const match = entry.options.find((o) => o.tools.includes(chatTool));
    if (match) return match;
  }
  return entry.options[0] ?? null;
}

/** True when at least one install option of the entry supports the chat's tool, or when opened outside a chat (T-212). */
export function chatToolSupported(entry: CatalogueEntry, chatTool: Tool | null): boolean {
  if (!chatTool) return true;
  return entry.options.some((o) => o.tools.includes(chatTool));
}

const RUNS_LABEL: Record<Runs, string> = {
  online: "Runs online",
  local: "On your PC",
  plugin: "Plugin",
};

/** Distinct labels for an entry's install options; duplicates of the same `runs` are numbered. */
export function optionLabels(options: readonly InstallOption[]): { id: string; label: string }[] {
  const totals = new Map<Runs, number>();
  for (const o of options) totals.set(o.runs, (totals.get(o.runs) ?? 0) + 1);
  const seen = new Map<Runs, number>();
  return options.map((o) => {
    const base = RUNS_LABEL[o.runs];
    if ((totals.get(o.runs) ?? 0) <= 1) return { id: o.id, label: base };
    const n = (seen.get(o.runs) ?? 0) + 1;
    seen.set(o.runs, n);
    return { id: o.id, label: `${base} (${n})` };
  });
}

/** Muted summary line under an entry on SuggestionCard (e.g. "From supabase.com, runs online"). */
export function entryMetaLine(entry: CatalogueEntry, chatTool: Tool): string {
  const opt = pickDefaultOption(entry, chatTool);
  if (!opt) return `From ${entry.publisher}`;
  if (opt.runs === "online") return `From ${entry.publisher}, runs online`;
  if (opt.runs === "local") return `From ${entry.publisher}, runs on your PC`;
  const target = opt.tools.length === 1 ? TOOL_LABEL[opt.tools[0]] : TOOL_LABEL.claudeCode;
  return `From ${entry.publisher}, ${target} plugin`;
}

export interface ToolChoice {
  tool: Tool;
  label: string;
  supported: boolean;
  installed: boolean;
  disabled: boolean;
  /** Plain-word reason shown beside a disabled checkbox, never only in a tooltip. */
  reason: string | null;
}

/** Availability and disable reason for each review tool given an install option and installed tools.
 * When `claudeHasForGrok` is true, Claude Code already has this server and Grok loads `~/.claude.json`. */
export function toolChoices(
  option: InstallOption,
  statuses: readonly ToolStatus[],
  claudeHasForGrok = false,
): ToolChoice[] {
  const byTool = new Map(statuses.map((s) => [s.tool, s]));
  return REVIEW_TOOLS.map((tool) => {
    const status = byTool.get(tool);
    const installed = status ? status.installed : true;
    const supported = option.tools.includes(tool);
    if (!installed) {
      return { tool, label: TOOL_LABEL[tool], supported, installed, disabled: true, reason: "Not installed" };
    }
    if (!supported) {
      const reason =
        option.runs === "plugin" ? `${formatToolList(option.tools)} plugin only` : "Not supported by this option";
      return { tool, label: TOOL_LABEL[tool], supported, installed, disabled: true, reason };
    }
    if (tool === "grok" && option.runs !== "plugin" && claudeHasForGrok) {
      return {
        tool,
        label: TOOL_LABEL[tool],
        supported,
        installed,
        disabled: true,
        reason: "Grok gets it from Claude Code",
      };
    }
    return { tool, label: TOOL_LABEL[tool], supported, installed, disabled: false, reason: null };
  });
}

/** Initial ticked tools: the chat's own tool when set, or the first installed supported tool from Discover (T-212). */
export function initialSelectedTools(
  option: InstallOption,
  statuses: readonly ToolStatus[],
  chatTool: Tool | null,
  claudeHasForGrok = false,
): Tool[] {
  const choices = toolChoices(option, statuses, claudeHasForGrok);
  if (!chatTool) {
    const first = choices.find((c) => !c.disabled);
    return first ? [first.tool] : [];
  }
  const choice = choices.find((c) => c.tool === chatTool);
  return choice && !choice.disabled ? [chatTool] : [];
}

/** Formats tool names into plain English ("Codex", "Claude Code and Codex", "Claude Code, Codex and Antigravity"). */
export function formatToolList(tools: readonly Tool[]): string {
  const names = tools.map((t) => TOOL_LABEL[t]);
  if (names.length === 0) return "";
  if (names.length === 1) return names[0];
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

/** What Antigravity's `/mcp` menu calls it: a plugin's name comes without its marketplace (T-214). */
export function menuName(name: string): string {
  return name.split("@")[0];
}

/** Instructions for tools whose online MCP sign-in happens inside their own terminal UI. */
export function inToolSignInText(tool: Tool, name: string): string {
  if (tool === "grok") {
    return `Central can't start this sign-in. Run grok in a terminal, type /mcps, pick ${menuName(name)} and press i to sign in.`;
  }
  return `Central can't start this sign-in. Run agy in a terminal, type /mcp, pick ${menuName(name)} and choose Authenticate.`;
}

/** For a plugin whose online server its tool doesn't load; the chat still goes on with its skills (T-214). */
export function noServerText(title: string, tool: Tool): string {
  return `${TOOL_LABEL[tool]} doesn't load the online server of this plugin, only its skills. To use ${title} itself, add its MCP server: search for it in Discover, or paste its address in Add your own.`;
}

/** Where a sign-in happens, for the line shown while waiting. Codex reaches a plugin's service through
 * an app in the owner's ChatGPT account (T-214). */
export function signInWaitText(title: string, tool: Tool, plugin: boolean): string {
  if (plugin && tool === "codex") return `Waiting for you to connect ${title} to ChatGPT in your browser, for Codex`;
  return `Waiting for you to sign in to ${title} for ${TOOL_LABEL[tool]} in your browser`;
}

/** Automatic chat follow-up sent after an extension is added to the chat's tool. */
export function followUpText(title: string, tools: readonly Tool[]): string {
  return `${title} is added to ${formatToolList(tools)}. Continue with my last request.`;
}

/** Primary button label in ReviewDialog: "Add anyway" for unreviewed, "Add and sign in" for online without inputs (T-212). */
export function addButtonLabel(option: InstallOption, isPhone = false, trust?: Trust): string {
  if (trust === "unreviewed") return "Add anyway";
  if (!isPhone && option.runs === "online" && !option.inputs.some((i) => i.required)) return "Add and sign in";
  return "Add";
}

/** Trust badge text and publisher subtitle prefix (T-212). */
export function trustCopy(trust: Trust): { badge: string; publisherPrefix: string } {
  if (trust === "publisherChecked") return { badge: "Publisher checked", publisherPrefix: "Published from" };
  if (trust === "unreviewed") return { badge: "Not reviewed", publisherPrefix: "Published by" };
  return { badge: "Reviewed", publisherPrefix: "Published by" };
}

/** Keys of required inputs that are still empty after trimming; an empty one with a default uses that. */
export function missingRequiredInputs(option: InstallOption, values: Record<string, string>): string[] {
  return option.inputs.filter((i) => i.required && !i.default && !(values[i.key] ?? "").trim()).map((i) => i.key);
}

/** The values this option asks for: pasted ones may belong to another way of running it (T-212). */
export function knownValues(option: InstallOption, values: Record<string, string>): Record<string, string> {
  return Object.fromEntries(option.inputs.filter((i) => values[i.key]).map((i) => [i.key, values[i.key]]));
}

/** Only https links are opened from catalogue entries. */
export function isSafeHttpsUrl(url: string | null | undefined): url is string {
  if (!url) return false;
  try {
    return new URL(url).protocol === "https:";
  } catch {
    return false;
  }
}

/** Initial letter for the extension's monochrome tile. */
export function entryInitial(title: string): string {
  const first = title.trim().charAt(0);
  return first ? first.toUpperCase() : "?";
}
