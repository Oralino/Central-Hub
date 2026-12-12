import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from "react";
import { api } from "../chats/client";
import type { ChatTool, Effort, Engine, LocalSource, LocalSourceId, ModelCatalog, ModelFamily } from "../chats/api";
import { quotaForTarget } from "../chats/quotaHelper";
import type { ProviderQuota } from "../usage/api";
import { Menu, MenuButton, MenuGroup, MenuItem, MenuNote, MenuSeparator } from "../ui";
import { api as strataApi } from "../strata/client";

// New-chat pickers (T-011, mockup approved 2026-12-10): model grouped by how it's paid
// for, thinking level, and folder. Used by ChatView's composer when no chat is open; the
// choice is remembered in localStorage ("hub.newChat": ids and a folder path only).
// T-033 (mockup approved 2026-12-11) adds the Local · API sources and the Engine picker.

export interface NewChatPicks {
  tool: ChatTool;
  model: string;
  effort: Effort | null;
  folder: string | null;
  /** A Local · API source when the model is one of its models; null for Claude Code and Antigravity */
  source: LocalSourceId | null;
  /** How a Local · API chat runs; ignored for the other tools */
  engine: Engine;
}

const LOCAL_IDS: LocalSourceId[] = ["ollama", "strata", "freellm", "anthropic", "openai"];
/** Sources that are servers on this PC: an empty list may fill once the owner starts one. */
const LOCAL_SERVERS: LocalSourceId[] = ["ollama", "strata", "freellm"];
export const ENGINE_LABEL: Record<Engine, string> = { claudeCode: "Claude Code tools", plain: "Plain chat" };

/** True when a local server had nothing to list, so the next menu open asks again. */
export const localStale = (c: ModelCatalog) =>
  c.local.some((s) => LOCAL_SERVERS.includes(s.id) && s.models.length === 0);

const PICKS_KEY = "hub.newChat";
export const EFFORT_LABEL: Record<Effort, string> = {
  low: "Low",
  medium: "Medium",
  high: "High",
  xhigh: "Extra high",
  max: "Max",
};
let catalogCache: Promise<ModelCatalog> | null = null;

/** How long a list with a local server down is kept before the next menu open asks again. */
const STALE_MS = 15_000;

/**
 * The model list, read once per session (Antigravity's takes a few seconds). An Antigravity
 * error is retried at once; a local server that listed nothing is re-checked after STALE_MS,
 * so starting Ollama later shows up without probing on every open.
 */
function loadCatalog() {
  catalogCache ??= api
    .listModels()
    .then((c) => {
      if (c.antigravityError) catalogCache = null;
      else if (localStale(c)) setTimeout(() => (catalogCache = null), STALE_MS);
      return c;
    })
    .catch((e) => {
      catalogCache = null;
      throw e;
    });
  return catalogCache;
}

/** Strata's installed model ids, read once per session and again on each menu open (T-041). */
let strataCache: Promise<string[]> | null = null;
function loadStrataInstalled(fresh = false) {
  if (fresh || !strataCache) {
    strataCache = strataApi
      .strataModels()
      .then((models) => models.map((m) => m.id))
      .catch(() => {
        strataCache = null;
        return [];
      });
  }
  return strataCache;
}

/**
 * The catalog with Strata's installed models listed under Strata like Ollama's, served or not
 * (T-041, owner request): a model that isn't loaded is loaded from the This computer card's
 * switch, or Send opens its Load form. Pure, so it can be tested.
 */
export function withStrataInstalled(c: ModelCatalog | null, installed: string[]): ModelCatalog | null {
  if (!c || installed.length === 0) return c;
  return {
    ...c,
    local: c.local.map((s) => {
      if (s.id !== "strata") return s;
      const extra = installed.filter((id) => !s.models.some((m) => m.id === id));
      const models = [...s.models, ...extra.map((id) => ({ id, label: id, efforts: [] }))];
      return { ...s, models, note: null, engines: s.engines.length > 0 ? s.engines : ["claudeCode", "plain"] };
    }),
  };
}

function savedPicks(): Partial<NewChatPicks> {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(PICKS_KEY) ?? "{}");
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? (parsed as Partial<NewChatPicks>) : {};
  } catch {
    return {};
  }
}

