import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { IconBrain, IconCheck, IconChevronDown, IconFolder, IconSparkles } from "@tabler/icons-react";
import { api } from "../chats/client";
import type { ChatTool, Effort, ModelCatalog, ModelFamily } from "../chats/api";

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
const EFFORT_LABEL: Record<Effort, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max" };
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
      s.effort === null ? null : typeof s.effort === "string" && s.effort in EFFORT_LABEL ? (s.effort as Effort) : "medium";
    return {
      tool: s.tool === "antigravity" ? "antigravity" : "claudeCode",
      model: typeof s.model === "string" ? s.model : "opus",
      effort,
      folder: "folder" in s ? (typeof s.folder === "string" ? s.folder : null) : defaultFolder ?? null,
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
    (picks.tool === "claudeCode" ? (catalog.claudeInstalled ? catalog.claude : []) : catalog.antigravity).find((f) => f.id === picks.model);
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
  const modelLabel = family ? (picks.tool === "antigravity" && family.id.startsWith("claude") ? `${family.label} · Antigravity` : family.label) : catalog ? "Pick a model" : "Models…";
  return (
    <>
      <Menu
        label={modelLabel}
        ariaLabel={`Model: ${modelLabel}`}
        icon={<IconSparkles size={16} aria-hidden="true" />}
        heading={null}
        width="w-72"
        onOpen={() => {
          if (!catalog || catalog.antigravityError) reloadCatalog();
        }}
        render={(close) => (
          <>
            {!catalog && <p className="px-2 py-1.5 text-[12px] text-fg-muted">{catalogError ?? "Reading the model list…"}</p>}
            {catalog && (
              <>
                <Group title="Claude Code · plan" note={catalog.claudeInstalled ? null : "Claude Code isn't installed."}>
                  {catalog.claudeInstalled &&
                    catalog.claude.map((f) => (
                      <Item
                        key={f.id}
                        on={picks.tool === "claudeCode" && picks.model === f.id}
                        label={f.label}
                        onPick={() => {
                          setPicks({ ...picks, tool: "claudeCode", model: f.id, effort: fitEffort(f, picks.effort) });
                          close();
                        }}
                      />
                    ))}
                </Group>
                <Group title="Antigravity · quota" note={catalog.antigravityError}>
                  {catalog.antigravity.map((f) => (
                    <Item
                      key={f.id}
                      on={picks.tool === "antigravity" && picks.model === f.id}
                      label={f.label}
                      hint={f.id.startsWith("claude") ? "via Antigravity" : undefined}
                      onPick={() => {
                        setPicks({ ...picks, tool: "antigravity", model: f.id, effort: fitEffort(f, picks.effort) });
                        close();
                      }}
                    />
                  ))}
                </Group>
                <Group title="Local · API" note="Ollama, Strata and API keys come later." />
              </>
            )}
          </>
        )}
      />
      {family && family.efforts.length > 0 && (
        <Menu
          label={EFFORT_LABEL[effort ?? "medium"]}
          ariaLabel={`Thinking: ${EFFORT_LABEL[effort ?? "medium"]}`}
          icon={<IconBrain size={16} aria-hidden="true" />}
          heading="Thinking"
          width="w-44"
          render={(close) =>
            family.efforts.map((e) => (
              <Item
                key={e}
                on={effort === e}
                label={EFFORT_LABEL[e]}
                onPick={() => {
                  setPicks((p) => ({ ...p, effort: e }));
                  close();
                }}
              />
            ))
          }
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
      label={name}
      ariaLabel={`Folder: ${name}`}
      title={folder ?? undefined}
      icon={<IconFolder size={16} aria-hidden="true" />}
      heading="Folder"
      width="w-72"
      align="right"
      onOpen={() => {
        if (!folders)
          api
            .listChats()
            .then((i) => setFolders(i.folders.slice(0, 8).map((f) => ({ path: f.path, name: f.name }))))
            .catch(() => setFolders([]));
      }}
      render={(close) => (
        <>
          <Item
            on={folder === null}
            label="No folder"
            hint="General chat, no project folder"
            onPick={() => {
              onChange(null);
              close();
            }}
          />
          {!folders && <p className="px-2 py-1.5 text-[12px] text-fg-muted">Reading your projects…</p>}
          {folders?.map((f) => (
            <Item
              key={f.path}
              on={folder?.toLowerCase() === f.path.toLowerCase()}
              label={f.name}
              hint={f.path}
              onPick={() => {
                onChange(f.path);
                close();
              }}
            />
          ))}
          <Item
            on={false}
            radio={false}
            label="Choose folder…"
            onPick={() => {
              close();
              void api.pickFolder().then((p) => p && onChange(p));
            }}
          />
        </>
      )}
    />
  );
}

function Group({ title, note, children }: { title: string; note?: string | null; children?: ReactNode }) {
  return (
    <div role="group" aria-label={title}>
      <p className="px-2 pt-1.5 pb-1 text-[11px] text-fg-muted">{title}</p>
      {note && <p className="px-2 pb-1 text-[12px] text-fg-muted">{note}</p>}
      {children}
    </div>
  );
}

function Item({
  on,
  radio = true,
  label,
  hint,
  onPick,
}: {
  on: boolean;
  radio?: boolean;
  label: string;
  hint?: string;
  onPick: () => void;
}) {
  return (
    <button
      role={radio ? "menuitemradio" : "menuitem"}
      aria-checked={radio ? on : undefined}
      className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-left text-[13px] hover:bg-hover"
      onClick={onPick}
    >
      <IconCheck size={14} aria-hidden="true" className={`shrink-0 ${on ? "" : "invisible"}`} />
      <span className="shrink-0">{label}</span>
      {hint && <span className="min-w-0 flex-1 truncate text-right text-[11px] text-fg-muted">{hint}</span>}
    </button>
  );
}

/** A composer picker: a ghost button opening an upward menu; Esc and outside clicks close it. */
export function Menu({
  label,
  ariaLabel,
  title,
  icon,
  heading,
  width,
  align = "left",
  onOpen,
  render,
}: {
  label: string;
  ariaLabel?: string;
  title?: string;
  icon: ReactNode;
  heading: string | null;
  width: string;
  align?: "left" | "right";
  onOpen?: () => void;
  render: (close: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => box.current && !box.current.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", close);
    return () => document.removeEventListener("mousedown", close);
  }, [open]);
  return (
    <div
      className="relative min-w-0 shrink"
      ref={box}
      onKeyDown={(e) => {
        if (e.key === "Escape" && open) {
          setOpen(false);
          triggerRef.current?.focus();
        }
      }}
    >
      <button
        ref={triggerRef}
        className="flex max-w-full items-center gap-1 rounded-lg px-2 py-1 text-[12px] text-fg-2 hover:bg-hover"
        aria-label={ariaLabel}
        aria-haspopup="menu"
        aria-expanded={open}
        title={title}
        onClick={() => {
          if (!open) onOpen?.();
          setOpen(!open);
        }}
      >
        <span className="shrink-0">{icon}</span>
        <span className="truncate">{label}</span>
        <IconChevronDown size={14} aria-hidden="true" className="shrink-0" />
      </button>
      {open && (
        <div
          role="menu"
          className={`absolute bottom-full ${align === "right" ? "right-0" : "left-0"} z-10 mb-1 max-h-[60vh] overflow-y-auto rounded-lg border border-line-strong bg-raised p-1 shadow-[0_8px_24px_rgb(0_0_0/.12)] ${width}`}
        >
          {heading && <p className="px-2 pt-1 pb-1.5 text-[11px] text-fg-muted">{heading}</p>}
          {render(() => setOpen(false))}
        </div>
      )}
    </div>
  );
}
