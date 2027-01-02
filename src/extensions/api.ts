// Contract between the Extensions tab and the Rust `extensions` module (T-005).
// Called by the components in src/extensions/; mirrors src-tauri/src/extensions/model.rs.
// Secrets never cross this boundary: env and header values are never sent to the UI, and
// arguments or URLs that look secret arrive masked and are sent back as "keep".
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Kind = "mcp" | "plugin" | "skill" | "agent" | "connector";
export type Tool = "claudeCode" | "antigravity" | "codex" | "grok" | "claudeAi";

export interface Extension {
  id: string;
  name: string;
  kind: Kind;
  tool: Tool;
  description: string | null;
  /** Display path, home folder shown as ~ */
  definedIn: string;
  /** Short lines such as "Command: node", "7 skills", "MCP server: mumo" */
  provides: string[];
  enabled: boolean;
  /** Read-only rows (connectors, project-scope servers, items inside a plugin) */
  readOnly: boolean;
  readOnlyReason: string | null;
  canToggle: boolean;
  canEdit: boolean;
  canRemove: boolean;
  /** Plugin that provides this item, if any */
  parent: string | null;
  /** Worker tools the hub passes this extension to (never written to their configs) */
  sharedWith: Tool[];
  /** Only MCP servers can be shared with other tools' workers for now */
  shareable: boolean;
  /** True when the row has a folder or file "Show in folder" can open */
  canReveal: boolean;
}

export interface ToolStatus {
  tool: Tool;
  installed: boolean;
  note: string | null;
}

export interface Inventory {
  extensions: Extension[];
  tools: ToolStatus[];
  warnings: string[];
}

/** One argument in the edit form. A masked one shows "•••••" and is kept unless replaced. */
export interface ArgField {
  value: string;
  masked: boolean;
}

/** An env variable or header. Only the name is sent; the value never leaves Rust. */
export interface SecretField {
  key: string;
  hasValue: boolean;
}

export type Transport = "stdio" | "http";

export interface McpForm {
  name: string;
  transport: Transport;
  command: string | null;
  args: ArgField[];
  /** Masked when it holds a query string or user info */
  url: string | null;
  urlMasked: boolean;
  env: SecretField[];
  headers: SecretField[];
}

/** Keep the original value at this position, or set a new one. */
export type ArgInput = { keep: number } | { set: string };
/** value null keeps the existing value stored under `key` (rename is not supported with keep). */
export interface SecretInput {
  key: string;
  value: string | null;
}

export interface McpSpec {
  name: string;
  transport: Transport;
  command: string | null;
  args: ArgInput[];
  /** null with urlKeep true keeps the stored URL */
  url: string | null;
  urlKeep: boolean;
  env: SecretInput[];
  headers: SecretInput[];
}

export type Change =
  | { op: "setEnabled"; id: string; enabled: boolean }
  | { op: "addMcp"; tool: Tool; spec: McpSpec }
  | { op: "editMcp"; id: string; spec: McpSpec }
  | { op: "removeMcp"; id: string }
  | { op: "installPlugin"; tool: Tool; target: string }
  | { op: "uninstallPlugin"; id: string }
  | { op: "undo"; changeId: string }
  /** Restores the hub-managed sections of a config file from one of its backups (T-008). */
  | { op: "restoreBackup"; backupId: string };

export interface DiffLine {
  kind: "add" | "del" | "ctx";
  text: string;
}

export interface Plan {
  planId: string;
  /** Label above `files`: "File to change", "Folder to move" or "File to move" */
  fileLabel: string;
  /** Dialog title, e.g. "Turn off gateway" */
  title: string;
  /** One line under the title, e.g. "Antigravity reads this file on its next start." */
  subtitle: string;
  /** Display paths of the files that will change */
  files: string[];
  /** Masked diff of the changed section; empty for CLI operations */
  diff: DiffLine[];
  /** For plugin install and uninstall: the command the hub will run */
  command: string | null;
  /** Display paths of the backups that will be written first */
  backups: string[];
  notes: string[];
}

export interface Applied {
  changeId: string;
  message: string;
  backups: string[];
  /** True when Undo is offered for this change */
  undoable: boolean;
}

/** One backup of a config file (T-008). */
export interface BackupEntry {
  /** Pass to `{ op: "restoreBackup", backupId }` */
  id: string;
  /** What the hub changed right after taking this backup, when known ("Turned off gateway.") */
  label: string | null;
  /** When the backup was taken, Unix seconds */
  time: number;
  /** True while Undo for that change is still possible (the file is as the hub left it) */
  undoable: boolean;
}

/** Backups of one config file, newest first. */
export interface BackupFile {
  tool: Tool;
  /** Display path of the config file, home as ~ */
  file: string;
  entries: BackupEntry[];
}

export const listExtensions = () => invoke<Inventory>("list_extensions");
export const getMcpForm = (id: string) => invoke<McpForm>("get_mcp_form", { id });
export const planChange = (change: Change) => invoke<Plan>("plan_change", { change });
export const applyChange = (planId: string) => invoke<Applied>("apply_change", { planId });
export const discardPlan = (planId: string) => invoke<void>("discard_plan", { planId });
/** Hub's own setting; not a write to another tool, so no preview. */
export const setShared = (id: string, tools: Tool[]) => invoke<void>("set_shared", { id, tools });
export const listBackups = () => invoke<BackupFile[]>("list_backups");
export const revealExtension = (id: string) => invoke<void>("reveal_extension", { id });

