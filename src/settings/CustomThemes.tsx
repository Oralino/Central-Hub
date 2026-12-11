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
function Thumb({
  theme,
  large = false,
  onMissing,
}: {
  theme: CustomTheme;
  large?: boolean;
  onMissing?: (file: string) => void;
}) {
  const url = useBackgroundUrl(theme.background?.file ?? null);
  const box = large ? "h-24 w-full" : "h-9 w-14";
  const media = "size-full object-cover";
  return (
    <div
      className={`${box} ${BASE_CLASS[theme.base]} shrink-0 overflow-hidden rounded-md border border-line-strong bg-bg`}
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
      <span className="w-16 text-text">{label}</span>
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
}: {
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
      <div className="flex items-center justify-between gap-3">
        <div className="text-[13px] font-medium text-text">Edit theme</div>
        <Button size="sm" onClick={onDone}>
          Done
        </Button>
      </div>
      {error && <Callout tone="warning">{error}</Callout>}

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

      <div className="space-y-2">
        <div className="text-[12px] text-text-secondary">Background</div>
        <Thumb theme={theme} large onMissing={setMissingFile} />
        {theme.background && missingFile === theme.background.file && (
          <p className="text-[11px] text-text-muted">This background file is missing. Choose another.</p>
        )}
        <div className="flex items-center gap-2">
          <Button size="sm" icon="plus" busy={busy} onClick={chooseBackground}>
            {theme.background ? "Replace…" : "Choose…"}
          </Button>
          {theme.background && (
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => onReplaceBackground({ background: null })}>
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
        <Editor
          key={editing.id}
          theme={editing}
          onLive={(patch) => onLive(patchTheme(editing.id, patch))}
          onCommit={(patch) => onCommit(patchTheme(editing.id, patch))}
          onReplaceBackground={(patch) => replaceBackground(editing.id, patch)}
          onDone={() => onEditingChange(null)}
        />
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