/** Picks state plus the catalog; the folder defaults to the project the owner was last in. */
export function useNewChatPicks(defaultFolder: string | null) {
  const [served, setCatalog] = useState<ModelCatalog | null>(null);
  const [strataInstalled, setStrataInstalled] = useState<string[]>([]);
  const catalog = useMemo(() => withStrataInstalled(served, strataInstalled), [served, strataInstalled]);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [picks, setPicksState] = useState<NewChatPicks>(() => {
    const s = savedPicks();
    const effort: Effort | null =
      s.effort === null
        ? null
        : typeof s.effort === "string" && s.effort in EFFORT_LABEL
          ? (s.effort as Effort)
          : "medium";
    return {
      tool: s.tool === "antigravity" ? "antigravity" : "claudeCode",
      model: typeof s.model === "string" ? s.model : "opus",
      effort,
      folder: "folder" in s ? (typeof s.folder === "string" ? s.folder : null) : (defaultFolder ?? null),
      source: LOCAL_IDS.find((id) => id === s.source) ?? null,
      engine: s.engine === "plain" ? "plain" : "claudeCode",
    };
  });
  const prevDefault = useRef(defaultFolder);
  useEffect(() => {
    if (defaultFolder && defaultFolder !== prevDefault.current) {
      setPicksState((p) => ({ ...p, folder: defaultFolder }));
    }
    prevDefault.current = defaultFolder;
  }, [defaultFolder]);
  const reloadCatalog = useCallback(() => {
    let alive = true;
    setCatalogError(null);
    loadCatalog()
      .then((c) => alive && setCatalog(c))
      .catch((e) => alive && setCatalogError(typeof e === "string" ? e : "Couldn't read the model list."));
    return () => {
      alive = false;
    };
  }, []);
  useEffect(() => reloadCatalog(), [reloadCatalog]);
  const reloadStrata = useCallback((fresh = false) => {
    void loadStrataInstalled(fresh).then(setStrataInstalled);
  }, []);
  useEffect(() => reloadStrata(), [reloadStrata]);
  const setPicks = useCallback((next: NewChatPicks | ((prev: NewChatPicks) => NewChatPicks)) => {
    setPicksState((prev) => {
      const value = typeof next === "function" ? next(prev) : next;
      try {
        localStorage.setItem(PICKS_KEY, JSON.stringify(value));
      } catch {
        /* storage blocked: the choice lasts for this session only */
      }
      return value;
    });
  }, []);
  const source = (picks.source && catalog?.local.find((s) => s.id === picks.source)) || null;
  const family =
    catalog &&
    (picks.source
      ? (source?.models ?? [])
      : picks.tool === "claudeCode"
        ? catalog.claudeInstalled
          ? catalog.claude
          : []
        : catalog.antigravity
    ).find((f) => f.id === picks.model);
  const effort = family ? fitEffort(family, picks.effort) : picks.effort;
  // The engine the source can run: the remembered one, else its first.
  // No engine (so no Engine picker, and the permission picker stays) until the model is listed.
  const engine: Engine | null =
    source && family ? (source.engines.includes(picks.engine) ? picks.engine : (source.engines[0] ?? null)) : null;
  return { catalog, catalogError, reloadCatalog, reloadStrata, picks, setPicks, family, effort, source, engine };
}

/** Closest effort the family offers: the same one, else medium, else its first. */
export function fitEffort(f: ModelFamily, e: Effort | null): Effort | null {
  if (f.efforts.length === 0) return null;
  if (e && f.efforts.includes(e)) return e;
  return f.efforts.includes("medium") ? "medium" : f.efforts[0];
}

export interface ModelPick {
  tool: ChatTool;
  model: string;
  source: LocalSourceId | null;
}

/** Matches a catalog family id (e.g. "opus") against either itself or a full model id ("claude-opus-4-6"). */
export function sameModelId(a: string, b: string): boolean {
  if (!a || !b) return false;
  const la = a.toLowerCase();
  const lb = b.toLowerCase();
  if (la === lb) return true;
  return la.includes(`-${lb}-`) || la.endsWith(`-${lb}`) || lb.includes(`-${la}-`) || lb.endsWith(`-${la}`);
}

