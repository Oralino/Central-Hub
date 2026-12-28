// Manual order list for the Central API tab ("My order", T-193 / T-195): ordered list of fallback
// models tried when the owner chooses My order, with drag and keyboard reordering, on/off switches,
// removal, and a searchable "Add model" picker dialog over all switched-on models.
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import {
  Badge,
  Button,
  Callout,
  Dialog,
  EmptyState,
  Icon,
  ProviderMark,
  SectionHeader,
  Spinner,
  StatusDot,
  Toggle,
  inputClass,
} from "../ui";
import { errorText, type AutoItemInput, type AutoItemView, type EntryView, type ProviderModel } from "./api";
import { api } from "./client";
import { autoStatusText, formatContextWindow, providerStateStatus } from "./display";

const PICKER_STEP = 40;

/** Ordered manual fallback list with drag-and-drop, keyboard reordering, switches and removal. */
export function AutoOrderView({
  entries,
  auto,
  hideHeader = false,
  onChanged,
  onOpenAdd,
  onShowProviders,
}: {
  entries: EntryView[];
  auto: AutoItemView[];
  /** True when CentralApiView already renders the shared headline and mode switcher above. */
  hideHeader?: boolean;
  onChanged: () => void;
  onOpenAdd: () => void;
  onShowProviders: () => void;
}) {
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [overIndex, setOverIndex] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [liveMove, setLiveMove] = useState("");
  const listRef = useRef<HTMLDivElement>(null);

  const entryNames = useMemo(() => new Map(entries.map((e) => [e.id, e.name])), [entries]);
  const nextItem = auto.find((a) => a.next) ?? null;
  const offCount = auto.filter((a) => !a.enabled || a.state === "off").length;

  async function saveOrder(items: AutoItemInput[], announcement?: string) {
    setError(null);
    try {
      await api.setApiAuto(items);
      if (announcement) setLiveMove(announcement);
      onChanged();
    } catch (e) {
      setError(errorText(e));
    }
  }

  function toInputs(list: AutoItemView[]): AutoItemInput[] {
    return list.map(({ entryId, model, enabled }) => ({ entryId, model, enabled }));
  }

  function moveRow(index: number, delta: -1 | 1) {
    const nextIdx = index + delta;
    if (nextIdx < 0 || nextIdx >= auto.length) return;
    const item = auto[index];
    const next = [...auto];
    [next[index], next[nextIdx]] = [next[nextIdx], next[index]];
    void saveOrder(toInputs(next), `Moved ${item.model} to position ${nextIdx + 1} of ${next.length}.`).then(() => {
      requestAnimationFrame(() => {
        listRef.current
          ?.querySelector<HTMLElement>(`[data-auto-handle="${CSS.escape(`${item.entryId}:${item.model}`)}"]`)
          ?.focus();
      });
    });
  }

  function onHandleKeyDown(e: KeyboardEvent<HTMLButtonElement>, index: number) {
    if (e.key === "ArrowUp") {
      e.preventDefault();
      moveRow(index, -1);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      moveRow(index, 1);
    }
  }

  function handleDrop(targetIndex: number) {
    setOverIndex(null);
    if (dragIndex === null || dragIndex === targetIndex) return;
    const next = [...auto];
    const [moved] = next.splice(dragIndex, 1);
    next.splice(targetIndex, 0, moved);
    setDragIndex(null);
    void saveOrder(toInputs(next), `Moved ${moved.model} to position ${targetIndex + 1} of ${next.length}.`);
  }

  function toggleRow(index: number, enabled: boolean) {
    const next = auto.map((item, i) => (i === index ? { ...item, enabled } : item));
    void saveOrder(toInputs(next));
  }

  function removeRow(index: number) {
    const next = auto.filter((_, i) => i !== index);
    void saveOrder(toInputs(next));
  }

  if (auto.length === 0) {
    return (
      <div className={hideHeader ? "flex flex-col gap-4" : "mx-auto flex max-w-400 flex-col gap-4"}>
        {error && <Callout tone="danger">{error}</Callout>}
        <EmptyState
          icon="plug"
          title="No models in your order"
          action={
            entries.length === 0 ? (
              <Button size="sm" onClick={onShowProviders}>
                View providers
              </Button>
            ) : (
              <Button size="sm" icon="plus" onClick={onOpenAdd}>
                Add model
              </Button>
            )
          }
        >
          {entries.length === 0
            ? "Connect an API provider first. Each connected provider adds one of its models here automatically."
            : "Add a switched-on model so Central API knows which provider and model to try first."}
        </EmptyState>
      </div>
    );
  }

  return (
    <div className={hideHeader ? "flex flex-col gap-4" : "mx-auto flex max-w-400 flex-col gap-4"}>
      {error && <Callout tone="danger">{error}</Callout>}
      {!hideHeader && (
        <div className="flex flex-col gap-1">
          <h2 className="text-xl font-normal text-text">
            {nextItem ? `Next: ${nextItem.model}` : "No model ready right now"}
          </h2>
          <p className="text-xs text-text-secondary">
            Choose Central API as the model and it uses the first one here with quota left. Drag or use the arrow keys
            to change the order.
          </p>
        </div>
      )}

      <span className="sr-only" aria-live="polite">
        {liveMove}
      </span>

      <section className="flex flex-col">
        <SectionHeader
          title="Order"
          meta={offCount > 0 ? `${auto.length}, ${offCount} off` : String(auto.length)}
          className="mb-2"
        />
        <div ref={listRef} className="flex flex-col divide-y divide-line border-t border-line">
          {auto.map((item, index) => {
            const key = `${item.entryId}:${item.model}`;
            const providerName = entryNames.get(item.entryId) ?? item.entryId;
            const statusText = autoStatusText(item);
            const dot = providerStateStatus(item.enabled ? item.state : "off");
            const dimmed = !item.enabled || item.state === "off";
            return (
              <div
                key={key}
                draggable={auto.length > 1}
                onDragStart={(e) => {
                  setDragIndex(index);
                  e.dataTransfer.effectAllowed = "move";
                  e.dataTransfer.setData("text/plain", key);
                }}
                onDragOver={(e) => {
                  if (dragIndex !== null && dragIndex !== index) {
                    e.preventDefault();
                    setOverIndex(index);
                  }
                }}
                onDragLeave={() => {
                  if (overIndex === index) setOverIndex(null);
                }}
                onDrop={(e) => {
                  e.preventDefault();
                  handleDrop(index);
                }}
                onDragEnd={() => {
                  setDragIndex(null);
                  setOverIndex(null);
                }}
                className={`flex min-h-13 items-center gap-3 px-2 py-2 ${
                  overIndex === index ? "border-t-2 border-t-accent" : ""
                } ${dragIndex === index ? "opacity-40" : dimmed ? "opacity-55" : ""}`}
              >
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="grip"
                  data-auto-handle={key}
                  disabled={auto.length < 2}
                  aria-label={`Reorder ${item.model} (${providerName}), position ${index + 1} of ${auto.length}. Use Up and Down arrows.`}
                  tooltip="Drag or press Up and Down arrows to reorder"
                  onKeyDown={(e) => onHandleKeyDown(e, index)}
                  className="cursor-grab text-text-muted active:cursor-grabbing"
                />
                <span className="w-4 shrink-0 text-right font-mono text-xs text-text-muted tabular-nums">
                  {index + 1}
                </span>
                <ProviderMark provider={item.entryId} name={providerName} />
                <div className="min-w-0 flex-1">
                  <div className="truncate font-mono text-xs text-text" title={item.model}>
                    {item.model}
                  </div>
                  <div className="truncate text-xs text-text-muted">{providerName}</div>
                </div>
                <span className="shrink-0">
                  <StatusDot status={dot} label={statusText} />
                </span>
                <Toggle
                  checked={item.enabled}
                  onChange={(v) => toggleRow(index, v)}
                  aria-label={`Use ${item.model} (${providerName}) in Central API`}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  iconOnly
                  icon="x"
                  aria-label={`Remove ${item.model} from your order`}
                  onClick={() => removeRow(index)}
                />
              </div>
            );
          })}
        </div>
        <p className="px-2 pt-3 text-xs text-text-muted">
          A provider you connect adds one of its models to the end of this list.
        </p>
      </section>
    </div>
  );
}

