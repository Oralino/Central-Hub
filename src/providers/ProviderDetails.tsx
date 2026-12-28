// Right-hand details panel on the API providers page (T-193): either an added provider (on/off,
// ordered keys with drag & keyboard reordering, models with search and bulk toggle, Check now,
// Remove provider) or a not-yet-added provider (Get a key, uncontrolled password field, extra
// fields, Connect, and base address). Rendered by ApiProvidersView.
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { openLink, useOpenExternal } from "../lib/useOpenExternal";
import {
  Badge,
  Button,
  Callout,
  ConfirmDialog,
  Dialog,
  Field,
  Icon,
  Menu,
  MenuItem,
  MenuSeparator,
  ProviderMark,
  SectionHeader,
  Spinner,
  StatusDot,
  Toggle,
  inputClass,
} from "../ui";
import { errorText, type CatalogProvider, type EntryView, type KeyView, type ProviderModel } from "./api";
import { api } from "./client";
import { fieldLabel, formatCheckedAt, formatContextWindow, keyStatusText, providerStateStatus } from "./display";

/** How many models render per step so providers with ~500 models (OpenRouter) stay fast. */
const MODELS_STEP = 40;

export function ProviderDetails({
  catalog,
  entry,
  onClose,
  onEntryUpdated,
  onRemoved,
}: {
  catalog: CatalogProvider;
  entry: EntryView | null;
  onClose: () => void;
  onEntryUpdated: (updated: EntryView) => void;
  onRemoved: (id: string) => void;
}) {
  return (
    <aside
      aria-label={`${catalog.name} details`}
      className="absolute inset-y-0 right-0 z-20 flex w-full max-w-100 flex-col border-l border-line-strong bg-surface-sunk shadow-overlay @4xl:static @4xl:z-auto @4xl:w-100 @4xl:shrink-0 @4xl:border-line @4xl:shadow-none"
    >
      <div className="min-h-0 flex-1 overflow-y-auto px-4.5 py-4">
        {entry ? (
          <AddedProviderPanel
            key={entry.id}
            entry={entry}
            onClose={onClose}
            onEntryUpdated={onEntryUpdated}
            onRemoved={onRemoved}
          />
        ) : (
          <ConnectProviderPanel key={catalog.id} provider={catalog} onClose={onClose} onConnected={onEntryUpdated} />
        )}
      </div>
    </aside>
  );
}

