// Modal dialog for adding, editing and removing owner-defined daily quota limits on one API
// provider (T-193). Opened from QuotaView's "Set a limit" button and saves the full list through
// `api.setApiLimits`.
import { useEffect, useMemo, useState } from "react";
import { Button, Callout, Dialog, Field, FormField, SectionHeader, inputClass } from "../ui";
import { errorText, type OwnLimit, type ProviderModel, type QuotaEntryView } from "./api";
import { api } from "./client";
import { formatOwnLimitSummary, mergeOwnLimit, parsePositiveWholeNumber } from "./display";

function ownLimitsEqual(a: readonly OwnLimit[], b: readonly OwnLimit[]): boolean {
  if (a.length !== b.length) return false;
  return a.every(
    (item, i) => item.model === b[i].model && item.requests === b[i].requests && item.tokens === b[i].tokens,
  );
}

/** Dialog to configure optional per-day requests and tokens limits for one provider or model. */
export function QuotaLimitDialog({
  open,
  entry,
  onClose,
  onSaved,
}: {
  open: boolean;
  entry: QuotaEntryView | null;
  onClose: () => void;
  onSaved: () => void;
}) {
  const [draftLimits, setDraftLimits] = useState<OwnLimit[]>([]);
  const [selectedModel, setSelectedModel] = useState("");
  const [requestsText, setRequestsText] = useState("");
  const [tokensText, setTokensText] = useState("");
  const [requestsError, setRequestsError] = useState<string | null>(null);
  const [tokensError, setTokensError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [enabledModels, setEnabledModels] = useState<string[]>([]);

  const entryId = entry?.id ?? null;

  // Reset form state whenever the dialog opens for a provider.
  useEffect(() => {
    if (!open || !entry) return;
    const initial = entry.ownLimits.map((l) => ({ ...l }));
    const allModelsLimit = initial.find((l) => l.model === null) ?? null;
    setDraftLimits(initial);
    setSelectedModel("");
    setRequestsText(allModelsLimit?.requests != null ? String(allModelsLimit.requests) : "");
    setTokensText(allModelsLimit?.tokens != null ? String(allModelsLimit.tokens) : "");
    setRequestsError(null);
    setTokensError(null);
    setSaveError(null);
    setSaving(false);
    // Intentionally keyed on open + entryId so background 15 s quota polls do not wipe user edits.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, entryId]);

  // Load this provider's switched-on models so the model selector lists both used and enabled models.
  useEffect(() => {
    if (!open || !entryId) return;
    let alive = true;
    setEnabledModels([]);
    api
      .apiProviderModels(entryId)
      .then((list: ProviderModel[]) => {
        if (alive) setEnabledModels(list.filter((m) => m.enabled).map((m) => m.id));
      })
      .catch(() => {
        /* fallback to models already seen in quota data */
      });
    return () => {
      alive = false;
    };
  }, [open, entryId]);

  const modelOptions = useMemo(() => {
    const seen = new Set<string>();
    if (entry) {
      for (const k of entry.keys) {
        for (const m of k.models) {
          if (m.model) seen.add(m.model);
        }
      }
    }
    for (const m of enabledModels) {
      if (m) seen.add(m);
    }
    for (const l of draftLimits) {
      if (l.model) seen.add(l.model);
    }
    return [...seen].sort((a, b) => a.localeCompare(b));
  }, [entry, enabledModels, draftLimits]);

  function handleModelChange(nextModel: string) {
    setSelectedModel(nextModel);
    const target = nextModel || null;
    const existing = draftLimits.find((l) => l.model === target) ?? null;
    setRequestsText(existing?.requests != null ? String(existing.requests) : "");
    setTokensText(existing?.tokens != null ? String(existing.tokens) : "");
    setRequestsError(null);
    setTokensError(null);
    setSaveError(null);
  }

  function handleRemove(model: string | null) {
    const next = draftLimits.filter((l) => l.model !== model);
    setDraftLimits(next);
    if ((selectedModel || null) === model) {
      setRequestsText("");
      setTokensText("");
      setRequestsError(null);
      setTokensError(null);
    }
    setSaveError(null);
  }

  async function handleSubmit() {
    if (!entry) return;
    const req = parsePositiveWholeNumber(requestsText);
    const tok = parsePositiveWholeNumber(tokensText);
    setRequestsError(req.error);
    setTokensError(tok.error);
    setSaveError(null);
    if (req.error || tok.error) return;

    const target = selectedModel || null;
    const nextLimits = mergeOwnLimit(draftLimits, { model: target, requests: req.value, tokens: tok.value });

    if (req.value === null && tok.value === null && ownLimitsEqual(nextLimits, entry.ownLimits)) {
      setSaveError(
        draftLimits.length > 0
          ? "Enter a requests or tokens limit above 0, or remove an existing limit."
          : "Enter a requests or tokens limit above 0.",
      );
      return;
    }

    setSaving(true);
    try {
      await api.setApiLimits(entry.id, nextLimits);
      onSaved();
      onClose();
    } catch (e) {
      setSaveError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Dialog
      open={open && entry !== null}
      onClose={onClose}
      onSubmit={() => void handleSubmit()}
      closeDisabled={saving}
      title={entry ? `Set a limit for ${entry.name}` : "Set a limit"}
      description="Limits are optional and only make Auto move on earlier. A model you pick by name is still asked."
      size="sm"
      footer={
        <>
          <Button size="sm" onClick={onClose} disabled={saving}>
            Cancel
          </Button>
          <Button size="sm" variant="primary" type="submit" busy={saving}>
            {saving ? "Saving…" : "Save"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3.5">
        {saveError && (
          <Callout tone="danger">
            <p role="alert">{saveError}</p>
          </Callout>
        )}

        <FormField label="Model">
          {(control) => (
            <select
              {...control}
              value={selectedModel}
              disabled={saving}
              onChange={(e) => handleModelChange(e.target.value)}
              className={inputClass()}
            >
              <option value="">All models</option>
              {modelOptions.map((model) => (
                <option key={model} value={model}>
                  {model}
                </option>
              ))}
            </select>
          )}
        </FormField>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field
            label="Requests per day"
            mono
            inputMode="numeric"
            placeholder="No limit"
            value={requestsText}
            disabled={saving}
            error={requestsError ?? undefined}
            hint="Optional whole number above 0."
            onChange={(e) => {
              setRequestsText(e.target.value);
              if (requestsError) setRequestsError(null);
              if (saveError) setSaveError(null);
            }}
          />
          <Field
            label="Tokens per day"
            mono
            inputMode="numeric"
            placeholder="No limit"
            value={tokensText}
            disabled={saving}
            error={tokensError ?? undefined}
            hint="Optional whole number above 0."
            onChange={(e) => {
              setTokensText(e.target.value);
              if (tokensError) setTokensError(null);
              if (saveError) setSaveError(null);
            }}
          />
        </div>

        {draftLimits.length > 0 && (
          <section className="flex flex-col pt-1">
            <SectionHeader title="Your limits" meta={String(draftLimits.length)} className="mb-1.5" />
            <div className="flex flex-col divide-y divide-line border-t border-line">
              {draftLimits.map((item) => {
                const label = item.model ?? "All models";
                return (
                  <div key={item.model ?? "__all__"} className="flex items-center gap-2 py-2">
                    <div className="min-w-0 flex-1">
                      <div
                        className={`truncate text-xs text-text ${item.model ? "font-mono" : "font-medium"}`}
                        title={label}
                      >
                        {label}
                      </div>
                      <div className="text-xs text-text-muted tabular-nums">{formatOwnLimitSummary(item)}</div>
                    </div>
                    <Button
                      variant="ghost"
                      size="sm"
                      disabled={saving}
                      aria-label={`Remove limit for ${label}`}
                      onClick={() => handleRemove(item.model)}
                    >
                      Remove
                    </Button>
                  </div>
                );
              })}
            </div>
          </section>
        )}
      </div>
    </Dialog>
  );
}
