import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../chats/client";
import type { ChatTool, Effort, ModelCatalog, ModelFamily } from "../chats/api";
import { Menu, MenuButton, MenuGroup, MenuItem, MenuNote, MenuSeparator } from "../ui";

// New-chat pickers (T-011, mockup approved 2026-12-10): model grouped by how it's paid
// for, thinking level, and folder. Used by ChatView's composer when no chat is open; the
// choice is remembered in localStorage ("hub.newChat": ids and a folder path only).

export interface NewChatPicks {
  tool: ChatTool;
  model: string;
  effort: Effort | null;
  folder: string | null;
}

const PICKS_KEY = "hub.newChat";
const EFFORT_LABEL: Record<Effort, string> = {
  low: "Low",
  medium: "Medium",
  high: "High",
  xhigh: "Extra high",
  max: "Max",
};
let catalogCache: Promise<ModelCatalog> | null = null;

/** The model list, read once per session (Antigravity's takes a few seconds). */
function loadCatalog() {
  catalogCache ??= api
    .listModels()
    .then((c) => {
      if (c.antigravityError) catalogCache = null;
      return c;
    })
    .catch((e) => {
      catalogCache = null;
      throw e;
    });
  return catalogCache;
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
  const [catalog, setCatalog] = useState<ModelCatalog | null>(null);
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
  const family =
    catalog &&
    (picks.tool === "claudeCode" ? (catalog.claudeInstalled ? catalog.claude : []) : catalog.antigravity).find(
      (f) => f.id === picks.model,
    );
  const effort = family ? fitEffort(family, picks.effort) : picks.effort;
  return { catalog, catalogError, reloadCatalog, picks, setPicks, family, effort };
}

/** Closest effort the family offers: the same one, else medium, else its first. */
function fitEffort(f: ModelFamily, e: Effort | null): Effort | null {
  if (f.efforts.length === 0) return null;
  if (e && f.efforts.includes(e)) return e;
  return f.efforts.includes("medium") ? "medium" : f.efforts[0];
}

export function NewChatControls({
  catalog,
  catalogError,
  reloadCatalog,
  picks,
  setPicks,
  family,
  effort,
}: ReturnType<typeof useNewChatPicks>) {
  const modelLabel = family
    ? picks.tool === "antigravity" && family.id.startsWith("claude")
      ? `${family.label} · Antigravity`
      : family.label
    : catalog
      ? "Pick a model"
      : "Models…";
  const pickModel = (tool: ChatTool, f: ModelFamily) =>
    setPicks({ ...picks, tool, model: f.id, effort: fitEffort(f, picks.effort) });
  const effortLabel = EFFORT_LABEL[effort ?? "medium"];

  return (
    <>
      <Menu
        label="Model"
        placement="top-start"
        width={288}
        onOpen={() => {
          if (!catalog || catalog.antigravityError) reloadCatalog();
        }}
        trigger={(trigger) => (
          <MenuButton trigger={trigger} icon="sparkle" aria-label={`Model: ${modelLabel}`}>
            {modelLabel}
          </MenuButton>
        )}
      >
        {catalog ? (
          <>
            <MenuGroup
              label="Claude Code · plan"
              note={catalog.claudeInstalled ? null : "Claude Code isn't installed."}
            >
              {catalog.claudeInstalled &&
                catalog.claude.map((f) => (
                  <MenuItem
                    key={f.id}
                    checked={picks.tool === "claudeCode" && picks.model === f.id}
                    onSelect={() => pickModel("claudeCode", f)}
                  >
                    {f.label}
                  </MenuItem>
                ))}
            </MenuGroup>
            <MenuGroup label="Antigravity · quota" note={catalog.antigravityError}>
              {catalog.antigravity.map((f) => (
                <MenuItem
                  key={f.id}
                  checked={picks.tool === "antigravity" && picks.model === f.id}
                  hint={f.id.startsWith("claude") ? "via Antigravity" : undefined}
                  onSelect={() => pickModel("antigravity", f)}
                >
                  {f.label}
                </MenuItem>
              ))}
            </MenuGroup>
            <MenuGroup label="Local · API" note="Ollama, Strata and API keys come later." />
          </>
        ) : (
          <MenuNote>{catalogError ?? "Reading the model list…"}</MenuNote>
        )}
      </Menu>
      {family && family.efforts.length > 0 && (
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
          {family.efforts.map((e) => (
            <MenuItem key={e} checked={effort === e} onSelect={() => setPicks((p) => ({ ...p, effort: e }))}>
              {EFFORT_LABEL[e]}
            </MenuItem>
          ))}
        </Menu>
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