/** Details panel for an already-connected provider: keys, models, check and remove. */
function AddedProviderPanel({
  entry,
  onClose,
  onEntryUpdated,
  onRemoved,
}: {
  entry: EntryView;
  onClose: () => void;
  onEntryUpdated: (updated: EntryView) => void;
  onRemoved: (id: string) => void;
}) {
  const [toggling, setToggling] = useState(false);
  const [checking, setChecking] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [models, setModels] = useState<ProviderModel[] | null>(null);
  const [modelsLoading, setModelsLoading] = useState(true);
  const [modelsError, setModelsError] = useState<string | null>(null);
  const [modelQuery, setModelQuery] = useState("");
  const [shownLimit, setShownLimit] = useState(MODELS_STEP);
  const [bulkBusy, setBulkBusy] = useState(false);

  const loadModels = useCallback(async () => {
    setModelsLoading(true);
    setModelsError(null);
    try {
      setModels(await api.apiProviderModels(entry.id));
    } catch (e) {
      setModelsError(errorText(e));
    } finally {
      setModelsLoading(false);
    }
  }, [entry.id]);

  useEffect(() => {
    void loadModels();
  }, [loadModels]);

  // Reset pagination whenever the search filter changes.
  useEffect(() => {
    setShownLimit(MODELS_STEP);
  }, [modelQuery]);

  const filteredModels = useMemo(() => {
    const list = models ?? [];
    const q = modelQuery.trim().toLowerCase();
    if (!q) return list;
    return list.filter((m) => m.id.toLowerCase().includes(q));
  }, [models, modelQuery]);

  const visibleModels = filteredModels.slice(0, shownLimit);
  const remainingModels = filteredModels.length - visibleModels.length;
  const anyFilteredOff = filteredModels.some((m) => !m.enabled);
  const anyFilteredOn = filteredModels.some((m) => m.enabled);
  const freeModels = filteredModels.filter((m) => m.free);
  const allFreeOn = freeModels.every((m) => m.enabled);

  async function toggleProvider(enabled: boolean) {
    setToggling(true);
    setError(null);
    try {
      onEntryUpdated(await api.setApiProviderEnabled(entry.id, enabled));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setToggling(false);
    }
  }

  async function handleCheckNow() {
    setChecking(true);
    setError(null);
    try {
      const updated = await api.checkApiProvider(entry.id);
      onEntryUpdated(updated);
      await loadModels();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setChecking(false);
    }
  }

  async function handleRemoveProvider() {
    setRemoving(true);
    setError(null);
    try {
      await api.removeApiProvider(entry.id);
      setConfirmRemove(false);
      onRemoved(entry.id);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setRemoving(false);
    }
  }

  async function toggleModels(ids: string[], enabled: boolean) {
    if (ids.length === 0) return;
    const set = new Set(ids);
    const prev = models;
    setModels((cur) => cur?.map((m) => (set.has(m.id) ? { ...m, enabled } : m)) ?? null);
    setError(null);
    if (ids.length > 1) setBulkBusy(true);
    try {
      onEntryUpdated(await api.setApiModels(entry.id, ids, enabled));
    } catch (e) {
      setModels(prev);
      setError(errorText(e));
    } finally {
      if (ids.length > 1) setBulkBusy(false);
    }
  }

  const checkedText = entry.checkedAt ? `Checked ${formatCheckedAt(entry.checkedAt)}` : "Not checked yet";
  const totalModels = models ? models.length : entry.modelCount;
  const modelsOn = models ? models.filter((m) => m.enabled).length : entry.modelsOn;

  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-3 border-b border-line pb-3">
        <ProviderMark provider={entry.id} name={entry.name} size="lg" />
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-title text-text">{entry.name}</h2>
          <p className="text-xs text-text-muted">{checkedText}</p>
        </div>
        <Toggle
          checked={entry.enabled}
          busy={toggling}
          onChange={(v) => void toggleProvider(v)}
          aria-label={`Turn ${entry.name} ${entry.enabled ? "off" : "on"}`}
        />
        <Button variant="ghost" size="sm" iconOnly icon="x" aria-label="Close details" onClick={onClose} />
      </div>

      {error && <Callout tone="danger">{error}</Callout>}

      {(!entry.keyless || entry.keys.length > 0) && (
        <KeysSection entry={entry} onEntryUpdated={onEntryUpdated} onError={setError} />
      )}

      <section className="flex flex-col gap-2">
        <SectionHeader title="Models" meta={`${modelsOn} of ${totalModels} on`} />
        <div className="flex flex-col gap-2">
          <div className="relative">
            <Icon name="search" size={14} className="pointer-events-none absolute top-2 left-2.5 text-text-muted" />
            <input
              value={modelQuery}
              onChange={(e) => setModelQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape" && modelQuery) {
                  e.stopPropagation();
                  setModelQuery("");
                }
              }}
              placeholder="Find a model"
              aria-label={`Find a model in ${entry.name}`}
              className={`${inputClass({ size: "sm" })} pl-8`}
            />
          </div>
          {filteredModels.length > 0 && (
            <div className="flex flex-wrap items-center justify-end gap-1.5">
              {freeModels.length > 0 && (
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={bulkBusy}
                  onClick={() =>
                    void toggleModels(
                      freeModels.filter((m) => m.enabled === allFreeOn).map((m) => m.id),
                      !allFreeOn,
                    )
                  }
                >
                  {allFreeOn ? "Turn all free off" : "Turn all free on"}
                </Button>
              )}
              <Button
                variant="ghost"
                size="sm"
                disabled={!anyFilteredOff || bulkBusy}
                onClick={() =>
                  void toggleModels(
                    filteredModels.filter((m) => !m.enabled).map((m) => m.id),
                    true,
                  )
                }
              >
                Turn all on
              </Button>
              <Button
                variant="ghost"
                size="sm"
                disabled={!anyFilteredOn || bulkBusy}
                onClick={() =>
                  void toggleModels(
                    filteredModels.filter((m) => m.enabled).map((m) => m.id),
                    false,
                  )
                }
              >
                Turn all off
              </Button>
            </div>
          )}
        </div>

        {modelsLoading && !models ? (
          <p className="flex items-center gap-2 py-2 text-xs text-text-muted">
            <Spinner /> Loading models
          </p>
        ) : modelsError ? (
          <Callout tone="danger">{modelsError}</Callout>
        ) : filteredModels.length === 0 ? (
          <p className="py-2 text-xs text-text-muted">
            {modelQuery.trim() ? `No models match "${modelQuery.trim()}".` : "No models listed yet."}
          </p>
        ) : (
          <div className="flex flex-col divide-y divide-line">
            {visibleModels.map((m) => {
              const ctx = formatContextWindow(m.contextWindow);
              return (
                <div key={m.id} className="flex items-center gap-2 py-2">
                  <span className="min-w-0 flex-1 truncate font-mono text-xs text-text" title={m.id}>
                    {m.id}
                  </span>
                  {m.tools === true && <Badge>Tools</Badge>}
                  {ctx && (
                    <span className="w-10 shrink-0 text-right font-mono text-xs text-text-muted tabular-nums">
                      {ctx}
                    </span>
                  )}
                  <Toggle
                    checked={m.enabled}
                    onChange={(next) => void toggleModels([m.id], next)}
                    aria-label={`${m.id}, ${m.enabled ? "on" : "off"}`}
                  />
                </div>
              );
            })}
            {remainingModels > 0 && (
              <div className="pt-2">
                <Button variant="ghost" size="sm" onClick={() => setShownLimit((n) => n + MODELS_STEP)}>
                  Show {Math.min(remainingModels, MODELS_STEP)} more ({remainingModels} left)
                </Button>
              </div>
            )}
          </div>
        )}
        <p className="text-xs text-text-muted">Models that are on show up in the model menu.</p>
      </section>

      <div className="flex items-center justify-between gap-2 pt-1">
        <Button size="sm" icon="refresh" busy={checking} onClick={() => void handleCheckNow()}>
          {checking ? "Checking…" : "Check now"}
        </Button>
        <Button size="sm" variant="danger" onClick={() => setConfirmRemove(true)}>
          Remove provider
        </Button>
      </div>

      <ConfirmDialog
        open={confirmRemove}
        title={`Remove ${entry.name}?`}
        tone="danger"
        confirmLabel="Remove provider"
        cancelLabel="Keep provider"
        busy={removing}
        onConfirm={() => void handleRemoveProvider()}
        onCancel={() => setConfirmRemove(false)}
      >
        {entry.keyless
          ? `Its settings are deleted and its models are removed from Central API.`
          : `Its ${entry.keys.length === 1 ? "key is" : "keys are"} deleted from Windows Credential Manager and its models are removed from Central API.`}
      </ConfirmDialog>
    </div>
  );
}