// Chat extension suggestions and review-before-add contract (T-211, T-212).
export type Trust = "publisherChecked" | "reviewed" | "unreviewed";
export type Runs = "online" | "local" | "plugin";

export interface CatalogueInput {
  key: string;
  label: string;
  description: string | null;
  required: boolean;
  secret: boolean;
  default: string | null;
  choices: string[];
}

export interface InstallOption {
  id: string;
  runs: Runs;
  sse: boolean;
  inputs: CatalogueInput[];
  version: string | null;
  plugin: string | null;
  tools: Tool[];
  /** Full command line or URL, then one line per variable or header the entry sets by itself. */
  shown: string;
}

export interface CatalogueEntry {
  id: string;
  kind: Kind;
  title: string;
  description: string;
  publisher: string;
  trust: Trust;
  sourceUrl: string | null;
  homepage: string | null;
  stars: number;
  topics: string[];
  options: InstallOption[];
}

/** `noServer`: the plugin works, but Codex doesn't load its online server (T-214). */
export type SignInState = "done" | "notNeeded" | "needed" | "inTool" | "noServer";

export interface AddedServer {
  tool: Tool;
  /** The extension's title; `name` is its key in the tool's config. */
  title: string;
  name: string;
  changeId: string;
  undoable: boolean;
  signIn: SignInState;
}

export type SuggestionStatus = "open" | "dismissed" | "added" | "undone";

export interface Suggestion {
  id: string;
  /** The chat's tool. */
  tool: Tool;
  reason: string;
  /** Best first, 1 to 4 entries. */
  entries: CatalogueEntry[];
  createdAtMs: number;
  status: SuggestionStatus;
  added: AddedServer[];
}

export const listSuggestions = (tool: Tool, chatId: string | null, runId: string | null) =>
  invoke<Suggestion[]>("list_extension_suggestions", { tool, chatId, runId });

export const setSuggestion = (id: string, status: SuggestionStatus, added: AddedServer[]) =>
  invoke<void>("set_extension_suggestion", { id, status, added });

/** `shown` is the option's `shown` as the owner read it: Rust refuses when the catalogue changed since. */
export const planExtension = (
  entryId: string,
  optionId: string,
  tool: Tool,
  values: Record<string, string>,
  shown: string,
) => invoke<{ plan: Plan; name: string }>("plan_extension", { entryId, optionId, tool, values, shown });

/** Numbers sign-ins and first starts, so a skip only ever ends the one on screen (T-212). */
let attempt = Date.now();

/** Whether a plugin that was just added (`name@marketplace`) brings a server or app that still needs a
 * sign-in (T-214). Signs in to nothing. */
export const pluginSignInState = (tool: Tool, name: string) =>
  invoke<"needed" | "notNeeded" | "inTool" | "noServer">("plugin_sign_in_state", { tool, name });

/** Waits for browser sign-in, up to 5 minutes; rejects with a plain sentence. `name` is a server's name,
 * or a plugin's `name@marketplace`. */
export const signInExtension = (tool: Tool, name: string) =>
  invoke<"done" | "notNeeded" | "inTool" | "noServer">("extension_sign_in", { tool, name, attempt: ++attempt });

/** Starts a just-added server that runs on this PC once, so its download is done and it is known to
 * work (T-212). Rejects with the reason it didn't; `cancelSignIn` skips it. */
export const tryExtension = (tool: Tool, name: string) =>
  invoke<void>("extension_try", { tool, name, attempt: ++attempt });

export const cancelSignIn = () => invoke<void>("extension_sign_in_cancel", { attempt });

/** Subscribes to `extension-suggestions` (no payload; caller re-lists). */
export function onSuggestionsChanged(handler: () => void): () => void {
  const un = listen("extension-suggestions", () => handler()).catch(() => null);
  return () => void un.then((f) => f?.());
}

// Discover catalogue, community search, pasted installs and updates contract (T-212).
export interface BrowseItem {
  entry: CatalogueEntry;
  installed: { tool: Tool; name: string; enabled: boolean; from?: Tool | null }[];
}

export interface BrowsePage {
  items: BrowseItem[];
  total: number;
  /** Unix seconds when the catalogue was last fetched, or null if not fetched yet. */
  fetchedAt: number | null;
}

export const browseExtensions = (q: {
  query: string;
  kind: "mcp" | "plugin" | null;
  tool: Tool | null;
  offset: number;
}) => invoke<BrowsePage>("browse_extensions", q);

export const refreshCatalogue = () => invoke<void>("refresh_extension_catalogue");

export const searchCommunity = (query: string, tool: Tool | null) =>
  invoke<BrowseItem[]>("search_community_extensions", { query, tool });

export interface Pasted {
  entry: CatalogueEntry;
  values: Record<string, string>;
  listed: CatalogueEntry | null;
}

export const readPastedExtension = (text: string) => invoke<Pasted[]>("read_pasted_extension", { text });

export interface ExtensionUpdate {
  id: string;
  tool: Tool;
  name: string;
  title: string;
  from: string;
  to: string;
}

export const listExtensionUpdates = () => invoke<ExtensionUpdate[]>("list_extension_updates");

export const planExtensionUpdate = (id: string, to: string) => invoke<Plan>("plan_extension_update", { id, to });

/** Errors from the core arrive as plain strings written for the owner. */
export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong. Try again.";
}