function findFamily(catalog: ModelCatalog | null, pick: ModelPick | null): ModelFamily | null {
  if (!catalog || !pick || !pick.model) return null;
  const list = pick.source
    ? (catalog.local.find((s) => s.id === pick.source)?.models ?? [])
    : pick.tool === "claudeCode"
      ? catalog.claudeInstalled
        ? catalog.claude
        : []
      : pick.tool === "antigravity"
        ? catalog.antigravity
        : [];
  return list.find((f) => sameModelId(f.id, pick.model)) ?? null;
}

function quotaHint(
  quotas: ProviderQuota[] | undefined,
  quotaWarnPct: number | null | undefined,
  tool: ChatTool,
  modelId: string,
  isCurrent: boolean,
  fallbackHint?: string,
): ReactNode {
  const q = quotas ? quotaForTarget(quotas, tool, modelId, null) : null;
  const pct = q ? Math.round(q.remainingPct) : null;
  const low = pct !== null && quotaWarnPct !== null && quotaWarnPct !== undefined && pct <= quotaWarnPct;
  const pctText = pct !== null ? `${pct}% left${low ? " · low" : ""}` : fallbackHint;
  const text = isCurrent ? (pctText ? `current · ${pctText}` : "current") : pctText;
  if (!text) return undefined;
  return low ? <span className="text-warning">{text}</span> : text;
}

type FoldKey = "claude" | "antigravity" | "local";
const FOLD_KEY = "hub.modelGroups";

/** Which model-picker groups are folded (T-033), remembered in localStorage. */
function useFoldedGroups() {
  const [folded, setFolded] = useState<Record<FoldKey, boolean>>(() => {
    try {
      const s: unknown = JSON.parse(localStorage.getItem(FOLD_KEY) ?? "{}");
      const o = s && typeof s === "object" ? (s as Record<string, unknown>) : {};
      return { claude: o.claude === true, antigravity: o.antigravity === true, local: o.local === true };
    } catch {
      return { claude: false, antigravity: false, local: false };
    }
  });
  const toggle = useCallback((key: FoldKey) => {
    setFolded((prev) => {
      const next = { ...prev, [key]: !prev[key] };
      try {
        localStorage.setItem(FOLD_KEY, JSON.stringify(next));
      } catch {
        /* storage blocked: folds last for this session only */
      }
      return next;
    });
  }, []);
  return [folded, toggle] as const;
}