/** Ordered key list with drag-and-drop, keyboard reordering, rename/remove menu and add-key form. */
function KeysSection({
  entry,
  onEntryUpdated,
  onError,
}: {
  entry: EntryView;
  onEntryUpdated: (updated: EntryView) => void;
  onError: (msg: string | null) => void;
}) {
  const [dragId, setDragId] = useState<string | null>(null);
  const [overId, setOverId] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<KeyView | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [renameBusy, setRenameBusy] = useState(false);
  const [removingKey, setRemovingKey] = useState<KeyView | null>(null);
  const [removeBusy, setRemoveBusy] = useState(false);
  const [adding, setAdding] = useState(false);
  const [addError, setAddError] = useState<string | null>(null);
  const [liveMove, setLiveMove] = useState("");
  const addInputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  // Never keep a pasted key in the DOM after leaving this provider.
  useEffect(() => {
    const el = addInputRef.current;
    return () => {
      if (el) el.value = "";
    };
  }, []);

  async function reorder(keyIds: string[], movedLabel?: string, newPos?: number) {
    onError(null);
    try {
      const updated = await api.orderApiKeys(entry.id, keyIds);
      onEntryUpdated(updated);
      if (movedLabel && newPos !== undefined) {
        setLiveMove(`Moved ${movedLabel} to position ${newPos} of ${keyIds.length}.`);
      }
    } catch (e) {
      onError(errorText(e));
    }
  }

  function moveKey(index: number, delta: -1 | 1) {
    const nextIdx = index + delta;
    if (nextIdx < 0 || nextIdx >= entry.keys.length) return;
    const key = entry.keys[index];
    const ids = entry.keys.map((k) => k.id);
    [ids[index], ids[nextIdx]] = [ids[nextIdx], ids[index]];
    void reorder(ids, key.label, nextIdx + 1).then(() => {
      requestAnimationFrame(() => {
        listRef.current?.querySelector<HTMLElement>(`[data-key-handle="${CSS.escape(key.id)}"]`)?.focus();
      });
    });
  }

  function onHandleKeyDown(e: KeyboardEvent<HTMLButtonElement>, index: number) {
    if (e.key === "ArrowUp") {
      e.preventDefault();
      moveKey(index, -1);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      moveKey(index, 1);
    }
  }

  function handleDrop(targetId: string) {
    setOverId(null);
    if (!dragId || dragId === targetId) return;
    const ids = entry.keys.map((k) => k.id);
    const from = ids.indexOf(dragId);
    const to = ids.indexOf(targetId);
    if (from < 0 || to < 0) return;
    ids.splice(from, 1);
    ids.splice(to, 0, dragId);
    const moved = entry.keys[from];
    setDragId(null);
    void reorder(ids, moved?.label, to + 1);
  }

  async function handleToggleKey(key: KeyView, enabled: boolean) {
    onError(null);
    try {
      onEntryUpdated(await api.updateApiKey(entry.id, key.id, key.label, enabled));
    } catch (e) {
      onError(errorText(e));
    }
  }

  async function handleRenameSubmit() {
    if (!renaming) return;
    const nextLabel = renameDraft.trim();
    if (!nextLabel) return;
    setRenameBusy(true);
    onError(null);
    try {
      onEntryUpdated(await api.updateApiKey(entry.id, renaming.id, nextLabel, renaming.enabled));
      setRenaming(null);
    } catch (e) {
      onError(errorText(e));
    } finally {
      setRenameBusy(false);
    }
  }

  async function handleRemoveKey() {
    if (!removingKey) return;
    setRemoveBusy(true);
    onError(null);
    try {
      onEntryUpdated(await api.removeApiKey(entry.id, removingKey.id));
      setRemovingKey(null);
    } catch (e) {
      onError(errorText(e));
    } finally {
      setRemoveBusy(false);
    }
  }

  async function handleAddKey(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const el = addInputRef.current;
    const raw = el ? el.value.trim() : "";
    if (el) el.value = "";
    if (!raw) {
      setAddError("Paste a key first.");
      el?.focus();
      return;
    }
    setAdding(true);
    setAddError(null);
    try {
      onEntryUpdated(await api.addApiKey(entry.id, null, raw));
    } catch (err) {
      setAddError(errorText(err));
      el?.focus();
    } finally {
      setAdding(false);
    }
  }

  return (
    <section className="flex flex-col gap-1">
      <SectionHeader title="Keys" meta="tried in this order" />
      <span className="sr-only" aria-live="polite">
        {liveMove}
      </span>
      <div ref={listRef} className="flex flex-col divide-y divide-line">
        {entry.keys.map((k, index) => {
          const text = keyStatusText(k);
          const dot = providerStateStatus(k.enabled ? k.state : "off");
          return (
            <div
              key={k.id}
              draggable={entry.keys.length > 1}
              onDragStart={(e) => {
                setDragId(k.id);
                e.dataTransfer.effectAllowed = "move";
                e.dataTransfer.setData("text/plain", k.id);
              }}
              onDragOver={(e) => {
                if (dragId && dragId !== k.id) {
                  e.preventDefault();
                  setOverId(k.id);
                }
              }}
              onDragLeave={() => {
                if (overId === k.id) setOverId(null);
              }}
              onDrop={(e) => {
                e.preventDefault();
                handleDrop(k.id);
              }}
              onDragEnd={() => {
                setDragId(null);
                setOverId(null);
              }}
              className={`flex items-center gap-2 py-2.5 ${
                overId === k.id ? "border-t-2 border-t-accent" : ""
              } ${dragId === k.id ? "opacity-50" : ""}`}
            >
              <Button
                variant="ghost"
                size="sm"
                iconOnly
                icon="grip"
                data-key-handle={k.id}
                disabled={entry.keys.length < 2}
                aria-label={`Reorder ${k.label}, position ${index + 1} of ${entry.keys.length}. Use Up and Down arrows.`}
                tooltip="Drag or press Up and Down arrows to reorder"
                onKeyDown={(e) => onHandleKeyDown(e, index)}
                className="cursor-grab text-text-muted active:cursor-grabbing"
              />
              <span className="w-4 shrink-0 text-right font-mono text-xs text-text-muted tabular-nums">
                {index + 1}
              </span>
              <div className="min-w-0 flex-1">
                <div className="flex items-baseline gap-1.5 truncate">
                  <span className="truncate text-text">{k.label}</span>
                  <span className="shrink-0 font-mono text-xs text-text-muted">{k.masked}</span>
                </div>
                <StatusDot status={dot} label={text} />
              </div>
              <Toggle
                checked={k.enabled}
                onChange={(v) => void handleToggleKey(k, v)}
                aria-label={`Turn ${k.label} ${k.enabled ? "off" : "on"}`}
              />
              <Menu
                label={`Actions for ${k.label}`}
                placement="bottom-end"
                width={168}
                trigger={(trigger) => (
                  <Button
                    {...trigger}
                    variant="ghost"
                    size="sm"
                    iconOnly
                    icon="more"
                    aria-label={`Actions for ${k.label}`}
                  />
                )}
              >
                <MenuItem
                  icon="edit"
                  onSelect={() => {
                    setRenameDraft(k.label);
                    setRenaming(k);
                  }}
                >
                  Rename
                </MenuItem>
                {entry.keys.length > 1 && (
                  <>
                    <MenuItem icon="chev-u" disabled={index === 0} onSelect={() => moveKey(index, -1)}>
                      Move up
                    </MenuItem>
                    <MenuItem
                      icon="chev-d"
                      disabled={index === entry.keys.length - 1}
                      onSelect={() => moveKey(index, 1)}
                    >
                      Move down
                    </MenuItem>
                  </>
                )}
                <MenuSeparator />
                <MenuItem icon="trash" tone="danger" onSelect={() => setRemovingKey(k)}>
                  Remove
                </MenuItem>
              </Menu>
            </div>
          );
        })}
      </div>

      {!entry.keyless && (
        <form onSubmit={(e) => void handleAddKey(e)} className="flex flex-col gap-1.5 pt-2">
          <div className="flex items-center gap-2">
            <input
              ref={addInputRef}
              type="password"
              autoComplete="off"
              spellCheck={false}
              placeholder="Paste another key"
              aria-label={`Paste another key for ${entry.name}`}
              aria-invalid={addError ? true : undefined}
              className={`${inputClass({ mono: true, size: "sm" })} min-w-0 flex-1`}
            />
            <Button size="sm" type="submit" busy={adding}>
              {adding ? "Checking…" : "Add key"}
            </Button>
          </div>
          {addError && (
            <p role="alert" className="text-xs text-danger">
              {addError}
            </p>
          )}
        </form>
      )}

      <Dialog
        open={renaming !== null}
        onClose={() => setRenaming(null)}
        title="Rename key"
        size="sm"
        closeDisabled={renameBusy}
        onSubmit={() => void handleRenameSubmit()}
        footer={
          <>
            <Button size="sm" onClick={() => setRenaming(null)} disabled={renameBusy}>
              Cancel
            </Button>
            <Button variant="primary" size="sm" type="submit" busy={renameBusy} disabled={!renameDraft.trim()}>
              {renameBusy ? "Saving…" : "Save name"}
            </Button>
          </>
        }
      >
        <Field
          label="Key label"
          value={renameDraft}
          onChange={(e) => setRenameDraft(e.target.value)}
          placeholder="Personal"
          autoFocus
        />
      </Dialog>

      <ConfirmDialog
        open={removingKey !== null}
        title={removingKey ? `Remove key "${removingKey.label}"?` : "Remove key?"}
        tone="danger"
        confirmLabel="Remove key"
        cancelLabel="Keep key"
        busy={removeBusy}
        onConfirm={() => void handleRemoveKey()}
        onCancel={() => setRemovingKey(null)}
      >
        This key is deleted from Windows Credential Manager and can no longer be used for {entry.name}.
      </ConfirmDialog>
    </section>
  );
}

