// Settings tab (T-016): appearance theme override, optional per-job cost/token limits,
// and provider status / Windows Credential Manager key management.
// Raw API keys are read directly from an uncontrolled input ref, sent to Rust, and cleared
// immediately — never stored in React state, localStorage, or logs.
import { useLatestRequest } from "../components/useLatestRequest";
import { type FormEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { IconRefresh } from "@tabler/icons-react";
import type { AppSettings, ProviderStatus, ThemePreference, WorkerPermissions } from "./api";
import { errorText } from "./api";
import { api } from "./client";

export interface SettingsViewProps {
  onThemeChange?: (theme: ThemePreference) => void;
}

const DEFAULT_COST_LIMIT_USD = 5.0;
const DEFAULT_TOKEN_LIMIT = 500_000;
const DEFAULT_WORKER_MINUTES = 60;
// Ollama context window bounds; match MIN/MAX_OLLAMA_CONTEXT in store/model.rs.
const DEFAULT_OLLAMA_CONTEXT = 32_768;
const MIN_OLLAMA_CONTEXT = 2_048;
const MAX_OLLAMA_CONTEXT = 1_048_576;
const TOAST_MS = 3000;

const WORKER_OPTIONS: { id: WorkerPermissions; label: string }[] = [
  { id: "acceptEdits", label: "File edits" },
  { id: "fullAccess", label: "Full access" },
];

const THEME_OPTIONS: { id: ThemePreference; label: string }[] = [
  { id: "system", label: "System" },
  { id: "light", label: "Light" },
  { id: "dark", label: "Dark" },
];

type CanonicalProviderId =
  | "claude"
  | "antigravity"
  | "anthropic"
  | "openai"
  | "ollama"
  | "strata"
  | "freellm"
  | "codex";

const PROVIDER_ORDER: CanonicalProviderId[] = [
  "claude",
  "antigravity",
  "anthropic",
  "openai",
  "ollama",
  "strata",
  "freellm",
  "codex",
];

function canonicalId(raw: string): CanonicalProviderId | null {
  const key = raw.toLowerCase().replace(/[^a-z0-9]/g, "");
  switch (key) {
    case "claude":
    case "claudecode":
      return "claude";
    case "antigravity":
    case "agy":
      return "antigravity";
    case "anthropic":
    case "anthropicapi":
      return "anthropic";
    case "openai":
    case "openaiapi":
      return "openai";
    case "ollama":
      return "ollama";
    case "strata":
      return "strata";
    case "freellm":
    case "freellmapi":
      return "freellm";
    case "codex":
    case "codexcli":
      return "codex";
    default:
      return null;
  }
}

function defaultProviderFallback(id: CanonicalProviderId): ProviderStatus {
  switch (id) {
    case "claude":
      return {
        id: "claude",
        label: "Claude Code",
        kind: "cli",
        available: false,
        configured: false,
        maskedKey: null,
        detail: null,
        models: [],
      };
    case "antigravity":
      return {
        id: "antigravity",
        label: "Antigravity",
        kind: "cli",
        available: false,
        configured: false,
        maskedKey: null,
        detail: null,
        models: [],
      };
    case "anthropic":
      return {
        id: "anthropic",
        label: "Anthropic API",
        kind: "api",
        available: false,
        configured: false,
        maskedKey: null,
        detail: null,
        models: [],
      };
    case "openai":
      return {
        id: "openai",
        label: "OpenAI API",
        kind: "api",
        available: false,
        configured: false,
        maskedKey: null,
        detail: null,
        models: [],
      };
    case "ollama":
      return {
        id: "ollama",
        label: "Ollama",
        kind: "local",
        available: false,
        configured: false,
        maskedKey: null,
        detail: "http://127.0.0.1:11434",
        models: [],
      };
    case "strata":
      return {
        id: "strata",
        label: "Strata",
        kind: "local",
        available: false,
        configured: false,
        maskedKey: null,
        detail: "http://127.0.0.1:8080",
        models: [],
      };
    case "freellm":
      return {
        id: "freellm",
        label: "FreeLLMAPI",
        kind: "local",
        available: false,
        configured: false,
        maskedKey: null,
        detail: "http://127.0.0.1:31415",
        models: [],
      };
    case "codex":
      return {
        id: "codex",
        label: "Codex CLI",
        kind: "cli",
        available: false,
        configured: false,
        maskedKey: null,
        detail: null,
        models: [],
      };
  }
}

function ToggleSwitch({
  checked,
  label,
  onToggle,
}: {
  checked: boolean;
  label: string;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={onToggle}
      className={`relative h-[19px] w-[34px] shrink-0 cursor-pointer rounded-full border transition-colors duration-120 ease-out ${
        checked ? "border-primary bg-primary" : "border-line-strong bg-sunk"
      }`}
    >
      <span
        aria-hidden="true"
        className={`absolute top-[2px] left-[2px] size-[13px] rounded-full transition-transform duration-120 ease-out ${
          checked ? "translate-x-[15px] bg-on-primary" : "translate-x-0 bg-fg-muted"
        }`}
      />
    </button>
  );
}

interface CredentialFormProps {
  placeholder: string;
  saveLabel: string;
  saving: boolean;
  onSave: (rawValue: string) => Promise<void>;
  onCancel: () => void;
}

function CredentialForm({ placeholder, saveLabel, saving, onSave, onCancel }: CredentialFormProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const [formError, setFormError] = useState<string | null>(null);

  useEffect(() => {
    inputRef.current?.focus();
    const el = inputRef.current;
    return () => {
      if (el) el.value = "";
    };
  }, []);

  async function handleSubmit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const el = inputRef.current;
    const raw = el ? el.value.trim() : "";
    if (el) el.value = "";
    if (raw.length < 4) {
      setFormError("Enter a valid key or token.");
      el?.focus();
      return;
    }
    setFormError(null);
    await onSave(raw);
  }

  function handleCancel() {
    if (inputRef.current) inputRef.current.value = "";
    onCancel();
  }

  return (
    <form onSubmit={handleSubmit} className="space-y-2 rounded-lg border border-line bg-sunk p-2.5">
      <div className="flex items-center gap-2">
        <input
          ref={inputRef}
          type="password"
          autoComplete="off"
          spellCheck={false}
          placeholder={placeholder}
          aria-label={placeholder}
          aria-invalid={formError ? true : undefined}
          aria-describedby={formError ? "credential-form-error" : undefined}
          className="h-8 flex-1 rounded-lg border border-line-strong bg-raised px-2.5 font-mono text-[12px] text-fg placeholder:text-fg-muted"
        />
        <button
          type="submit"
          disabled={saving}
          className="h-8 rounded-lg bg-primary px-3 text-[12px] font-medium text-on-primary transition-opacity duration-120 hover:opacity-90 disabled:opacity-50"
        >
          {saving ? "Saving…" : saveLabel}
        </button>
        <button
          type="button"
          onClick={handleCancel}
          className="h-8 rounded-lg border border-line-strong px-2.5 text-[12px] text-fg transition-colors duration-120 hover:bg-hover"
        >
          Cancel
        </button>
      </div>
      {formError && (
        <div id="credential-form-error" role="alert" className="text-[11px] text-danger">
          {formError}
        </div>
      )}
      <div className="text-[11px] text-fg-muted">
        Stored encrypted in Windows Credential Manager. Never written to disk, logs, or UI state.
      </div>
    </form>
  );
}

