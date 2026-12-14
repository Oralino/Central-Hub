// "Custom themes" block of Settings > Appearance (T-030): the saved themes, and an inline
// editor for one (name, base colours, background file, areas, dim and blur). Every change is
// applied live through `onLive` and saved through `onCommit`, like the rest of Settings.
// The file picker copies the chosen file into the hub's folder (Rust); only its name is kept.
import { useRef, useState } from "react";
import type { AppSettings, CustomBase, CustomTheme, ThemeAreas } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import { useBackgroundUrl } from "./useBackgroundUrl";
import { Badge, Button, Callout, Checkbox, ConfirmDialog, Field, Segmented, SectionHeader } from "../ui";

/** Builds the next settings from the latest ones, so edits never start from a stale render. */
export type SettingsUpdate = (cur: AppSettings) => AppSettings;

/** Adds a new theme (and makes it the active one) to `cur`; used by "New custom theme". */
export function addTheme(cur: AppSettings, id: string): AppSettings {
  const theme: CustomTheme = {
    id,
    name: `Custom theme ${cur.customThemes.length + 1}`,
    base: "dark",
    background: null,
    dim: 40,
    blur: 0,
    areas: { chat: true, sidebar: false, panel: false },
    offsetX: 0,
    offsetY: 0,
    zoom: 100,
    sidebarOpacity: 75,
    chatOpacity: 100,
    panelOpacity: 100,
  };
  return { ...cur, customThemes: [...cur.customThemes, theme], theme: "custom", activeCustomTheme: id };
}

export const newThemeId = () => `theme-${Date.now().toString(36)}`;

const BASE_OPTIONS: { value: CustomBase; label: string }[] = [
  { value: "dark", label: "Dark" },
  { value: "warm", label: "Warm dark" },
  { value: "charcoal", label: "Charcoal" },
  { value: "light", label: "Light" },
];
const BASE_LABEL: Record<CustomBase, string> = {
  dark: "Dark",
  warm: "Warm dark",
  charcoal: "Charcoal",
  light: "Light",
};
// Classes that re-apply a palette's tokens inside a swatch (see styles.css).
const BASE_CLASS: Record<CustomBase, string> = {
  light: "theme-light",
  dark: "dark",
  warm: "dark warm",
  charcoal: "dark charcoal",
};
const MAX_THEMES = 20;
const MAX_NAME = 40;

/** Small preview of a theme: its background if it has one, else its base colours. */
function Thumb({ theme, onMissing }: { theme: CustomTheme; onMissing?: (file: string) => void }) {
  const url = useBackgroundUrl(theme.background?.file ?? null);
  const media = "size-full object-cover";
  return (
    <div
      className={`h-9 w-14 ${BASE_CLASS[theme.base]} shrink-0 overflow-hidden rounded-md border border-line-strong bg-bg`}
    >
      {url && theme.background?.kind === "video" ? (
        <video
          src={url}
          muted
          playsInline
          preload="metadata"
          className={media}
          onError={() => theme.background && onMissing?.(theme.background.file)}
        />
      ) : url ? (
        <img
          src={url}
          alt=""
          className={media}
          onError={() => theme.background && onMissing?.(theme.background.file)}
        />
      ) : (
        <div className="flex size-full" aria-hidden="true">
          <span className="w-1/3 border-r border-line bg-surface-sunk" />
          <span className="flex-1 bg-bg" />
        </div>
      )}
    </div>
  );
}

