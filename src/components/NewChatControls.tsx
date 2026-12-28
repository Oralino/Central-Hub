import { TOP_ROW } from "./composer/fitRow";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../chats/client";
import type { ChatTool, Effort, Engine, LocalSourceId, ModelCatalog, ModelFamily } from "../chats/api";
import { matchModel } from "../chats/modelMatch";
import { Menu, MenuButton, MenuItem, MenuNote, MenuSeparator } from "../ui";
import { api as strataApi } from "../strata/client";
import { api as providersApi } from "../providers/client";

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

const LOCAL_IDS: LocalSourceId[] = ["ollama", "strata", "anthropic", "openai", "router"];
/** Sources that are servers on this PC: an empty list may fill once the owner starts one. */
const LOCAL_SERVERS: LocalSourceId[] = ["ollama", "strata", "freellm"];
export const ENGINE_LABEL: Record<Engine, string> = {
  claudeCode: "Claude Code tools",
  plain: "Plain chat",
  codex: "Codex tools",
};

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

/** Clears the cached model catalog (e.g. after API providers or switched-on models change). */
export function invalidateCatalog() {
  catalogCache = null;
}

/** How long a list with a local server down is kept before the next menu open asks again. */
const STALE_MS = 15_000;
/**
 * How long any list is kept: a CLI update can add models while the app is open (T-131). Asking
 * again is cheap, because the core keeps each CLI's and API's list for ten minutes itself.
 */
const MAX_AGE_MS = 60_000;

/**
 * The model list, read again on the first menu open after MAX_AGE_MS (Antigravity's takes a few
 * seconds; the menu shows the old list meanwhile). Also used by the Roster. An Antigravity
 * error is retried at once; a local server that listed nothing is re-checked after STALE_MS,
 * so starting Ollama later shows up without probing on every open.
 */
export function loadCatalog() {
  catalogCache ??= api
    .listModels()
    .then((c) => {
      if (c.antigravityError) catalogCache = null;
      else setTimeout(() => (catalogCache = null), localStale(c) ? STALE_MS : MAX_AGE_MS);
      return c;
    })
    .catch((e) => {
      catalogCache = null;
      throw e;
    });
  return catalogCache;
}

/** Strata's installed model ids, read once per session and again on each menu open (T-041). Also used by the Roster. */
let strataCache: Promise<string[]> | null = null;
export function loadStrataInstalled(fresh = false) {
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
  const [saved, setPicksState] = useState<NewChatPicks>(() => {
    const s = savedPicks();
    const effort: Effort | null =
      s.effort === null
        ? null
        : typeof s.effort === "string" && s.effort in EFFORT_LABEL
          ? (s.effort as Effort)
          : "medium";
    return {
      tool: s.tool === "antigravity" || s.tool === "codex" ? s.tool : "claudeCode",
      model: typeof s.model === "string" ? s.model : "opus",
      effort,
      folder: "folder" in s ? (typeof s.folder === "string" ? s.folder : null) : (defaultFolder ?? null),
      source: LOCAL_IDS.find((id) => id === s.source) ?? null,
      engine: s.engine === "plain" || s.engine === "codex" ? s.engine : "claudeCode",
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
  useEffect(() => {
    let disposed = false;
    let off: (() => void) | null = null;
    providersApi
      .onApiProvidersChanged(() => {
        invalidateCatalog();
        reloadCatalog();
      })
      .then((fn) => {
        if (disposed) fn();
        else off = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      off?.();
    };
  }, [reloadCatalog]);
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
  // A remembered CLI model that left its list becomes its family's newest one (T-131).
  const family = !catalog
    ? null
    : saved.source
      ? (catalog.local.find((s) => s.id === saved.source)?.models ?? []).find((f) => f.id === saved.model)
      : saved.tool === "claudeCode"
        ? matchModel(catalog.claudeInstalled ? catalog.claude : [], saved.model)
        : matchModel(saved.tool === "codex" ? catalog.codex : catalog.antigravity, saved.model);
  const picks = family && family.id !== saved.model ? { ...saved, model: family.id } : saved;
  const source = (picks.source && catalog?.local.find((s) => s.id === picks.source)) || null;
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
        <MenuButton
          trigger={trigger}
          icon="folder"
          size="sm"
          tooltip={folder ?? "No folder"}
          aria-label={`Folder: ${name}`}
          fit={{ iconAt: TOP_ROW.folderIcon, name: true }}
        >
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