/** Details panel for a provider not yet connected: Get a key, uncontrolled key input, extra fields, Connect. */
function ConnectProviderPanel({
  provider,
  onClose,
  onConnected,
}: {
  provider: CatalogProvider;
  onClose: () => void;
  onConnected: (entry: EntryView) => void;
}) {
  const openExternal = useOpenExternal();
  const keyInputRef = useRef<HTMLInputElement>(null);
  const [fieldValues, setFieldValues] = useState<Record<string, string>>(() =>
    Object.fromEntries(provider.fields.map((f) => [f, ""])),
  );
  const [connecting, setConnecting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Clear any typed or pasted key when closing or switching away.
  useEffect(() => {
    const el = keyInputRef.current;
    return () => {
      if (el) el.value = "";
    };
  }, []);

  async function handleConnect(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const el = keyInputRef.current;
    const rawKey = el ? el.value.trim() : "";
    if (el) el.value = "";

    const trimmedFields: Record<string, string> = {};
    for (const f of provider.fields) {
      const val = (fieldValues[f] ?? "").trim();
      if (!val) {
        setError(`Enter ${fieldLabel(f)}.`);
        return;
      }
      trimmedFields[f] = val;
    }

    if (!provider.keyless && !rawKey) {
      setError("Paste a key to connect.");
      el?.focus();
      return;
    }

    setConnecting(true);
    setError(null);
    try {
      const entry = await api.connectApiProvider(provider.id, trimmedFields, provider.keyless ? null : rawKey);
      onConnected(entry);
    } catch (err) {
      setError(errorText(err));
      el?.focus();
    } finally {
      setConnecting(false);
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-3 border-b border-line pb-3">
        <ProviderMark provider={provider.id} name={provider.name} size="lg" />
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-title text-text">{provider.name}</h2>
          <p className="text-xs text-text-muted">{provider.freeTier ? "Free tier" : "API provider"}</p>
        </div>
        <Button variant="ghost" size="sm" iconOnly icon="x" aria-label="Close details" onClick={onClose} />
      </div>

      <form onSubmit={(e) => void handleConnect(e)} className="flex flex-col gap-3">
        {!provider.keyless && (
          <div className="flex items-center gap-2.5 border-b border-line pb-3">
            <span className="w-4 shrink-0 text-right font-mono text-xs text-text-muted tabular-nums">1</span>
            <span className="min-w-0 flex-1 text-text">Make a key on {provider.name}&apos;s site</span>
            {provider.keyUrl && (
              <Button size="sm" icon="external" onClick={() => openExternal(() => openLink(provider.keyUrl))}>
                Get a key
              </Button>
            )}
          </div>
        )}

        {provider.fields.map((field) => (
          <Field
            key={field}
            label={fieldLabel(field)}
            mono
            value={fieldValues[field] ?? ""}
            onChange={(e) => {
              setFieldValues((cur) => ({ ...cur, [field]: e.target.value }));
              if (error) setError(null);
            }}
            placeholder={`Enter ${fieldLabel(field)}`}
            autoComplete="off"
            spellCheck={false}
          />
        ))}

        {!provider.keyless ? (
          <div className="flex flex-col gap-2">
            <div className="flex items-center gap-2.5">
              <span className="w-4 shrink-0 text-right font-mono text-xs text-text-muted tabular-nums">2</span>
              <label htmlFor={`connect-key-${provider.id}`} className="text-text">
                Paste it here
              </label>
            </div>
            <div className="flex items-center gap-2">
              <input
                id={`connect-key-${provider.id}`}
                ref={keyInputRef}
                type="password"
                autoComplete="off"
                spellCheck={false}
                placeholder="Paste API key"
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? `connect-error-${provider.id}` : undefined}
                className={`${inputClass({ mono: true })} min-w-0 flex-1`}
              />
              <Button variant="primary" size="md" type="submit" busy={connecting}>
                {connecting ? "Connecting…" : "Connect"}
              </Button>
            </div>
            {error && (
              <p id={`connect-error-${provider.id}`} role="alert" className="text-xs text-danger">
                {error}
              </p>
            )}
            <p className="text-xs text-text-muted">
              Central checks the key, then loads the models. The key is kept in Windows Credential Manager and only sent
              to {provider.name}.
            </p>
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            <div className="flex items-center gap-2">
              <Button variant="primary" size="md" type="submit" busy={connecting}>
                {connecting ? "Connecting…" : "Connect"}
              </Button>
            </div>
            {error && (
              <p role="alert" className="text-xs text-danger">
                {error}
              </p>
            )}
            <p className="text-xs text-text-muted">
              No key needed. Central checks {provider.name} and loads its models.
            </p>
          </div>
        )}
      </form>

      <section className="flex flex-col gap-1.5 pt-1">
        <SectionHeader title="Address" />
        <p className="font-mono text-xs break-all text-text-muted">{provider.baseUrl}</p>
      </section>
    </div>
  );
}