/** Reusable model picker menu for both new chats and switching models in an open chat (T-046). */
export function ModelMenu({
  catalog,
  catalogError,
  onOpen,
  value,
  currentTarget,
  triggerLabel,
  onPickModel,
  onPickLocal,
  quotas,
  quotaWarnPct,
  footer,
  triggerRef,
}: {
  catalog: ModelCatalog | null;
  catalogError?: string | null;
  onOpen?: () => void;
  value: ModelPick | null;
  currentTarget?: ModelPick | null;
  triggerLabel?: string;
  onPickModel: (tool: ChatTool, family: ModelFamily) => void;
  onPickLocal: (sourceId: LocalSourceId, family: ModelFamily) => void;
  quotas?: ProviderQuota[];
  quotaWarnPct?: number | null;
  footer?: ReactNode;
  triggerRef?: RefObject<HTMLButtonElement | null>;
}) {
  const family = findFamily(catalog, value);
  const label =
    triggerLabel ??
    (family
      ? !value?.source && value?.tool === "antigravity" && family.id.startsWith("claude")
        ? `${family.label} · Antigravity`
        : family.label
      : catalog
        ? "Pick a model"
        : "Models…");
  const [folded, toggleFold] = useFoldedGroups();
  const summary = (inside: boolean, count: number) =>
    inside && family ? family.label : `${count} ${count === 1 ? "model" : "models"}`;
  const pickInClaude = !!value && !value.source && value.tool === "claudeCode";
  const pickInAgy = !!value && !value.source && value.tool === "antigravity";

  return (
    <Menu
      label="Model"
      placement="top-start"
      width={footer ? 348 : 288}
      onOpen={onOpen}
      trigger={(trigger) => (
        <MenuButton
          trigger={{
            ...trigger,
            ref: (el) => {
              trigger.ref(el);
              if (triggerRef) triggerRef.current = el;
            },
          }}
          icon="sparkle"
          aria-label={`Model: ${label}`}
        >
          {label}
        </MenuButton>
      )}
    >
      {catalog ? (
        <>
          <MenuGroup
            label="Claude Code · plan"
            note={catalog.claudeInstalled ? null : "Claude Code isn't installed."}
            collapsed={folded.claude}
            onToggle={() => toggleFold("claude")}
            summary={catalog.claudeInstalled ? summary(pickInClaude, catalog.claude.length) : "Not installed"}
          >
            {catalog.claudeInstalled &&
              catalog.claude.map((f) => {
                const isSelected =
                  !!value && !value.source && value.tool === "claudeCode" && sameModelId(value.model, f.id);
                const isCurrent =
                  !!currentTarget &&
                  !currentTarget.source &&
                  currentTarget.tool === "claudeCode" &&
                  sameModelId(currentTarget.model, f.id);
                return (
                  <MenuItem
                    key={f.id}
                    checked={isSelected}
                    hint={quotaHint(quotas, quotaWarnPct, "claudeCode", f.id, isCurrent)}
                    onSelect={() => onPickModel("claudeCode", f)}
                  >
                    {f.label}
                  </MenuItem>
                );
              })}
          </MenuGroup>
          <MenuGroup
            label="Antigravity · quota"
            note={catalog.antigravityError}
            collapsed={folded.antigravity}
            onToggle={() => toggleFold("antigravity")}
            summary={catalog.antigravityError ? "Unavailable" : summary(pickInAgy, catalog.antigravity.length)}
          >
            {catalog.antigravity.map((f) => {
              const isSelected =
                !!value && !value.source && value.tool === "antigravity" && sameModelId(value.model, f.id);
              const isCurrent =
                !!currentTarget &&
                !currentTarget.source &&
                currentTarget.tool === "antigravity" &&
                sameModelId(currentTarget.model, f.id);
              return (
                <MenuItem
                  key={f.id}
                  checked={isSelected}
                  hint={quotaHint(
                    quotas,
                    quotaWarnPct,
                    "antigravity",
                    f.id,
                    isCurrent,
                    f.id.startsWith("claude") ? "via Antigravity" : undefined,
                  )}
                  onSelect={() => onPickModel("antigravity", f)}
                >
                  {f.label}
                </MenuItem>
              );
            })}
          </MenuGroup>
          <MenuGroup
            label="Local · API"
            collapsed={folded.local}
            onToggle={() => toggleFold("local")}
            summary={summary(
              !!value?.source,
              catalog.local.reduce((n, s) => n + s.models.length, 0),
            )}
          >
            {catalog.local.map((s) => (
              <div key={s.id} role="group" aria-label={s.label}>
                <MenuNote>{s.note ? `${s.label}: ${s.note}` : s.label}</MenuNote>
                {s.models.map((f) => {
                  const isSelected = value?.source === s.id && sameModelId(value.model, f.id);
                  const isCurrent = currentTarget?.source === s.id && sameModelId(currentTarget.model, f.id);
                  return (
                    <MenuItem
                      key={f.id}
                      checked={isSelected}
                      hint={isCurrent ? `current · ${s.hint}` : s.hint}
                      onSelect={() => onPickLocal(s.id, f)}
                    >
                      {f.label}
                    </MenuItem>
                  );
                })}
              </div>
            ))}
          </MenuGroup>
        </>
      ) : (
        <MenuNote>{catalogError ?? "Reading the model list…"}</MenuNote>
      )}
      {footer}
    </Menu>
  );
}

/** Engine picker for Local · API models (Claude Code tools vs Plain chat). */
export function EngineMenu({
  source,
  engine,
  onChange,
}: {
  source: LocalSource;
  engine: Engine;
  onChange: (engine: Engine) => void;
}) {
  return (
    <Menu
      label="Engine"
      placement="top-start"
      width={272}
      trigger={(trigger) => (
        <MenuButton trigger={trigger} icon="tool" aria-label={`Engine: ${ENGINE_LABEL[engine]}`}>
          {ENGINE_LABEL[engine]}
        </MenuButton>
      )}
    >
      <MenuNote>How this chat runs</MenuNote>
      <MenuItem
        checked={engine === "claudeCode"}
        description={
          source.engines.includes("claudeCode")
            ? "Reads, edits and runs commands in the folder"
            : (source.toolsNote ?? `Not available for ${source.label}.`)
        }
        disabled={!source.engines.includes("claudeCode")}
        onSelect={() => onChange("claudeCode")}
      >
        {ENGINE_LABEL.claudeCode}
      </MenuItem>
      <MenuItem
        checked={engine === "plain"}
        description="Text only, saved in the hub. Any model."
        onSelect={() => onChange("plain")}
      >
        {ENGINE_LABEL.plain}
      </MenuItem>
    </Menu>
  );
}