/** Live 3-column mini front-page preview in the theme editor (T-051). */
function LiveThemePreview({ theme, onMissing }: { theme: CustomTheme; onMissing?: (file: string) => void }) {
  const url = useBackgroundUrl(theme.background?.file ?? null);
  const { areas } = theme;
  const shown = !!(url && (areas.chat || areas.sidebar || areas.panel));
  const sidebarOnly = areas.sidebar && !areas.chat && !areas.panel;
  const panelOnly = areas.panel && !areas.chat && !areas.sidebar;
  const dimPct = Math.min(90, Math.max(0, theme.dim));
  const sidebarBox = Math.min(100, Math.max(0, theme.sidebarOpacity ?? 0));
  const chatBox = Math.min(100, Math.max(0, theme.chatOpacity ?? 100));
  const panelBox = Math.min(100, Math.max(0, theme.panelOpacity ?? 100));
  const previewBlur = theme.blur > 0 ? Math.max(1, Math.round(theme.blur * 0.5)) : 0;
  const scale = ((theme.zoom ?? 100) / 100) * (previewBlur > 0 ? 1.05 : 1);
  const offsetX = theme.offsetX ?? 0;
  const offsetY = theme.offsetY ?? 0;
  const mediaStyle = {
    filter: previewBlur > 0 ? `blur(${previewBlur}px)` : undefined,
    transform: offsetX || offsetY || scale !== 1 ? `translate(${offsetX}%, ${offsetY}%) scale(${scale})` : undefined,
  };
  const scopeClass = sidebarOnly
    ? "top-0 bottom-0 left-0 w-1/4"
    : panelOnly
      ? "top-0 right-0 bottom-0 w-1/4"
      : "inset-0";
  const boxFill = (token: string, pct: number) => `color-mix(in srgb, ${token} ${pct}%, transparent)`;
  const sbBoxStyle =
    areas.sidebar && sidebarBox > 0
      ? {
          background: boxFill("var(--surface-card)", sidebarBox),
          border: `1px solid ${boxFill("var(--line-strong)", sidebarBox)}`,
        }
      : undefined;

  return (
    <div
      data-live-theme-preview
      className={`${BASE_CLASS[theme.base]} relative grid h-36 w-full grid-cols-12 overflow-hidden rounded-lg border border-line-strong bg-bg`}
    >
      {shown && (
        <div aria-hidden="true" className={`pointer-events-none absolute z-0 overflow-hidden ${scopeClass}`}>
          {theme.background?.kind === "video" ? (
            <video
              src={url}
              muted
              playsInline
              preload="metadata"
              className="size-full object-cover"
              style={mediaStyle}
              onError={() => theme.background && onMissing?.(theme.background.file)}
            />
          ) : (
            <img
              src={url}
              alt=""
              className="size-full object-cover"
              style={mediaStyle}
              onError={() => theme.background && onMissing?.(theme.background.file)}
            />
          )}
        </div>
      )}

      {/* Mini sidebar */}
      <div
        className="relative z-10 col-span-3 flex flex-col gap-1 border-r border-line p-1.5"
        style={{
          background: areas.sidebar ? boxFill("var(--surface-sunk)", dimPct) : "var(--surface-sunk)",
        }}
      >
        <div className="rounded-sm px-1 py-0.5" style={sbBoxStyle}>
          <div className="h-1 w-3/4 rounded-full bg-text/70" />
          <div className="mt-1 h-1 w-1/2 rounded-full bg-text-muted/60" />
        </div>
        <div className="flex-1 rounded-sm px-1 py-1" style={sbBoxStyle}>
          <div className="h-1 w-2/3 rounded-full bg-text-muted/50" />
          <div className="mt-1 h-1 w-full rounded-full bg-text/60" />
          <div className="mt-1 h-1 w-5/6 rounded-full bg-text/60" />
          <div className="mt-1 h-1 w-2/3 rounded-full bg-text/50" />
        </div>
        <div className="rounded-sm px-1 py-0.5" style={sbBoxStyle}>
          <div className="h-1 w-1/2 rounded-full bg-text-muted/60" />
        </div>
      </div>

      {/* Mini chat area */}
      <div
        className="relative z-10 col-span-6 flex flex-col justify-between p-2"
        style={{ background: areas.chat ? boxFill("var(--bg)", dimPct) : "var(--bg)" }}
      >
        <div className="flex items-center justify-between border-b border-line pb-1">
          <div className="h-1.5 w-16 rounded-full bg-text/65" />
          <div className="h-2.5 w-9 rounded-sm border border-line-strong bg-surface-raised" />
        </div>
        <div
          className="ml-auto w-3/5 rounded-md border border-line px-1.5 py-1"
          style={{
            background: areas.chat ? boxFill("var(--surface-card)", chatBox) : "var(--surface-card)",
          }}
        >
          <div className="h-1 w-full rounded-full bg-text/65" />
          <div className="mt-1 h-1 w-2/3 rounded-full bg-text-muted/60" />
        </div>
        <div
          className="flex items-center justify-between rounded-md border border-line-strong px-1.5 py-1"
          style={{
            background: areas.chat ? boxFill("var(--surface-sunk)", chatBox) : "var(--surface-sunk)",
          }}
        >
          <div className="h-1 w-1/2 rounded-full bg-text-muted/60" />
          <div className="size-2.5 rounded-sm bg-primary" />
        </div>
      </div>

      {/* Mini side panel */}
      <div
        className="relative z-10 col-span-3 flex flex-col gap-1.5 border-l border-line p-1.5"
        style={{ background: areas.panel ? boxFill("var(--bg)", dimPct) : "var(--bg)" }}
      >
        <div
          className="rounded-md border border-line p-1.5"
          style={{
            background: areas.panel ? boxFill("var(--surface-card)", panelBox) : "var(--surface-card)",
          }}
        >
          <div className="h-1 w-2/3 rounded-full bg-text/65" />
          <div className="mt-1.5 h-1 w-3/4 rounded-full bg-warning" />
          <div className="mt-1 h-1 w-1/2 rounded-full bg-text-muted/50" />
        </div>
        <div
          className="rounded-md border border-line p-1.5"
          style={{
            background: areas.panel ? boxFill("var(--surface-card)", panelBox) : "var(--surface-card)",
          }}
        >
          <div className="h-1 w-1/2 rounded-full bg-text-muted/60" />
          <div className="mt-1 h-1 w-5/6 rounded-full bg-text/55" />
        </div>
      </div>
    </div>
  );
}