export default function SettingsView({ onThemeChange }: SettingsViewProps) {
  const [settings, setSettings] = useState<AppSettings>({
    theme: "system",
    costLimitUsd: null,
    tokenLimit: null,
    workerPermissions: "acceptEdits",
    workerMaxMinutes: null,
    ollamaContextTokens: null,
  });
  const [minutesDraft, setMinutesDraft] = useState(String(DEFAULT_WORKER_MINUTES));
  const [contextDraft, setContextDraft] = useState(String(DEFAULT_OLLAMA_CONTEXT));
  const [costDraft, setCostDraft] = useState(DEFAULT_COST_LIMIT_USD.toFixed(2));
  const [tokenDraft, setTokenDraft] = useState(String(DEFAULT_TOKEN_LIMIT));
  const [savingSettings, setSavingSettings] = useState(false);

  const [providers, setProviders] = useState<ProviderStatus[]>([]);
  const [checkingProviders, setCheckingProviders] = useState(false);
  const [openKeyForm, setOpenKeyForm] = useState<"anthropic" | "openai" | "freellm" | null>(null);
  const [savingKeyFor, setSavingKeyFor] = useState<string | null>(null);

  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(null), TOAST_MS);
    return () => clearTimeout(timer);
  }, [toast]);

  // Only the newest load of each kind may update the view, and none after unmount.
  const beginSettingsLoad = useLatestRequest();
  const beginProvidersLoad = useLatestRequest();

  const loadSettings = useCallback(async () => {
    const current = beginSettingsLoad();
    try {
      const loaded = await api.getSettings();
      if (!current()) return;
      setSettings(loaded);
      if (loaded.costLimitUsd !== null) {
        setCostDraft(loaded.costLimitUsd.toFixed(2));
      }
      if (loaded.tokenLimit !== null) {
        setTokenDraft(String(loaded.tokenLimit));
      }
      if (loaded.workerMaxMinutes !== null) {
        setMinutesDraft(String(loaded.workerMaxMinutes));
      }
      if (loaded.ollamaContextTokens !== null) {
        setContextDraft(String(loaded.ollamaContextTokens));
      }
    } catch (e) {
      if (current()) setError(errorText(e));
    }
  }, [beginSettingsLoad]);

  const loadProviders = useCallback(
    async (toastMessage?: string) => {
      const current = beginProvidersLoad();
      setCheckingProviders(true);
      setError(null);
      try {
        const next = await api.providerStatuses();
        if (!current()) return null;
        setProviders(next);
        if (toastMessage) setToast(toastMessage);
        return next;
      } catch (e) {
        if (current()) setError(errorText(e));
        return null;
      } finally {
        if (current()) setCheckingProviders(false);
      }
    },
    [beginProvidersLoad],
  );

  useEffect(() => {
    loadSettings();
    loadProviders();
  }, [loadSettings, loadProviders]);

  const persistSettings = useCallback(async (next: AppSettings, toastMsg?: string) => {
    setSettings(next);
    setSavingSettings(true);
    setError(null);
    try {
      const saved = await api.saveSettings(next);
      setSettings(saved);
      if (toastMsg) setToast(toastMsg);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSavingSettings(false);
    }
  }, []);

  function handleThemeSelect(theme: ThemePreference) {
    onThemeChange?.(theme);
    persistSettings({ ...settings, theme });
  }

  function handleWorkerPermissions(workerPermissions: WorkerPermissions) {
    if (workerPermissions === settings.workerPermissions) return;
    persistSettings(
      { ...settings, workerPermissions },
      workerPermissions === "fullAccess"
        ? "Workers can now run any command without asking."
        : "Workers are limited to file edits.",
    );
  }

  function handleToggleCostLimit() {
    if (settings.costLimitUsd !== null) {
      persistSettings({ ...settings, costLimitUsd: null }, "Per-job API cost limit turned off.");
      return;
    }
    const parsed = Number.parseFloat(costDraft);
    const nextVal = Number.isFinite(parsed) && parsed >= 0.5 ? parsed : DEFAULT_COST_LIMIT_USD;
    setCostDraft(nextVal.toFixed(2));
    persistSettings({ ...settings, costLimitUsd: nextVal }, `Per-job API cost limit set to $${nextVal.toFixed(2)}.`);
  }

  function commitCostDraft() {
    if (settings.costLimitUsd === null) return;
    const parsed = Number.parseFloat(costDraft);
    const nextVal = Number.isFinite(parsed) && parsed >= 0.5 ? Math.round(parsed * 100) / 100 : DEFAULT_COST_LIMIT_USD;
    setCostDraft(nextVal.toFixed(2));
    if (nextVal !== settings.costLimitUsd) {
      persistSettings({ ...settings, costLimitUsd: nextVal });
    }
  }

  function handleToggleTokenLimit() {
    if (settings.tokenLimit !== null) {
      persistSettings({ ...settings, tokenLimit: null }, "Per-job token limit turned off.");
      return;
    }
    const parsed = Number.parseInt(tokenDraft, 10);
    const nextVal = Number.isFinite(parsed) && parsed >= 10_000 ? parsed : DEFAULT_TOKEN_LIMIT;
    setTokenDraft(String(nextVal));
    persistSettings({ ...settings, tokenLimit: nextVal }, "Per-job token limit enabled.");
  }

  function commitTokenDraft() {
    if (settings.tokenLimit === null) return;
    const parsed = Number.parseInt(tokenDraft, 10);
    const nextVal = Number.isFinite(parsed) && parsed >= 10_000 ? parsed : DEFAULT_TOKEN_LIMIT;
    setTokenDraft(String(nextVal));
    if (nextVal !== settings.tokenLimit) {
      persistSettings({ ...settings, tokenLimit: nextVal });
    }
  }

  function parseMinutes(raw: string): number {
    const n = Number.parseInt(raw, 10);
    return Number.isFinite(n) && n >= 1 && n <= 10_080 ? n : DEFAULT_WORKER_MINUTES;
  }

  function handleToggleWorkerMinutes() {
    if (settings.workerMaxMinutes !== null) {
      persistSettings({ ...settings, workerMaxMinutes: null }, "Worker runtime limit turned off.");
      return;
    }
    const next = parseMinutes(minutesDraft);
    setMinutesDraft(String(next));
    persistSettings({ ...settings, workerMaxMinutes: next }, "Worker runtime limit enabled.");
  }

  function commitMinutesDraft() {
    if (settings.workerMaxMinutes === null) return;
    const next = parseMinutes(minutesDraft);
    setMinutesDraft(String(next));
    if (next !== settings.workerMaxMinutes) {
      persistSettings({ ...settings, workerMaxMinutes: next });
    }
  }

  function parseContext(raw: string): number {
    const n = Number.parseInt(raw, 10);
    return Number.isFinite(n) && n >= MIN_OLLAMA_CONTEXT && n <= MAX_OLLAMA_CONTEXT
      ? n
      : DEFAULT_OLLAMA_CONTEXT;
  }

  // Settings > Build-job workers > Ollama context window (T-018). Off keeps Ollama's default.
  function handleToggleOllamaContext() {
    if (settings.ollamaContextTokens !== null) {
      persistSettings({ ...settings, ollamaContextTokens: null }, "Ollama uses its own context window.");
      return;
    }
    const next = parseContext(contextDraft);
    setContextDraft(String(next));
    persistSettings({ ...settings, ollamaContextTokens: next }, "Ollama context window set.");
  }

  function commitContextDraft() {
    if (settings.ollamaContextTokens === null) return;
    const next = parseContext(contextDraft);
    setContextDraft(String(next));
    if (next !== settings.ollamaContextTokens) {
      persistSettings({ ...settings, ollamaContextTokens: next });
    }
  }

  async function handleSaveKey(providerId: "anthropic" | "openai" | "freellm", label: string, rawKey: string) {
    setSavingKeyFor(providerId);
    setError(null);
    try {
      const result = await api.setProviderKey(providerId, rawKey);
      setProviders((prev) => {
        let matched = false;
        const updated = prev.map((p) => {
          if (canonicalId(p.id) === providerId) {
            matched = true;
            return {
              ...p,
              configured: result.configured,
              available: p.kind === "api" ? result.configured : p.available,
              maskedKey: result.masked,
            };
          }
          return p;
        });
        if (!matched) {
          const fallback = defaultProviderFallback(providerId);
          updated.push({
            ...fallback,
            configured: result.configured,
            available: fallback.kind === "api" ? result.configured : fallback.available,
            maskedKey: result.masked,
          });
        }
        return updated;
      });
      setOpenKeyForm(null);
      setToast(`${label} saved to Windows Credential Manager.`);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSavingKeyFor(null);
    }
  }

  async function handleRemoveKey(providerId: "anthropic" | "openai" | "freellm", label: string) {
    setSavingKeyFor(providerId);
    setError(null);
    try {
      const result = await api.deleteProviderKey(providerId);
      setProviders((prev) =>
        prev.map((p) =>
          canonicalId(p.id) === providerId
            ? {
                ...p,
                configured: result.configured,
                available: p.kind === "api" ? false : p.available,
                maskedKey: result.masked,
              }
            : p,
        ),
      );
      if (openKeyForm === providerId) setOpenKeyForm(null);
      setToast(`${label} removed from Windows Credential Manager.`);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSavingKeyFor(null);
    }
  }

  async function handleProbeStrata() {
    const next = await loadProviders();
    if (!next) return;
    const strata = next.find((p) => canonicalId(p.id) === "strata");
    if (strata?.available) {
      setToast(`Strata responded on ${strata.detail ?? "http://127.0.0.1:8080"}.`);
    } else {
      setToast("Strata server is currently stopped.");
    }
  }

  const orderedProviders = useMemo(() => {
    const byCanonical = new Map<CanonicalProviderId, ProviderStatus>();
    const extras: ProviderStatus[] = [];

    for (const p of providers) {
      const canon = canonicalId(p.id);
      if (canon) {
        byCanonical.set(canon, p);
      } else {
        extras.push(p);
      }
    }

    const core = PROVIDER_ORDER.map((id) => ({
      canon: id,
      status: byCanonical.get(id) ?? defaultProviderFallback(id),
    }));

    return { core, extras };
  }, [providers]);

  const costEnabled = settings.costLimitUsd !== null;
  const tokenEnabled = settings.tokenLimit !== null;

  return (
    <main className="relative flex min-h-0 flex-col bg-page">
      <header className="flex h-[44px] shrink-0 items-center justify-between border-b border-line px-4">
        <h1 className="text-[15px] font-medium text-fg">Settings</h1>
        <span className="font-mono text-[11px] text-fg-muted">
          settings.json · Windows Credential Manager
        </span>
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        <div className="max-w-[720px] space-y-6">
          {error && (
            <div className="rounded-lg bg-warning-bg px-3 py-2 text-[12px] text-warning" role="alert">
              {error}
            </div>
          )}

          <section className="space-y-2.5">
            <h2 className="text-[13px] font-medium text-fg">Appearance</h2>
            <div className="flex items-center justify-between gap-4 rounded-lg border border-line bg-page p-3.5">
              <div>
                <div className="text-[13px] text-fg">Theme</div>
                <div className="text-[11px] text-fg-muted">
                  Follows the Windows light or dark setting by default.
                </div>
              </div>
              <div
                className="inline-flex rounded-lg border border-line-strong bg-sunk p-0.5 text-[12px]"
                role="group"
                aria-label="Theme override"
              >
                {THEME_OPTIONS.map((opt) => {
                  const active = settings.theme === opt.id;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      aria-pressed={active}
                      onClick={() => handleThemeSelect(opt.id)}
                      className={
                        active
                          ? "rounded-md border border-line bg-page px-2.5 py-1 font-medium text-fg"
                          : "rounded-md px-2.5 py-1 text-fg-2 transition-colors duration-120 hover:bg-hover"
                      }
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>
            </div>
          </section>

          <section className="space-y-2.5">
            <h2 className="text-[13px] font-medium text-fg">Build-job workers</h2>
            <div className="rounded-lg border border-line bg-page p-3.5">
              <div className="flex items-center justify-between gap-4">
                <div>
                  <div className="text-[13px] text-fg">Permissions</div>
                  <div className="text-[11px] text-fg-muted">
                    File edits: Claude Code and Antigravity edit files only; hub workers also run build and test commands (cargo, npm, git, ...). With no job limit set, a worker runs until it finishes or you stop it.
                  </div>
                </div>
                <div
                  className="inline-flex shrink-0 rounded-lg border border-line-strong bg-sunk p-0.5 text-[12px]"
                  role="group"
                  aria-label="Worker permissions"
                >
                  {WORKER_OPTIONS.map((opt) => {
                    const active = settings.workerPermissions === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        aria-pressed={active}
                        onClick={() => handleWorkerPermissions(opt.id)}
                        className={
                          active
                            ? "rounded-md border border-line bg-page px-2.5 py-1 font-medium text-fg"
                            : "rounded-md px-2.5 py-1 text-fg-2 transition-colors duration-120 hover:bg-hover"
                        }
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </div>
              {settings.workerPermissions === "fullAccess" && (
                <p className="mt-2.5 rounded-md bg-warning-bg px-2.5 py-1.5 text-[11px] text-warning" role="note">
                  Full access: Claude Code, Antigravity and hub workers run any command on this PC
                  without asking, including outside their worktree. Turn on only for jobs you trust.
                </p>
              )}
              <div className="mt-3 border-t border-line pt-3">
                <div className="flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] text-fg">Ollama context window</div>
                    <div className="text-[11px] text-fg-muted">
                      Optional. Hub workers on Ollama ask for this many tokens, so long runs keep their
                      early messages. Off uses Ollama's default.
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={settings.ollamaContextTokens !== null}
                    label="Set the Ollama context window"
                    onToggle={handleToggleOllamaContext}
                  />
                </div>
                {settings.ollamaContextTokens !== null && (
                  <div className="flex items-center gap-2 pt-2.5">
                    <label htmlFor="ollamaContextInput" className="text-[11px] text-fg-muted">
                      Tokens
                    </label>
                    <input
                      id="ollamaContextInput"
                      type="number"
                      step="1024"
                      min={MIN_OLLAMA_CONTEXT}
                      max={MAX_OLLAMA_CONTEXT}
                      value={contextDraft}
                      onChange={(e) => setContextDraft(e.target.value)}
                      onBlur={commitContextDraft}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") commitContextDraft();
                      }}
                      className="h-8 w-32 rounded-lg border border-line-strong bg-raised px-2.5 text-[13px] tabular-nums text-fg"
                    />
                  </div>
                )}
              </div>
            </div>
          </section>

          <section className="space-y-2.5">
            <div>
              <h2 className="text-[13px] font-medium text-fg">Job limits</h2>
              <p className="mt-0.5 text-[11px] text-fg-muted">
                No cost or token limit is active by default, matching Claude Code and Antigravity.
              </p>
            </div>

            <div className="divide-y divide-line rounded-lg border border-line bg-page">
              <div className="space-y-2.5 p-3.5">
                <div className="flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] text-fg">Per-job API cost limit</div>
                    <div className="text-[11px] text-fg-muted">
                      Optional cap in USD. Warns in the job log at 80% and stops the job when reached. Maps to{" "}
                      <span className="font-mono">--max-budget-usd</span> for Claude Code workers on your API key.
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={costEnabled}
                    label="Enable per-job API cost limit"
                    onToggle={handleToggleCostLimit}
                  />
                </div>
                {costEnabled && (
                  <div className="flex items-center gap-2 pt-1">
                    <label htmlFor="costLimitInput" className="text-[11px] text-fg-muted">
                      Maximum per job (USD)
                    </label>
                    <div className="relative w-32">
                      <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-[12px] text-fg-muted">
                        $
                      </span>
                      <input
                        id="costLimitInput"
                        type="number"
                        step="0.50"
                        min="0.50"
                        value={costDraft}
                        onChange={(e) => setCostDraft(e.target.value)}
                        onBlur={commitCostDraft}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") commitCostDraft();
                        }}
                        className="h-8 w-full rounded-lg border border-line-strong bg-raised pr-2.5 pl-6 text-[13px] tabular-nums text-fg"
                      />
                    </div>
                    <span className="text-[11px] text-fg-muted">
                      {savingSettings ? "Saving…" : "Saved automatically"}
                    </span>
                  </div>
                )}
              </div>

              <div className="space-y-2.5 p-3.5">
                <div className="flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] text-fg">Per-job token limit</div>
                    <div className="text-[11px] text-fg-muted">
                      Optional ceiling on total input plus output tokens for a single job.
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={tokenEnabled}
                    label="Enable per-job token limit"
                    onToggle={handleToggleTokenLimit}
                  />
                </div>
                {tokenEnabled && (
                  <div className="flex items-center gap-2 pt-1">
                    <label htmlFor="tokenLimitInput" className="text-[11px] text-fg-muted">
                      Maximum tokens
                    </label>
                    <input
                      id="tokenLimitInput"
                      type="number"
                      step="50000"
                      min="10000"
                      value={tokenDraft}
                      onChange={(e) => setTokenDraft(e.target.value)}
                      onBlur={commitTokenDraft}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") commitTokenDraft();
                      }}
                      className="h-8 w-40 rounded-lg border border-line-strong bg-raised px-2.5 text-[13px] tabular-nums text-fg"
                    />
                    <span className="text-[11px] text-fg-muted">input + output</span>
                  </div>
                )}
              </div>

              <div className="space-y-2.5 p-3.5">
                <div className="flex items-center justify-between gap-4">
                  <div>
                    <div className="text-[13px] text-fg">Max runtime per worker</div>
                    <div className="text-[11px] text-fg-muted">
                      Optional. A worker still running after this long is stopped.
                    </div>
                  </div>
                  <ToggleSwitch
                    checked={settings.workerMaxMinutes !== null}
                    label="Enable max runtime per worker"
                    onToggle={handleToggleWorkerMinutes}
                  />
                </div>
                {settings.workerMaxMinutes !== null && (
                  <div className="flex items-center gap-2 pt-1">
                    <label htmlFor="workerMinutesInput" className="text-[11px] text-fg-muted">
                      Minutes
                    </label>
                    <input
                      id="workerMinutesInput"
                      type="number"
                      step="1"
                      min="1"
                      max="10080"
                      value={minutesDraft}
                      onChange={(e) => setMinutesDraft(e.target.value)}
                      onBlur={commitMinutesDraft}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") commitMinutesDraft();
                      }}
                      className="h-8 w-28 rounded-lg border border-line-strong bg-raised px-2.5 text-[13px] tabular-nums text-fg"
                    />
                  </div>
                )}
              </div>

              <div className="flex items-center gap-2 bg-sunk px-3.5 py-2.5 text-[11px] text-fg-2">
                <span className="size-[7px] shrink-0 rounded-full bg-success" aria-hidden="true" />
                <span>
                  Idle watchdog is always on: any run with no output for 30 minutes is stopped and its
                  process tree is closed.
                </span>
              </div>
            </div>
          </section>

          <section className="space-y-2.5">
            <div className="flex items-start justify-between gap-4">
              <div>
                <h2 className="text-[13px] font-medium text-fg">Providers</h2>
                <p className="mt-0.5 text-[11px] text-fg-muted">
                  API keys are stored only in Windows Credential Manager. Local endpoints are passed to
                  workers via process env vars, never written to global configs.
                </p>
              </div>
              <button
                type="button"
                onClick={() =>
                  loadProviders("Checked local CLI paths, Credential Manager, and endpoints.")
                }
                className="inline-flex h-7 shrink-0 items-center gap-1.5 rounded-lg border border-line-strong px-2.5 text-[12px] text-fg transition-colors duration-120 hover:bg-hover"
              >
                <IconRefresh size={14} className={checkingProviders ? "animate-spin motion-reduce:animate-none" : ""} aria-hidden="true" />
                Check status
              </button>
            </div>

            <div className="divide-y divide-line rounded-lg border border-line bg-page">
              {orderedProviders.core.map(({ canon, status }) => {
                if (canon === "claude") {
                  return (
                    <div key={canon} className="flex items-start justify-between gap-4 p-3.5">
                      <div className="space-y-1">
                        <div className="flex items-center gap-2">
                          <span className="inline-flex items-center rounded-md bg-claude-bg px-1.5 py-0.5 text-[11px] font-medium text-claude">
                            Claude Code
                          </span>
                          <span className={`inline-flex items-center gap-1.5 text-[12px] ${status.available ? "text-fg-2" : "text-fg-muted"}`}>
                            <span
                              className={`size-[7px] rounded-full ${status.available ? "bg-success" : "bg-fg-muted"}`}
                              aria-hidden="true"
                            />
                            {status.available ? "Installed · Plan login" : "Not installed"}
                          </span>
                        </div>
                        <div className="font-mono text-[11px] text-fg-muted">
                          {status.detail ?? "Install Claude Code CLI to run plan workers"}
                        </div>
                      </div>
                      <span className="shrink-0 text-[11px] text-fg-muted">Uses local CLI login</span>
                    </div>
                  );
                }

                if (canon === "antigravity") {
                  return (
                    <div key={canon} className="flex items-start justify-between gap-4 p-3.5">
                      <div className="space-y-1">
                        <div className="flex items-center gap-2">
                          <span className="inline-flex items-center rounded-md bg-agy-bg px-1.5 py-0.5 text-[11px] font-medium text-agy">
                            Antigravity
                          </span>
                          <span className={`inline-flex items-center gap-1.5 text-[12px] ${status.available ? "text-fg-2" : "text-fg-muted"}`}>
                            <span
                              className={`size-[7px] rounded-full ${status.available ? "bg-success" : "bg-fg-muted"}`}
                              aria-hidden="true"
                            />
                            {status.available ? "Installed · agy CLI" : "Not installed"}
                          </span>
                        </div>
                        <div className="font-mono text-[11px] text-fg-muted">
                          {status.detail ?? "Install Antigravity CLI (agy) to run quota workers"}
                        </div>
                      </div>
                      <span className="shrink-0 text-[11px] text-fg-muted">Uses local CLI login</span>
                    </div>
                  );
                }

                if (canon === "anthropic" || canon === "openai") {
                  const isAnthropic = canon === "anthropic";
                  const label = isAnthropic ? "Anthropic API" : "OpenAI API";
                  const chipClass = isAnthropic
                    ? "bg-claude-bg text-claude"
                    : "bg-codex-bg text-codex";
                  const targetName = isAnthropic ? "CentralHub:anthropic" : "CentralHub:openai";
                  const placeholder = isAnthropic ? "sk-ant-..." : "sk-...";
                  const isOpen = openKeyForm === canon;

                  return (
                    <div key={canon} className="space-y-2.5 p-3.5">
                      <div className="flex items-start justify-between gap-4">
                        <div className="space-y-1">
                          <div className="flex items-center gap-2">
                            <span
                              className={`inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium ${chipClass}`}
                            >
                              {label} <span className="font-mono">$</span>
                            </span>
                            <span
                              className={`inline-flex items-center gap-1.5 text-[12px] ${
                                status.configured ? "text-fg-2" : "text-fg-muted"
                              }`}
                            >
                              <span
                                className={`size-[7px] rounded-full ${
                                  status.configured ? "bg-success" : "bg-fg-muted"
                                }`}
                                aria-hidden="true"
                              />
                              {status.configured ? (
                                <>
                                  Key saved{" "}
                                  {status.maskedKey && (
                                    <span>
                                      (<span className="font-mono text-[11px]">{status.maskedKey}</span>)
                                    </span>
                                  )}
                                </>
                              ) : (
                                "Not configured"
                              )}
                            </span>
                          </div>
                          <div className="text-[11px] text-fg-muted">
                            Windows Credential Manager target:{" "}
                            <span className="font-mono">{targetName}</span>
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-1.5">
                          <button
                            type="button"
                            onClick={() => setOpenKeyForm(isOpen ? null : canon)}
                            className="h-7 rounded-lg border border-line-strong px-2.5 text-[12px] text-fg transition-colors duration-120 hover:bg-hover"
                          >
                            {status.configured ? "Update key" : "Add key"}
                          </button>
                          {status.configured && (
                            <button
                              type="button"
                              disabled={savingKeyFor === canon}
                              onClick={() => handleRemoveKey(canon, `${label} key`)}
                              className="h-7 rounded-lg px-2 text-[12px] text-danger transition-colors duration-120 hover:bg-hover disabled:opacity-50"
                            >
                              Remove
                            </button>
                          )}
                        </div>
                      </div>
                      {isOpen && (
                        <CredentialForm
                          placeholder={placeholder}
                          saveLabel="Save key"
                          saving={savingKeyFor === canon}
                          onSave={(raw) => handleSaveKey(canon, `${label} key`, raw)}
                          onCancel={() => setOpenKeyForm(null)}
                        />
                      )}
                    </div>
                  );
                }

                if (canon === "ollama") {
                  return (
                    <div key={canon} className="flex items-start justify-between gap-4 p-3.5">
                      <div className="space-y-1">
                        <div className="flex items-center gap-2">
                          <span className="inline-flex items-center rounded-md bg-ollama-bg px-1.5 py-0.5 text-[11px] font-medium text-ollama">
                            Ollama
                          </span>
                          <span className={`inline-flex items-center gap-1.5 text-[12px] ${status.available ? "text-fg-2" : "text-fg-muted"}`}>
                            <span
                              className={`size-[7px] rounded-full ${status.available ? "bg-success" : "bg-fg-muted"}`}
                              aria-hidden="true"
                            />
                            {status.available ? "Running" : "Server stopped"}
                          </span>
                        </div>
                        <div className="text-[11px] text-fg-muted">
                          Endpoint:{" "}
                          <span className="font-mono text-fg-2">
                            {status.detail ?? "http://127.0.0.1:11434"}
                          </span>
                          {status.models.length > 0 && (
                            <>
                              {" "}
                              · Models:{" "}
                              <span className="font-mono">{status.models.join(", ")}</span>
                            </>
                          )}
                        </div>
                      </div>
                      <span className="shrink-0 text-[11px] text-fg-muted">Local · Harness A or B</span>
                    </div>
                  );
                }

                if (canon === "strata") {
                  return (
                    <div key={canon} className="flex items-start justify-between gap-4 p-3.5">
                      <div className="space-y-1">
                        <div className="flex items-center gap-2">
                          <span className="inline-flex items-center rounded-md bg-strata-bg px-1.5 py-0.5 text-[11px] font-medium text-strata">
                            Strata
                          </span>
                          <span className={`inline-flex items-center gap-1.5 text-[12px] ${status.available ? "text-fg-2" : "text-fg-muted"}`}>
                            <span
                              className={`size-[7px] rounded-full ${status.available ? "bg-success" : "bg-fg-muted"}`}
                              aria-hidden="true"
                            />
                            {status.available ? "Running" : "Server stopped"}
                          </span>
                        </div>
                        <div className="text-[11px] text-fg-muted">
                          Endpoint:{" "}
                          <span className="font-mono text-fg-2">
                            {status.detail ?? "http://127.0.0.1:8080"}
                          </span>{" "}
                          · Reads <span className="font-mono">strata connect claude-code --output json</span>{" "}
                          (read-only)
                          {status.models.length > 0 && (
                            <>
                              {" "}
                              · Models: <span className="font-mono">{status.models.join(", ")}</span>
                            </>
                          )}
                        </div>
                      </div>
                      <button
                        type="button"
                        onClick={handleProbeStrata}
                        className="h-7 shrink-0 rounded-lg border border-line-strong px-2.5 text-[12px] text-fg transition-colors duration-120 hover:bg-hover"
                      >
                        Probe Strata
                      </button>
                    </div>
                  );
                }

                if (canon === "freellm") {
                  const isOpen = openKeyForm === "freellm";
                  return (
                    <div key={canon} className="space-y-2.5 p-3.5">
                      <div className="flex items-start justify-between gap-4">
                        <div className="space-y-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="inline-flex items-center rounded-md bg-freellm-bg px-1.5 py-0.5 text-[11px] font-medium text-freellm">
                              FreeLLMAPI
                            </span>
                            <span
                              className={`inline-flex items-center gap-1.5 text-[12px] ${
                                status.available ? "text-fg-2" : "text-fg-muted"
                              }`}
                            >
                              <span
                                className={`size-[7px] rounded-full ${
                                  status.available ? "bg-success" : "bg-fg-muted"
                                }`}
                                aria-hidden="true"
                              />
                              {status.available ? "Running · Free cloud gateway" : "Gateway stopped"}
                              {status.configured && status.maskedKey && (
                                <span className="text-fg-muted">
                                  · Token (<span className="font-mono text-[11px]">{status.maskedKey}</span>)
                                </span>
                              )}
                            </span>
                          </div>
                          <div className="text-[11px] text-fg-muted">
                            Endpoint:{" "}
                            <span className="font-mono text-fg-2">
                              {status.detail ?? "http://127.0.0.1:31415"}
                            </span>
                            {status.models.length > 0 && (
                              <>
                                {" "}
                                · Models: <span className="font-mono">{status.models.join(", ")}</span>
                              </>
                            )}
                          </div>
                          <div className="inline-block rounded-md bg-warning-bg px-2 py-0.5 text-[11px] text-warning">
                            Non-private text leaves this PC via the free cloud gateway. Do not use for private
                            code or secrets. Optional token stored in{" "}
                            <span className="font-mono">CentralHub:freellm</span>.
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-1.5">
                          <button
                            type="button"
                            onClick={() => setOpenKeyForm(isOpen ? null : "freellm")}
                            className="h-7 rounded-lg border border-line-strong px-2.5 text-[12px] text-fg transition-colors duration-120 hover:bg-hover"
                          >
                            {status.configured ? "Update token" : "Add token"}
                          </button>
                          {status.configured && (
                            <button
                              type="button"
                              disabled={savingKeyFor === "freellm"}
                              onClick={() => handleRemoveKey("freellm", "FreeLLMAPI token")}
                              className="h-7 rounded-lg px-2 text-[12px] text-danger transition-colors duration-120 hover:bg-hover disabled:opacity-50"
                            >
                              Remove
                            </button>
                          )}
                        </div>
                      </div>
                      {isOpen && (
                        <CredentialForm
                          placeholder="Optional gateway bearer token"
                          saveLabel="Save token"
                          saving={savingKeyFor === "freellm"}
                          onSave={(raw) => handleSaveKey("freellm", "FreeLLMAPI token", raw)}
                          onCancel={() => setOpenKeyForm(null)}
                        />
                      )}
                    </div>
                  );
                }

                // Codex CLI
                return (
                  <div
                    key={canon}
                    className={`flex items-start justify-between gap-4 p-3.5 ${
                      status.available ? "" : "opacity-70"
                    }`}
                  >
                    <div className="space-y-1">
                      <div className="flex items-center gap-2">
                        <span className="inline-flex items-center rounded-md bg-codex-bg px-1.5 py-0.5 text-[11px] font-medium text-codex">
                          Codex CLI
                        </span>
                        <span
                          className={`inline-flex items-center gap-1.5 text-[12px] ${
                            status.available ? "text-fg-2" : "text-fg-muted"
                          }`}
                        >
                          <span
                            className={`size-[7px] rounded-full ${
                              status.available ? "bg-success" : "bg-fg-muted"
                            }`}
                            aria-hidden="true"
                          />
                          {status.available ? "Installed" : "Not installed"}
                        </span>
                      </div>
                      <div className="text-[11px] text-fg-muted">
                        {status.detail ? (
                          <span className="font-mono">{status.detail}</span>
                        ) : (
                          <>
                            Optional provider. Install Codex CLI to run{" "}
                            <span className="font-mono">codex exec --json</span> workers.
                          </>
                        )}
                      </div>
                    </div>
                    <span className="shrink-0 text-[11px] text-fg-muted">Optional</span>
                  </div>
                );
              })}

              {orderedProviders.extras.map((extra) => (
                <div key={extra.id} className="flex items-start justify-between gap-4 p-3.5">
                  <div className="space-y-1">
                    <div className="flex items-center gap-2">
                      <span className="inline-flex items-center rounded-md bg-codex-bg px-1.5 py-0.5 text-[11px] font-medium text-codex">
                        {extra.label}
                      </span>
                      <span
                        className={`inline-flex items-center gap-1.5 text-[12px] ${
                          extra.available ? "text-fg-2" : "text-fg-muted"
                        }`}
                      >
                        <span
                          className={`size-[7px] rounded-full ${
                            extra.available ? "bg-success" : "bg-fg-muted"
                          }`}
                          aria-hidden="true"
                        />
                        {extra.available ? "Available" : "Unavailable"}
                      </span>
                    </div>
                    {extra.detail && (
                      <div className="font-mono text-[11px] text-fg-muted">{extra.detail}</div>
                    )}
                  </div>
                  <span className="shrink-0 text-[11px] text-fg-muted">{extra.kind}</span>
                </div>
              ))}
            </div>
          </section>
        </div>
      </div>

      {toast && (
        <div
          role="status"
          aria-live="polite"
          className="fixed right-4 bottom-4 z-40 flex items-center gap-2 rounded-lg border border-line-strong bg-raised px-3 py-2 text-[12px] text-fg shadow-[0_8px_24px_rgb(0_0_0_/_.12)]"
        >
          <span className="size-[7px] rounded-full bg-success" aria-hidden="true" />
          <span>{toast}</span>
        </div>
      )}
    </main>
  );
}