/** Searchable modal picker of all switched-on models across connected providers to append to My order. */
export function AddAutoModelDialog({
  open,
  entries,
  auto,
  onClose,
  onAdded,
}: {
  open: boolean;
  entries: EntryView[];
  auto: AutoItemView[];
  onClose: () => void;
  onAdded: () => void;
}) {
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [savingKey, setSavingKey] = useState<string | null>(null);
  const [limit, setLimit] = useState(PICKER_STEP);
  const [byEntry, setByEntry] = useState<{ entry: EntryView; models: ProviderModel[] }[]>([]);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    setLimit(PICKER_STEP);
    setLoading(true);
  }, [open]);

  // Apart from the reset above: `entries` also changes while the dialog is open (a list refreshed
  // in the background), which must not clear the search.
  useEffect(() => {
    if (!open) return;
    let alive = true;
    setError(null);
    Promise.all(
      entries.map(async (entry) => ({
        entry,
        models: await api.apiProviderModels(entry.id).catch(() => [] as ProviderModel[]),
      })),
    )
      .then((res) => {
        if (alive) setByEntry(res);
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [open, entries]);

  const existing = useMemo(() => new Set(auto.map((a) => `${a.entryId}:${a.model}`)), [auto]);

  const candidates = useMemo(() => {
    const q = query.trim().toLowerCase();
    return byEntry.flatMap(({ entry, models }) =>
      models
        .filter((m) => m.enabled && !existing.has(`${entry.id}:${m.id}`))
        .filter((m) => !q || m.id.toLowerCase().includes(q) || entry.name.toLowerCase().includes(q))
        .map((m) => ({ entry, model: m })),
    );
  }, [byEntry, existing, query]);

  const shown = candidates.slice(0, limit);
  const remaining = candidates.length - shown.length;

  async function addModel(entryId: string, modelId: string) {
    const key = `${entryId}:${modelId}`;
    setSavingKey(key);
    setError(null);
    try {
      const items: AutoItemInput[] = [
        ...auto.map(({ entryId: e, model, enabled }) => ({ entryId: e, model, enabled })),
        { entryId, model: modelId, enabled: true },
      ];
      await api.setApiAuto(items);
      onAdded();
      onClose();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSavingKey(null);
    }
  }

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Add model to your order"
      description="Pick any switched-on model from your connected providers."
      size="md"
      footer={
        <Button size="sm" onClick={onClose}>
          Close
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="relative">
          <Icon name="search" size={14} className="pointer-events-none absolute top-2.5 left-2.5 text-text-muted" />
          <input
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setLimit(PICKER_STEP);
            }}
            placeholder="Search switched-on models"
            aria-label="Search switched-on models"
            autoFocus
            className={`${inputClass()} pl-8`}
          />
        </div>
        {error && <Callout tone="danger">{error}</Callout>}
        {loading ? (
          <p className="flex items-center gap-2 py-4 text-xs text-text-muted">
            <Spinner /> Loading switched-on models
          </p>
        ) : candidates.length === 0 ? (
          <p className="py-4 text-xs text-text-muted">
            {query.trim()
              ? `No switched-on models match "${query.trim()}".`
              : "Every switched-on model is already in your order, or no models are turned on."}
          </p>
        ) : (
          <div className="flex flex-col divide-y divide-line">
            {shown.map(({ entry, model }) => {
              const key = `${entry.id}:${model.id}`;
              const ctx = formatContextWindow(model.contextWindow);
              return (
                <div key={key} className="flex items-center gap-2.5 py-2">
                  <ProviderMark provider={entry.id} name={entry.name} size="sm" />
                  <div className="min-w-0 flex-1">
                    <div className="truncate font-mono text-xs text-text" title={model.id}>
                      {model.id}
                    </div>
                    <div className="truncate text-xs text-text-muted">{entry.name}</div>
                  </div>
                  {model.tools === true && <Badge>Tools</Badge>}
                  {ctx && <span className="font-mono text-xs text-text-muted tabular-nums">{ctx}</span>}
                  <Button
                    size="sm"
                    busy={savingKey === key}
                    disabled={savingKey !== null && savingKey !== key}
                    onClick={() => void addModel(entry.id, model.id)}
                  >
                    Add
                  </Button>
                </div>
              );
            })}
            {remaining > 0 && (
              <div className="pt-2">
                <Button variant="ghost" size="sm" onClick={() => setLimit((n) => n + PICKER_STEP)}>
                  Show {Math.min(remaining, PICKER_STEP)} more ({remaining} left)
                </Button>
              </div>
            )}
          </div>
        )}
      </div>
    </Dialog>
  );
}