function RangeRow({
  label,
  unit,
  min = 0,
  max,
  value,
  onLive,
  onCommit,
}: {
  label: string;
  unit: string;
  min?: number;
  max: number;
  value: number;
  onLive: (v: number) => void;
  onCommit: (v: number) => Promise<boolean>;
}) {
  // The last value saved, and the one being saved; a failed save leaves `committed` alone.
  const [committed, setCommitted] = useState(value);
  const inFlight = useRef<number | null>(null);
  const finish = async (v: number) => {
    if (v === committed || v === inFlight.current) return;
    inFlight.current = v;
    const ok = await onCommit(v);
    inFlight.current = null;
    if (ok) setCommitted(v);
  };
  return (
    <label className="flex items-center gap-3">
      <span className="w-20 text-text">{label}</span>
      <input
        type="range"
        min={min}
        max={max}
        step={1}
        value={value}
        aria-label={label}
        className="h-4 flex-1 accent-primary"
        onChange={(e) => onLive(Number(e.target.value))}
        onPointerUp={(e) => finish(Number(e.currentTarget.value))}
        onKeyUp={(e) => finish(Number(e.currentTarget.value))}
        onBlur={(e) => finish(Number(e.currentTarget.value))}
      />
      <span className="w-12 text-right font-mono text-[12px] text-text-secondary tabular-nums">
        {value}
        {unit}
      </span>
    </label>
  );
}