/** Thinking-effort picker for model families that expose effort levels. */
export function ThinkingMenu({
  efforts,
  effort,
  onChange,
}: {
  efforts: Effort[];
  effort: Effort | null;
  onChange: (effort: Effort) => void;
}) {
  const effortLabel = EFFORT_LABEL[effort ?? "medium"];
  return (
    <Menu
      label="Thinking"
      placement="top-start"
      width={176}
      trigger={(trigger) => (
        <MenuButton trigger={trigger} icon="cpu" aria-label={`Thinking: ${effortLabel}`}>
          {effortLabel}
        </MenuButton>
      )}
    >
      <MenuNote>Thinking</MenuNote>
      {efforts.map((e) => (
        <MenuItem key={e} checked={effort === e} onSelect={() => onChange(e)}>
          {EFFORT_LABEL[e]}
        </MenuItem>
      ))}
    </Menu>
  );
}

export function NewChatControls({
  catalog,
  catalogError,
  reloadCatalog,
  reloadStrata,
  picks,
  setPicks,
  family,
  effort,
  source,
  engine,
}: ReturnType<typeof useNewChatPicks>) {
  const pickModel = (tool: ChatTool, f: ModelFamily) =>
    setPicks({ ...picks, tool, source: null, model: f.id, effort: fitEffort(f, picks.effort) });
  const pickLocal = (id: LocalSourceId, f: ModelFamily) =>
    // `tool` and `effort` are kept for when the owner goes back to a Claude Code or Antigravity
    // model; with a `source` set, the source decides how the chat runs, never `tool`.
    setPicks({ ...picks, source: id, model: f.id });

  return (
    <>
      <ModelMenu
        catalog={catalog}
        catalogError={catalogError}
        onOpen={() => {
          if (!catalog || catalog.antigravityError || localStale(catalog)) reloadCatalog();
          reloadStrata(true);
        }}
        value={{ tool: picks.tool, model: picks.model, source: picks.source }}
        onPickModel={pickModel}
        onPickLocal={pickLocal}
      />
      {source && engine && (
        <EngineMenu source={source} engine={engine} onChange={(e) => setPicks((p) => ({ ...p, engine: e }))} />
      )}
      {family && family.efforts.length > 0 && (
        <ThinkingMenu
          efforts={family.efforts}
          effort={effort}
          onChange={(e) => setPicks((p) => ({ ...p, effort: e }))}
        />
      )}
    </>
  );
}

/** Folder for the new chat: the sidebar's project folders, or any folder on disk. */
export function FolderPicker({ folder, onChange }: { folder: string | null; onChange: (f: string | null) => void }) {
  const [folders, setFolders] = useState<{ path: string; name: string }[] | null>(null);
  const name = folder?.split("\\").filter(Boolean).pop() ?? "No folder";
  return (
    <Menu
      label="Folder"
      placement="top-end"
      width={288}
      onOpen={() => {
        if (folders) return;
        api
          .listChats()
          .then((index) => setFolders(index.folders.slice(0, 8).map((f) => ({ path: f.path, name: f.name }))))
          .catch(() => setFolders([]));
      }}
      trigger={(trigger) => (
        <MenuButton trigger={trigger} icon="folder" title={folder ?? undefined} aria-label={`Folder: ${name}`}>
          {name}
        </MenuButton>
      )}
    >
      <MenuNote>Folder</MenuNote>
      <MenuItem checked={folder === null} hint="General chat, no project folder" onSelect={() => onChange(null)}>
        No folder
      </MenuItem>
      {folders ? (
        folders.map((f) => (
          <MenuItem
            key={f.path}
            checked={folder?.toLowerCase() === f.path.toLowerCase()}
            hint={f.path}
            onSelect={() => onChange(f.path)}
          >
            {f.name}
          </MenuItem>
        ))
      ) : (
        <MenuNote>Reading your projects…</MenuNote>
      )}
      <MenuSeparator />
      <MenuItem icon="folder" onSelect={() => void api.pickFolder().then((p) => p && onChange(p))}>
        Choose folder…
      </MenuItem>
    </Menu>
  );
}