function Editor({
  theme,
  onLive,
  onCommit,
  onReplaceBackground,
  onDone,
  part,
}: {
  /** "theme": name and base colours. "background": picture, areas, dim, blur, opacity, position; shown under the theme being edited. */
  part: "theme" | "background";
  theme: CustomTheme;
  onLive: (patch: Partial<CustomTheme>) => void;
  onCommit: (patch: Partial<CustomTheme>) => Promise<boolean>;
  onReplaceBackground: (patch: Partial<CustomTheme>) => Promise<void>;
  onDone: () => void;
}) {
  const [name, setName] = useState(theme.name);
  const [positionKey, setPositionKey] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [missingFile, setMissingFile] = useState<string | null>(null);

  function commitName() {
    const trimmed = name.trim();
    if (!trimmed) {
      setName(theme.name);
      return;
    }
    if (trimmed !== theme.name) void onCommit({ name: trimmed });
  }

  async function chooseBackground() {
    setBusy(true);
    setError(null);
    try {
      const picked = await api.pickThemeBackground();
      if (picked) await onReplaceBackground({ background: picked });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  function setArea(key: keyof ThemeAreas, on: boolean) {
    void onCommit({ areas: { ...theme.areas, [key]: on } });
  }

  return (
    <div className="space-y-4 rounded-lg border border-line-strong bg-surface-card p-3.5">
      {part === "theme" ? (
        <div className="flex items-center justify-between gap-3">
          <div className="text-[13px] font-medium text-text">Edit theme</div>
          <Button size="sm" onClick={onDone}>
            Done
          </Button>
        </div>
      ) : (
        <div className="text-[13px] font-medium text-text">Background</div>
      )}
      {error && <Callout tone="warning">{error}</Callout>}

      {part === "theme" && (
        <>
          <Field
            label="Name"
            value={name}
            maxLength={MAX_NAME}
            onChange={(e) => setName(e.target.value)}
            onBlur={commitName}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />

          <div className="space-y-1">
            <div className="text-[12px] text-text-secondary">Base colours</div>
            <Segmented
              size="sm"
              aria-label="Base colours"
              options={BASE_OPTIONS}
              value={theme.base}
              onChange={(base) => void onCommit({ base })}
            />
          </div>
        </>
      )}

      {part === "background" && (
        <>
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <div className="text-[12px] text-text-secondary">Background</div>
              <span className="font-mono text-[11px] text-text-muted">Live preview</span>
            </div>
            <LiveThemePreview theme={theme} onMissing={setMissingFile} />
            {theme.background && missingFile === theme.background.file && (
              <p className="text-[11px] text-text-muted">This background file is missing. Choose another.</p>
            )}
            <div className="flex items-center gap-2">
              <Button size="sm" icon="plus" busy={busy} onClick={chooseBackground}>
                {theme.background ? "Replace…" : "Choose…"}
              </Button>
              {theme.background && (
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy}
                  onClick={() => onReplaceBackground({ background: null })}
                >
                  Remove
                </Button>
              )}
              <span className="text-[11px] text-text-muted">PNG, JPG, WebP, GIF, MP4 or WebM, up to 200 MB.</span>
            </div>
          </div>

          <div className="space-y-1.5">
            <div className="text-[12px] text-text-secondary">Show background in</div>
            <div className="flex flex-wrap gap-x-5 gap-y-1.5 text-[13px]">
              <Checkbox label="Chat area" checked={theme.areas.chat} onChange={(on) => setArea("chat", on)} />
              <Checkbox label="Sidebar" checked={theme.areas.sidebar} onChange={(on) => setArea("sidebar", on)} />
              <Checkbox label="Side panel" checked={theme.areas.panel} onChange={(on) => setArea("panel", on)} />
            </div>
          </div>

          <div className="space-y-2 text-[13px]">
            <RangeRow
              label="Dim"
              unit="%"
              max={90}
              value={theme.dim}
              onLive={(dim) => onLive({ dim })}
              onCommit={(dim) => onCommit({ dim })}
            />
            <RangeRow
              label="Blur"
              unit=" px"
              max={20}
              value={theme.blur}
              onLive={(blur) => onLive({ blur })}
              onCommit={(blur) => onCommit({ blur })}
            />
          </div>

          <div className="space-y-2 border-t border-line pt-3 text-[13px]">
            <div className="text-[12px] text-text-secondary">Box opacity</div>
            <RangeRow
              label="Sidebar"
              unit="%"
              max={100}
              value={theme.sidebarOpacity ?? 0}
              onLive={(sidebarOpacity) => onLive({ sidebarOpacity })}
              onCommit={(sidebarOpacity) => onCommit({ sidebarOpacity })}
            />
            <RangeRow
              label="Chat area"
              unit="%"
              max={100}
              value={theme.chatOpacity ?? 100}
              onLive={(chatOpacity) => onLive({ chatOpacity })}
              onCommit={(chatOpacity) => onCommit({ chatOpacity })}
            />
            <RangeRow
              label="Side panel"
              unit="%"
              max={100}
              value={theme.panelOpacity ?? 100}
              onLive={(panelOpacity) => onLive({ panelOpacity })}
              onCommit={(panelOpacity) => onCommit({ panelOpacity })}
            />
          </div>

          {theme.background && (
            // Position and zoom (T-031): bring a part of the picture that sits behind a solid
            // area into view. Remounted on Reset so each row's saved value starts fresh.
            <div className="space-y-2 text-[13px]" key={positionKey}>
              <div className="flex items-center justify-between">
                <span className="text-text-secondary">Position</span>
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={theme.offsetX === 0 && theme.offsetY === 0 && theme.zoom === 100}
                  onClick={async () => {
                    onLive({ offsetX: 0, offsetY: 0, zoom: 100 });
                    if (await onCommit({ offsetX: 0, offsetY: 0, zoom: 100 })) setPositionKey((k) => k + 1);
                  }}
                >
                  Reset position
                </Button>
              </div>
              <RangeRow
                label="Sideways"
                unit="%"
                min={-50}
                max={50}
                value={theme.offsetX}
                onLive={(offsetX) => onLive({ offsetX })}
                onCommit={(offsetX) => onCommit({ offsetX })}
              />
              <RangeRow
                label="Up/down"
                unit="%"
                min={-50}
                max={50}
                value={theme.offsetY}
                onLive={(offsetY) => onLive({ offsetY })}
                onCommit={(offsetY) => onCommit({ offsetY })}
              />
              <RangeRow
                label="Zoom"
                unit="%"
                min={50}
                max={200}
                value={theme.zoom}
                onLive={(zoom) => onLive({ zoom })}
                onCommit={(zoom) => onCommit({ zoom })}
              />
            </div>
          )}
        </>
      )}
    </div>
  );
}

export function CustomThemes({
  settings,
  editingId,
  onEditingChange,
  onCreate,
  onLive,
  onCommit,
}: {
  /** For display only: every change is built from the latest settings by `onLive` / `onCommit`. */
  settings: AppSettings;
  editingId: string | null;
  onEditingChange: (id: string | null) => void;
  onCreate: () => void;
  /** Applies a change on screen without saving it (slider drags). */
  onLive: (update: SettingsUpdate) => void;
  /** Saves a change (saves run one at a time); resolves true when it was saved. */
  onCommit: (update: SettingsUpdate) => Promise<boolean>;
}) {
  const [deleting, setDeleting] = useState<CustomTheme | null>(null);
  const themes = settings.customThemes;
  const editing = themes.find((t) => t.id === editingId) ?? null;
  const activeId = settings.theme === "custom" ? settings.activeCustomTheme : null;

  const patchTheme =
    (id: string, patch: Partial<CustomTheme>): SettingsUpdate =>
    (cur) => ({ ...cur, customThemes: cur.customThemes.map((t) => (t.id === id ? { ...t, ...patch } : t)) });

  // Removes an imported file the saved settings no longer use; the core refuses otherwise.
  const dropFile = (file: string | undefined) => {
    if (file) void api.deleteThemeBackground(file).catch(() => {});
  };

  // The updater runs at once on the latest settings, so `old` is the file those settings used.
  async function replaceBackground(id: string, patch: Partial<CustomTheme>) {
    let old: string | undefined;
    const saved = await onCommit((cur) => {
      old = cur.customThemes.find((t) => t.id === id)?.background?.file;
      return patchTheme(id, patch)(cur);
    });
    const next = patch.background?.file;
    // Delete a file only after the save that stopped using it has succeeded.
    if (saved && old !== next) dropFile(old);
    if (!saved) dropFile(next);
  }

  async function removeTheme(theme: CustomTheme) {
    let file: string | undefined;
    const saved = await onCommit((cur) => {
      file = cur.customThemes.find((t) => t.id === theme.id)?.background?.file;
      const wasActive = cur.theme === "custom" && cur.activeCustomTheme === theme.id;
      return {
        ...cur,
        customThemes: cur.customThemes.filter((t) => t.id !== theme.id),
        theme: wasActive ? "dark" : cur.theme,
        activeCustomTheme: cur.activeCustomTheme === theme.id ? null : cur.activeCustomTheme,
      };
    });
    if (saved) dropFile(file);
    if (editingId === theme.id) onEditingChange(null);
    setDeleting(null);
  }

  return (
    <div className="space-y-2.5">
      <SectionHeader
        title="Custom themes"
        as="h3"
        action={
          <Button size="sm" icon="plus" disabled={themes.length >= MAX_THEMES} onClick={onCreate}>
            New custom theme
          </Button>
        }
      />
      {themes.length === 0 && (
        <p className="text-[12px] text-text-muted">
          Make a theme with your own picture, GIF or looping video behind the chat.
        </p>
      )}
      {themes.length > 0 && (
        <ul className="divide-y divide-line rounded-lg border border-line bg-surface-card">
          {themes.map((t) => (
            <li key={t.id} className="flex items-center gap-3 p-2.5">
              <Thumb theme={t} />
              <div className="min-w-0 flex-1">
                <div className="truncate text-[13px] text-text">{t.name}</div>
                <div className="text-[11px] text-text-muted">{BASE_LABEL[t.base]} colours</div>
              </div>
              {activeId === t.id ? (
                <Badge tone="accent">In use</Badge>
              ) : (
                <Button
                  size="sm"
                  onClick={() => void onCommit((cur) => ({ ...cur, theme: "custom", activeCustomTheme: t.id }))}
                  aria-label={`Use ${t.name}`}
                >
                  Use
                </Button>
              )}
              <Button
                size="sm"
                variant="ghost"
                onClick={() => onEditingChange(editingId === t.id ? null : t.id)}
                aria-label={`Edit ${t.name}`}
              >
                Edit
              </Button>
              <Button
                size="sm"
                variant="ghost"
                iconOnly
                icon="trash"
                onClick={() => setDeleting(t)}
                aria-label={`Delete ${t.name}`}
              />
            </li>
          ))}
        </ul>
      )}
      {editing && (
        <>
          <Editor
            key={editing.id}
            part="theme"
            theme={editing}
            onLive={(patch) => onLive(patchTheme(editing.id, patch))}
            onCommit={(patch) => onCommit(patchTheme(editing.id, patch))}
            onReplaceBackground={(patch) => replaceBackground(editing.id, patch)}
            onDone={() => onEditingChange(null)}
          />
          {/* The theme's picture, GIF or video behind the chat is part of the theme. */}
          <Editor
            key={`${editing.id}-background`}
            part="background"
            theme={editing}
            onLive={(patch) => onLive(patchTheme(editing.id, patch))}
            onCommit={(patch) => onCommit(patchTheme(editing.id, patch))}
            onReplaceBackground={(patch) => replaceBackground(editing.id, patch)}
            onDone={() => {}}
          />
        </>
      )}
      <ConfirmDialog
        open={deleting !== null}
        title={`Delete the theme "${deleting?.name ?? ""}"?`}
        tone="danger"
        confirmLabel="Delete theme"
        cancelLabel="Keep theme"
        onConfirm={() => deleting && void removeTheme(deleting)}
        onCancel={() => setDeleting(null)}
      >
        The theme and its copy of the background file are removed. Your original file is not touched.
      </ConfirmDialog>
    </div>
  );
}
