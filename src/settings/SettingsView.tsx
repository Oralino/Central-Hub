// Settings (T-016), shown as a pop-up card like Claude's (T-027): a section list on the left,
// one section at a time on the right. App.tsx mounts it only while open, so each opening
// reads fresh settings; it closes with Esc, the X or a click outside. Sections: appearance
// theme override, build-job workers, optional per-job cost/token limits, and provider
// status / Windows Credential Manager key management.
// Raw API keys are read directly from an uncontrolled input ref, sent to Rust, and cleared
// immediately — never stored in React state, localStorage, or logs.
import { useLatestRequest } from "../components/useLatestRequest";
import { Fragment, type FormEvent, useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type {
  AppSettings,
  HandoffWriter,
  ProviderStatus,
  SwitchCarrySetting,
  ThemePreference,
  WorkerPermissions,
} from "./api";
import { DEFAULT_RULES, DEFAULT_SUBAGENTS, DEFAULT_TEXT, errorText } from "./api";
import { api } from "./client";
import {
  Badge,
  Button,
  Callout,
  Icon,
  Markdown,
  Menu,
  MenuButton,
  MenuItem,
  MenuNote,
  Meter,
  NavItem,
  ProviderChip,
  SectionHeader,
  Segmented,
  Spinner,
  StatusDot,
  Switch,
  Toggle,
  inputClass,
  useToast,
  type IconName,
} from "../ui";
import { useFocusTrap } from "../ui/useFocusTrap";
import { formatAge } from "../lib/time";
import { formatBytes } from "../updater/api";
import type { UpdaterController } from "../updater/useUpdater";
import { CustomThemes, addTheme, newThemeId, type SettingsUpdate } from "./CustomThemes";
import { TextSettingsPage } from "./TextSettings";
import { WorktreeFolderCard } from "./WorktreeFolderCard";
import { GithubAccountsCard } from "./GithubAccountsCard";
import { CentralApiSection } from "./CentralApiSection";
import { RoutingRules } from "./RoutingRules";
import { pickProgram, ToolsSection } from "./ToolsSection";
import { RulesSettingsPage } from "./RulesSettings";
import { PhonesSettings } from "../phones/PhonesSettings";

export type SettingsSection =
  "general" | "appearance" | "rules" | "workers" | "limits" | "switching" | "providers" | "tools" | "phones";

const SECTIONS: { id: SettingsSection; label: string; icon: IconName }[] = [
  { id: "general", label: "General", icon: "settings" },
  { id: "appearance", label: "Appearance", icon: "eye" },
  { id: "rules", label: "Rules", icon: "list" },
  { id: "workers", label: "Build-job workers", icon: "tool" },
  { id: "limits", label: "Job limits", icon: "gauge" },
  { id: "switching", label: "Model switching", icon: "branch" },
  { id: "providers", label: "Providers", icon: "plug" },
  { id: "tools", label: "Tools", icon: "download" },
  { id: "phones", label: "Phones", icon: "phone" },
];

/** The pages under Appearance (T-089). */
type AppearancePage = "themes" | "text";
const APPEARANCE_PAGES: { id: AppearancePage; label: string }[] = [
  { id: "themes", label: "Themes" },
  { id: "text", label: "Text" },
];

/** Controls other screens can open Settings on. */
export type SettingsFocus = "approvalTimeout";

/** Element id of each focus target's wrapper; its pressed or first button takes the focus. */
const FOCUS_IDS: Record<SettingsFocus, string> = { approvalTimeout: "settings-approval-timeout" };

export interface SettingsViewProps {
  /** Called with the new settings whenever the theme choice or a custom theme changes. */
  onAppearanceChange?: (settings: AppSettings) => void;
  onClose: () => void;
  /** The section shown first, e.g. "limits" when opened from Jobs. */
  initialSection?: SettingsSection;
  /** A control to scroll to and focus once the section shows, e.g. the chat's "Change timeout" (T-065). */
  initialFocus?: SettingsFocus;
  /** Sections left out: the phone can't manage phones (T-189). */
  hidden?: SettingsSection[];
  /** Live auto-updater controller for the Updates card in General (T-054). */
  updater?: UpdaterController;
}

/** The toasts Settings turns on or off (T-090); keys match `NotificationSettings`. */
const NOTIFICATION_ROWS: { key: keyof AppSettings["notifications"]; label: string; hint: string }[] = [
  { key: "blocked", label: "Blocked", hint: "A job or chat needs you, or waits for an approval." },
  { key: "finished", label: "Finished", hint: "A build job finished." },
  { key: "failed", label: "Failed", hint: "A build job failed." },
  { key: "prReady", label: "PR ready to merge", hint: "Every check of a pull request passed." },
];

const DEFAULT_COST_LIMIT_USD = 5.0;
const DEFAULT_TOKEN_LIMIT = 500_000;
const DEFAULT_WORKER_MINUTES = 60;
const DEFAULT_QUOTA_WARN_PCT = 5;
const SWITCH_CARRY_OPTIONS: { value: SwitchCarrySetting; label: string }[] = [
  { value: "handoff", label: "Handoff" },
  { value: "full", label: "Full history" },
];
const HANDOFF_WRITER_OPTIONS: { value: HandoffWriter; label: string }[] = [
  { value: "local", label: "Local model (Ollama), else Haiku" },
  { value: "haiku", label: "Haiku" },
  { value: "chatModel", label: "The chat's own model" },
];
// Ollama context window bounds; match MIN/MAX_OLLAMA_CONTEXT in store/model.rs.
const DEFAULT_OLLAMA_CONTEXT = 32_768;
const MIN_OLLAMA_CONTEXT = 2_048;
const MAX_OLLAMA_CONTEXT = 1_048_576;
const WORKER_OPTIONS: { value: WorkerPermissions; label: string }[] = [
  { value: "ask", label: "Ask every time" },
  { value: "acceptEdits", label: "File edits" },
  { value: "fullAccess", label: "Full access" },
];

/** How long an "Ask every time" request waits before it is denied (T-065); "never" is null. */
const APPROVAL_TIMEOUT_OPTIONS: { value: string; label: string }[] = [
  { value: "2", label: "2 min" },
  { value: "10", label: "10 min" },
  { value: "30", label: "30 min" },
  { value: "never", label: "Never auto-deny" },
];

const THEME_OPTIONS: { value: ThemePreference; label: string }[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
  { value: "warm", label: "Warm dark" },
  { value: "charcoal", label: "Charcoal" },
  { value: "custom", label: "Custom" },
];

type CanonicalProviderId =
  "claude" | "antigravity" | "anthropic" | "openai" | "xai" | "ollama" | "strata" | "codex" | "grok";
type KeyProviderId = "anthropic" | "openai" | "xai";

const PROVIDER_ORDER: CanonicalProviderId[] = [
  "claude",
  "antigravity",
  "anthropic",
  "openai",
  "xai",
  "ollama",
  "strata",
  "codex",
  "grok",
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
    case "xai":
    case "grokapi":
      return "xai";
    case "grok":
    case "grokcli":
      return "grok";
    case "ollama":
      return "ollama";
    case "strata":
      return "strata";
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
    case "xai":
      return {
        id: "xai",
        label: "Grok API",
        kind: "api",
        available: false,
        configured: false,
        maskedKey: null,
        detail: null,
        models: [],
      };
    case "grok":
      return {
        id: "grok",
        label: "Grok",
        kind: "cli",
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

/** The rows that take an API key: each saved as `CentralHub:<id>` in Windows Credential Manager. */
const KEY_ROWS = {
  anthropic: { label: "Anthropic API", mark: "anthropicApi", placeholder: "sk-ant-..." },
  openai: { label: "OpenAI API", mark: "openAi", placeholder: "sk-..." },
  xai: { label: "Grok API", mark: "grokApi", placeholder: "xai-..." },
} as const;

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
    <form onSubmit={handleSubmit} className="space-y-2 rounded-lg border border-line bg-surface-card p-2.5">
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
          className="h-8 flex-1 rounded-lg border border-line-strong bg-surface-overlay px-2.5 font-mono text-[12px] text-text placeholder:text-text-muted"
        />
        <Button variant="primary" size="sm" type="submit" disabled={saving}>
          {saving ? "Saving…" : saveLabel}
        </Button>
        <Button size="sm" onClick={handleCancel}>
          Cancel
        </Button>
      </div>
      {formError && (
        <div id="credential-form-error" role="alert" className="text-[11px] text-danger">
          {formError}
        </div>
      )}
      <div className="text-[11px] text-text-muted">
        Stored encrypted in Windows Credential Manager. Never written to disk, logs, or UI state.
      </div>
    </form>
  );
}

export default function SettingsView({
  onAppearanceChange,
  onClose,
  initialSection = "general",
  initialFocus,
  updater,
  hidden,
}: SettingsViewProps) {
  const [section, setSection] = useState<SettingsSection>(initialSection);
  const [appearancePage, setAppearancePage] = useState<AppearancePage>("themes");
  const panelRef = useRef<HTMLDivElement>(null);
  // On the phone the sections are one row: bring the chosen one into view (T-189).
  useEffect(() => {
    panelRef.current
      ?.querySelector('nav [aria-current="page"]')
      ?.scrollIntoView({ block: "nearest", inline: "center" });
  }, [section]);
  const titleId = useId();
  useFocusTrap(true, panelRef, onClose);
  // After the focus trap has moved focus into the panel: show and focus the requested control.
  useEffect(() => {
    if (!initialFocus) return;
    const target = document.getElementById(FOCUS_IDS[initialFocus]);
    target?.scrollIntoView({ block: "center" });
    target?.querySelector<HTMLElement>('button[aria-pressed="true"], button')?.focus();
  }, [initialFocus]);
  const [settings, setSettings] = useState<AppSettings>({
    theme: "dark",
    costLimitUsd: null,
    tokenLimit: null,
    workerPermissions: "acceptEdits",
    workerMaxMinutes: null,
    ollamaContextTokens: null,
    strataIdleMinutes: 15,
    customThemes: [],
    activeCustomTheme: null,
    switchCarry: "handoff",
    handoffWriter: "local",
    handoffLocalModel: null,
    quotaWarnPct: DEFAULT_QUOTA_WARN_PCT,
    closeToTray: true,
    autoCheckUpdates: true,
    autoUpdateTools: true,
    approvalTimeoutMinutes: 10,
    text: DEFAULT_TEXT,
    promptSuggestions: true,
    suggestExtensions: true,
    communityInChats: false,
    notifications: { blocked: true, finished: true, failed: true, prReady: true },
    githubAccounts: {},
    routing: { rules: [], defaultAgent: null },
    defaultRosterId: null,
    subagents: DEFAULT_SUBAGENTS,
    rules: DEFAULT_RULES,
  });
  // The newest settings (also while a save is running), the last saved ones, and a chain that
  // runs saves one at a time, so no edit is built from, or overwritten by, an older state.
  const latestRef = useRef(settings);
  const savedRef = useRef<AppSettings | null>(null);
  const saveQueueRef = useRef<Promise<unknown>>(Promise.resolve());
  const pendingSavesRef = useRef(0);
  const onAppearanceRef = useRef(onAppearanceChange);
  onAppearanceRef.current = onAppearanceChange;
  const [editingThemeId, setEditingThemeId] = useState<string | null>(null);
  const showSettings = useCallback((next: AppSettings) => {
    latestRef.current = next;
    setSettings(next);
  }, []);
  const [minutesDraft, setMinutesDraft] = useState(String(DEFAULT_WORKER_MINUTES));
  const [contextDraft, setContextDraft] = useState(String(DEFAULT_OLLAMA_CONTEXT));
  const [costDraft, setCostDraft] = useState(DEFAULT_COST_LIMIT_USD.toFixed(2));
  const [tokenDraft, setTokenDraft] = useState(String(DEFAULT_TOKEN_LIMIT));
  const [quotaWarnDraft, setQuotaWarnDraft] = useState(String(DEFAULT_QUOTA_WARN_PCT));
  const [savingSettings, setSavingSettings] = useState(false);

  const [providers, setProviders] = useState<ProviderStatus[]>([]);
  const [checkingProviders, setCheckingProviders] = useState(false);
  // "grok" is the xAI key form opened from the Grok CLI row; it saves the same key as "xai".
  const [openKeyForm, setOpenKeyForm] = useState<KeyProviderId | "grok" | null>(null);
  const [signingIn, setSigningIn] = useState(false);
  const [savingKeyFor, setSavingKeyFor] = useState<string | null>(null);

  const [error, setError] = useState<string | null>(null);
  const toast = useToast();
  const notify = useCallback(
    (message: string, tone: "success" | "info" = "success") => toast.show({ tone, message }),
    [toast],
  );

  // Only the newest load of each kind may update the view, and none after unmount.
  const beginSettingsLoad = useLatestRequest();
  const beginProvidersLoad = useLatestRequest();

  const loadSettings = useCallback(async () => {
    const current = beginSettingsLoad();
    try {
      const loaded = await api.getSettings();
      if (!current()) return;
      const normalized = { ...loaded, communityInChats: loaded.communityInChats ?? false };
      savedRef.current = normalized;
      showSettings(normalized);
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
      if (loaded.quotaWarnPct !== null) {
        setQuotaWarnDraft(String(loaded.quotaWarnPct));
      }
    } catch (e) {
      if (current()) setError(errorText(e));
    }
  }, [beginSettingsLoad, showSettings]);

  const loadProviders = useCallback(
    async (successMessage?: string) => {
      const current = beginProvidersLoad();
      setCheckingProviders(true);
      setError(null);
      try {
        const next = await api.providerStatuses();
        if (!current()) return null;
        setProviders(next);
        if (successMessage) notify(successMessage);
        return next;
      } catch (e) {
        if (current()) setError(errorText(e));
        return null;
      } finally {
        if (current()) setCheckingProviders(false);
      }
    },
    [beginProvidersLoad, notify],
  );

  useEffect(() => {
    loadSettings();
    loadProviders();
  }, [loadSettings, loadProviders]);

  const persistSettings = useCallback(
    (next: AppSettings, successMessage?: string): Promise<boolean> => {
      showSettings(next);
      pendingSavesRef.current += 1;
      setSavingSettings(true);
      setError(null);
      const job = saveQueueRef.current.then(async () => {
        try {
          const saved = await api.saveSettings(next);
          savedRef.current = saved;
          if (pendingSavesRef.current === 1) showSettings(saved);
          if (successMessage) notify(successMessage);
          return true;
        } catch (e) {
          setError(errorText(e));
          // Show the last saved settings again instead of an unsaved state.
          const back = savedRef.current;
          if (back) {
            showSettings(back);
            onAppearanceRef.current?.(back);
          }
          return false;
        } finally {
          pendingSavesRef.current -= 1;
          if (pendingSavesRef.current === 0) setSavingSettings(false);
        }
      });
      saveQueueRef.current = job;
      return job;
    },
    [notify, showSettings],
  );

  // Applies a theme or custom-theme change on screen, then saves it. The change is built from
  // the latest settings, not from this render's. Resolves true when saved.
  function commitAppearance(update: SettingsUpdate): Promise<boolean> {
    const next = update(latestRef.current);
    onAppearanceChange?.(next);
    return persistSettings(next);
  }

  function liveAppearance(update: SettingsUpdate) {
    const next = update(latestRef.current);
    showSettings(next);
    onAppearanceChange?.(next);
  }

  function createCustomTheme() {
    const id = newThemeId();
    void commitAppearance((cur) => addTheme(cur, id));
    setEditingThemeId(id);
  }

  function handleThemeSelect(theme: ThemePreference) {
    if (theme === "custom") {
      // Back to the theme in use, or the first saved one; with none, make the first.
      const cur = latestRef.current;
      const id = cur.activeCustomTheme ?? cur.customThemes[0]?.id ?? null;
      if (id) void commitAppearance((c) => ({ ...c, theme, activeCustomTheme: id }));
      else createCustomTheme();
      return;
    }
    void commitAppearance((c) => ({ ...c, theme }));
  }

  function handleWorkerPermissions(workerPermissions: WorkerPermissions) {
    if (workerPermissions === settings.workerPermissions) return;
    persistSettings(
      { ...settings, workerPermissions },
      workerPermissions === "fullAccess"
        ? "Workers can now run any command without asking."
        : workerPermissions === "ask"
          ? "Claude Code workers now ask you before each edit and command."
          : "Workers are limited to file edits.",
    );
  }

  function handleApprovalTimeout(value: string) {
    const minutes = value === "never" ? null : Number(value);
    if (minutes === settings.approvalTimeoutMinutes) return;
    persistSettings(
      { ...settings, approvalTimeoutMinutes: minutes },
      minutes === null
        ? "Approval requests now wait until you answer."
        : `Unanswered approval requests are denied after ${minutes} minutes.`,
    );
  }

  function handleToggleCostLimit() {
    if (settings.costLimitUsd !== null) {
      persistSettings({ ...settings, costLimitUsd: null }, "API cost limit turned off.");
      return;
    }
    const parsed = Number.parseFloat(costDraft);
    const nextVal = Number.isFinite(parsed) && parsed >= 0.5 ? parsed : DEFAULT_COST_LIMIT_USD;
    setCostDraft(nextVal.toFixed(2));
    persistSettings(
      { ...settings, costLimitUsd: nextVal },
      `API cost limit set to $${nextVal.toFixed(2)} per job and per chat.`,
    );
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
    return Number.isFinite(n) && n >= MIN_OLLAMA_CONTEXT && n <= MAX_OLLAMA_CONTEXT ? n : DEFAULT_OLLAMA_CONTEXT;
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

  function parseQuotaWarnPct(raw: string): number {
    const n = Number.parseInt(raw, 10);
    return Number.isFinite(n) && n >= 1 && n <= 99 ? n : DEFAULT_QUOTA_WARN_PCT;
  }

  function handleToggleQuotaWarn() {
    if (settings.quotaWarnPct !== null) {
      persistSettings({ ...settings, quotaWarnPct: null }, "Low-quota warning turned off.");
      return;
    }
    const next = parseQuotaWarnPct(quotaWarnDraft);
    setQuotaWarnDraft(String(next));
    persistSettings({ ...settings, quotaWarnPct: next }, `Low-quota warning set to ${next}% left.`);
  }

  function commitQuotaWarnDraft() {
    if (settings.quotaWarnPct === null) return;
    const next = parseQuotaWarnPct(quotaWarnDraft);
    setQuotaWarnDraft(String(next));
    if (next !== settings.quotaWarnPct) {
      persistSettings({ ...settings, quotaWarnPct: next });
    }
  }

  /** The Grok row's Sign in: the core opens the browser; the statuses are read again after. */
  async function handleGrokSignIn() {
    setSigningIn(true);
    setError(null);
    try {
      await api.signInGrok();
      await loadProviders("Signed in to Grok.");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSigningIn(false);
    }
  }

  async function handleLocateGrok() {
    setError(null);
    try {
      const path = await pickProgram();
      if (!path) return;
      await api.toolSetPath("grok", path);
      await loadProviders("Tool path saved.");
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function handleSaveKey(providerId: KeyProviderId, label: string, rawKey: string) {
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
      notify(`${label} saved to Windows Credential Manager.`);
      // A saved xAI key also changes what the Grok CLI row says.
      if (providerId === "xai") void loadProviders();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSavingKeyFor(null);
    }
  }

  async function handleRemoveKey(providerId: KeyProviderId, label: string) {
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
      notify(`${label} removed from Windows Credential Manager.`);
      if (providerId === "xai") void loadProviders();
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
      notify(`Strata responded on ${strata.detail ?? "http://127.0.0.1:8080"}.`);
    } else {
      notify("Strata server is currently stopped.", "info");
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
        // Central API has its own section above (T-205).
        if (p.id !== "freellm") extras.push(p);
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

  return createPortal(
    <div
      className="fixed inset-0 z-40 flex items-center justify-center bg-bg/70 p-6 max-sm:p-0"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={panelRef}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="grid h-[min(680px,90vh)] w-[min(920px,100%)] grid-cols-[200px_minmax(0,1fr)] overflow-hidden rounded-2xl border border-line-strong bg-surface-overlay shadow-overlay outline-none max-sm:h-full max-sm:grid-cols-1 max-sm:grid-rows-[auto_minmax(0,1fr)] max-sm:rounded-none max-sm:border-0"
      >
        <nav
          // On the phone (T-189) the sections are a row to swipe, above the page.
          className="flex min-h-0 flex-col gap-px border-r border-line bg-surface-sunk px-2.5 py-4 max-sm:flex-row max-sm:items-center max-sm:overflow-x-auto max-sm:border-r-0 max-sm:border-b max-sm:py-2 max-sm:pr-14 max-sm:*:shrink-0"
          aria-label="Settings sections"
        >
          <h2 id={titleId} className="px-2 pb-3 text-[16px] font-medium text-text max-sm:pb-0">
            Settings
          </h2>
          {(hidden ? SECTIONS.filter((sec) => !hidden.includes(sec.id)) : SECTIONS).map((sec) => (
            <Fragment key={sec.id}>
              <NavItem
                icon={sec.icon}
                label={sec.label}
                current={section === sec.id && sec.id !== "appearance"}
                badge={
                  sec.id === "appearance" ? (
                    <Icon name={section === "appearance" ? "chev-d" : "chev-r"} size={12} className="text-text-muted" />
                  ) : undefined
                }
                onClick={() => setSection(sec.id)}
              />
              {sec.id === "appearance" &&
                section === "appearance" &&
                APPEARANCE_PAGES.map((pg) => (
                  <div key={pg.id} className="pl-6 max-sm:pl-0">
                    <NavItem
                      label={pg.label}
                      current={appearancePage === pg.id}
                      onClick={() => setAppearancePage(pg.id)}
                    />
                  </div>
                ))}
            </Fragment>
          ))}
          <span className="mt-auto px-2 font-mono text-[11px] leading-relaxed text-text-muted max-sm:hidden">
            settings.json, Windows Credential Manager
          </span>
        </nav>
        <div className="relative flex min-h-0 flex-col">
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="x"
            aria-label="Close settings"
            title="Close (Esc)"
            onClick={onClose}
            className="absolute top-3 right-3 z-10 max-sm:-top-12 max-sm:right-2 max-sm:bg-surface-sunk"
          />
          <div className="min-h-0 flex-1 overflow-y-auto px-6 pt-5 pb-6 max-sm:px-4">
            <div className="max-w-[640px] space-y-6 pr-8 max-sm:pr-0">
              {error && <Callout tone="warning">{error}</Callout>}

              {section === "general" && (
                <section className="space-y-2.5">
                  <SectionHeader title="General" />
                  <div className="flex items-center justify-between gap-4 rounded-lg border border-line bg-surface-card p-3.5">
                    <div>
                      <div className="text-[13px] text-text">Close to system tray</div>
                      <div className="text-[11px] text-text-muted">
                        When you click X, hide Central to the Windows system tray instead of quitting. Click the tray
                        icon to reopen, or right-click it to quit.
                      </div>
                    </div>
                    <div className="flex shrink-0 items-center gap-2">
                      <span className={`text-[12px] ${settings.closeToTray ? "text-success" : "text-text-muted"}`}>
                        {settings.closeToTray ? "On" : "Off"}
                      </span>
                      <Toggle
                        status
                        checked={settings.closeToTray}
                        aria-label="Close to system tray"
                        onChange={(next) =>
                          persistSettings(
                            { ...latestRef.current, closeToTray: next },
                            next ? "Closing the window hides to the system tray" : "Closing the window quits Central",
                          )
                        }
                      />
                    </div>
                  </div>

                  <div className="flex items-center justify-between gap-4 rounded-lg border border-line bg-surface-card p-3.5">
                    <div>
                      <div className="text-[13px] text-text">Suggest my next message</div>
                      <div className="text-[11px] text-text-muted">
                        Each chat's own model ends its reply with a likely next message, which the empty message box
                        shows in faint text. Press Tab to use it. It is never sent by itself. No extra model call.
                      </div>
                    </div>
                    <div className="flex shrink-0 items-center gap-2">
                      <span
                        className={`text-[12px] ${settings.promptSuggestions ? "text-success" : "text-text-muted"}`}
                      >
                        {settings.promptSuggestions ? "On" : "Off"}
                      </span>
                      <Toggle
                        status
                        checked={settings.promptSuggestions}
                        aria-label="Suggest my next message"
                        onChange={(next) => persistSettings({ ...latestRef.current, promptSuggestions: next })}
                      />
                    </div>
                  </div>

                  <div className="space-y-3 rounded-lg border border-line bg-surface-card p-3.5">
                    <div className="flex items-center justify-between gap-4">
                      <div>
                        <div className="text-[13px] text-text">Let agents suggest extensions</div>
                        <div className="text-[11px] text-text-muted">
                          They can search a catalogue on this PC. Adding always needs you.
                        </div>
                      </div>
                      <div className="flex shrink-0 items-center gap-2">
                        <span
                          className={`text-[12px] ${settings.suggestExtensions ? "text-success" : "text-text-muted"}`}
                        >
                          {settings.suggestExtensions ? "On" : "Off"}
                        </span>
                        <Toggle
                          status
                          checked={settings.suggestExtensions}
                          aria-label="Let agents suggest extensions"
                          onChange={(next) => persistSettings({ ...latestRef.current, suggestExtensions: next })}
                        />
                      </div>
                    </div>
                    <div className="border-t border-line pt-3">
                      <Switch
                        checked={settings.communityInChats}
                        disabled={!settings.suggestExtensions}
                        label="Include community results in chats"
                        hint="Sends the search words to the open MCP Registry. Not reviewed."
                        onChange={(next) => persistSettings({ ...latestRef.current, communityInChats: next })}
                      />
                    </div>
                  </div>

                  <div className="space-y-3 rounded-lg border border-line bg-surface-card p-3.5">
                    <div>
                      <div className="text-[13px] text-text">Notifications</div>
                      <div className="text-[11px] text-text-muted">
                        Windows notifications show only while Central is not the window you are looking at.
                      </div>
                    </div>
                    {NOTIFICATION_ROWS.map((row) => (
                      <Switch
                        key={row.key}
                        checked={settings.notifications[row.key]}
                        label={row.label}
                        hint={row.hint}
                        onChange={(next) =>
                          persistSettings(
                            {
                              ...latestRef.current,
                              notifications: { ...latestRef.current.notifications, [row.key]: next },
                            },
                            next ? `${row.label} notifications turned on.` : `${row.label} notifications turned off.`,
                          )
                        }
                      />
                    ))}
                  </div>

                  <GithubAccountsCard
                    accounts={settings.githubAccounts}
                    onChange={(next, message) =>
                      persistSettings({ ...latestRef.current, githubAccounts: next }, message)
                    }
                  />

                  {updater && (
                    <div className="space-y-3 rounded-lg border border-line bg-surface-card p-3.5">
                      <div className="flex items-center justify-between gap-4">
                        <div>
                          <div className="text-[13px] text-text">Automatic updates</div>
                          <div className="text-[11px] text-text-muted">
                            Check GitHub Releases on startup and every 4 hours, and download verified updates in the
                            background.
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-2">
                          <span
                            className={`text-[12px] ${settings.autoCheckUpdates ? "text-success" : "text-text-muted"}`}
                          >
                            {settings.autoCheckUpdates ? "On" : "Off"}
                          </span>
                          <Toggle
                            status
                            checked={settings.autoCheckUpdates}
                            aria-label="Automatic updates"
                            onChange={(next) =>
                              persistSettings(
                                { ...latestRef.current, autoCheckUpdates: next },
                                next
                                  ? "Central will check for updates automatically."
                                  : "Automatic update checks turned off.",
                              )
                            }
                          />
                        </div>
                      </div>

                      <div className="space-y-2.5 border-t border-line pt-3">
                        <div className="flex items-center justify-between gap-4">
                          <div className="min-w-0 space-y-0.5">
                            <div className="flex items-center gap-2 text-[13px] text-text">
                              <span>Version</span>
                              <span className="font-mono text-[12px] text-text-secondary tabular-nums">
                                v{updater.snapshot.currentVersion}
                              </span>
                            </div>
                            <div
                              aria-live="polite"
                              className="flex flex-wrap items-center gap-1.5 text-[11px] text-text-muted"
                            >
                              {updater.snapshot.status === "checking" && (
                                <>
                                  <Spinner size={11} />
                                  <span>Checking GitHub Releases…</span>
                                </>
                              )}
                              {updater.snapshot.status === "downloading" && (
                                <>
                                  <Spinner size={11} />
                                  <span>
                                    Downloading{" "}
                                    <span className="font-mono tabular-nums">
                                      v{updater.snapshot.availableVersion ?? ""}
                                    </span>
                                    {updater.snapshot.downloadedBytes > 0 && !updater.snapshot.totalBytes
                                      ? ` (${formatBytes(updater.snapshot.downloadedBytes)})`
                                      : "…"}
                                  </span>
                                </>
                              )}
                              {updater.snapshot.status === "ready" && (
                                <>
                                  <StatusDot status="done" />
                                  <span className="text-text-secondary">
                                    Update{" "}
                                    <span className="font-mono tabular-nums">
                                      v{updater.snapshot.availableVersion ?? ""}
                                    </span>{" "}
                                    is ready to install
                                  </span>
                                </>
                              )}
                              {updater.snapshot.status === "installing" && (
                                <>
                                  <Spinner size={11} />
                                  <span>
                                    Installing{" "}
                                    <span className="font-mono tabular-nums">
                                      v{updater.snapshot.availableVersion ?? ""}
                                    </span>
                                    …
                                  </span>
                                </>
                              )}
                              {updater.snapshot.status === "upToDate" && (
                                <span>
                                  Up to date
                                  {updater.snapshot.lastCheckedMs
                                    ? `, last checked ${formatAge(updater.snapshot.lastCheckedMs)}`
                                    : ""}
                                </span>
                              )}
                              {(updater.snapshot.status === "idle" || updater.snapshot.status === "error") && (
                                <span>
                                  Checks GitHub Releases for signed Windows installers.
                                  {updater.snapshot.lastCheckedMs
                                    ? ` Last checked ${formatAge(updater.snapshot.lastCheckedMs)}.`
                                    : ""}
                                </span>
                              )}
                            </div>
                          </div>

                          {updater.snapshot.status === "ready" || updater.snapshot.status === "installing" ? (
                            <Button
                              variant="primary"
                              size="sm"
                              busy={updater.snapshot.status === "installing" || updater.installing}
                              onClick={() => void updater.requestInstall()}
                            >
                              Restart to update
                            </Button>
                          ) : (
                            <Button
                              size="sm"
                              icon="refresh"
                              busy={updater.snapshot.status === "checking" || updater.snapshot.status === "downloading"}
                              onClick={() => void updater.checkNow()}
                            >
                              Check for updates
                            </Button>
                          )}
                        </div>

                        {updater.snapshot.status === "downloading" &&
                          updater.snapshot.totalBytes !== null &&
                          updater.snapshot.totalBytes > 0 && (
                            <Meter
                              value={updater.snapshot.downloadedBytes}
                              max={updater.snapshot.totalBytes}
                              warnAt={101}
                              dangerAt={101}
                              label={`Downloading v${updater.snapshot.availableVersion ?? ""}`}
                              format={(v, m) => `${formatBytes(v)} / ${formatBytes(m)}`}
                            />
                          )}

                        {updater.snapshot.status === "error" && updater.snapshot.error && (
                          <Callout tone="warning">{updater.snapshot.error}</Callout>
                        )}

                        {updater.snapshot.status === "ready" && updater.snapshot.releaseNotes && (
                          <div className="max-h-40 overflow-y-auto rounded-md border border-line bg-surface-sunk px-3 py-2 text-[12px] text-text-secondary">
                            <Markdown text={updater.snapshot.releaseNotes} />
                          </div>
                        )}
                      </div>
                    </div>
                  )}

                  <SectionHeader title="Worktrees" />
                  <WorktreeFolderCard />
                </section>
              )}

              {section === "appearance" && (
                <section className="space-y-2.5">
                  <SectionHeader
                    title={`Appearance: ${APPEARANCE_PAGES.find((p) => p.id === appearancePage)?.label}`}
                  />
                  {appearancePage === "themes" && (
                    <>
                      <div className="space-y-2.5 rounded-lg border border-line bg-surface-card p-3.5">
                        <div>
                          <div className="text-[13px] text-text">Theme</div>
                          <div className="text-[11px] text-text-muted">
                            Dark by default. Warm dark and Charcoal are softer darks; Charcoal matches the Claude
                            desktop app. System follows the Windows light or dark setting. Custom uses one of your
                            themes below.
                          </div>
                        </div>
                        <div className="max-w-full overflow-x-auto">
                          <Segmented
                            size="sm"
                            aria-label="Theme"
                            options={THEME_OPTIONS}
                            value={settings.theme}
                            onChange={handleThemeSelect}
                          />
                        </div>
                      </div>
                      <CustomThemes
                        settings={settings}
                        editingId={editingThemeId}
                        onEditingChange={setEditingThemeId}
                        onCreate={createCustomTheme}
                        onLive={liveAppearance}
                        onCommit={commitAppearance}
                      />
                    </>
                  )}
                  {appearancePage === "text" && (
                    <TextSettingsPage
                      text={settings.text}
                      onLive={(patch) => liveAppearance((c) => ({ ...c, text: { ...c.text, ...patch } }))}
                      onCommit={(patch) => void commitAppearance((c) => ({ ...c, text: { ...c.text, ...patch } }))}
                    />
                  )}
                </section>
              )}

              {section === "workers" && (
                <section className="space-y-2.5">
                  <SectionHeader title="Build-job workers" />
                  <div className="rounded-lg border border-line bg-surface-card p-3.5">
                    <div className="flex items-center justify-between gap-4 max-sm:flex-wrap">
                      <div>
                        <div className="text-[13px] text-text">Permissions</div>
                        <div className="text-[11px] text-text-muted">
                          File edits: Claude Code and Antigravity edit files only; hub workers also run build and test
                          commands (cargo, npm, git, ...). With no job limit set, a worker runs until it finishes or you
                          stop it.
                        </div>
                      </div>
                      <Segmented
                        size="sm"
                        aria-label="Worker permissions"
                        options={WORKER_OPTIONS}
                        value={settings.workerPermissions}
                        onChange={handleWorkerPermissions}
                      />
                    </div>
                    {settings.workerPermissions === "fullAccess" && (
                      <p
                        className="mt-2.5 rounded-md bg-warning-tint px-2.5 py-1.5 text-[11px] text-warning"
                        role="note"
                      >
                        Full access: Claude Code, Antigravity and hub workers run any command on this PC without asking,
                        including outside their worktree. Turn on only for jobs you trust.
                      </p>
                    )}
                    {settings.workerPermissions === "ask" && (
                      <p className="mt-2.5 text-[11px] text-text-muted" role="note">
                        Ask every time: Claude Code workers pause and ask you before each edit and risky command.
                        Antigravity and hub workers can't ask, so they stay on file edits.
                      </p>
                    )}
                    <div className="mt-3 border-t border-line pt-3">
                      <div className="flex items-center justify-between gap-4 max-sm:flex-wrap">
                        <div>
                          <div className="text-[13px] text-text">Approval timeout</div>
                          <div className="text-[11px] text-text-muted">
                            For Ask every time in chats and jobs: an unanswered request is denied after this long, and
                            the agent is told it timed out. Plan approvals wait at least 30 minutes.
                          </div>
                        </div>
                        <div id={FOCUS_IDS.approvalTimeout}>
                          <Segmented
                            size="sm"
                            aria-label="Approval timeout"
                            options={APPROVAL_TIMEOUT_OPTIONS}
                            value={
                              settings.approvalTimeoutMinutes === null
                                ? "never"
                                : String(settings.approvalTimeoutMinutes)
                            }
                            onChange={handleApprovalTimeout}
                          />
                        </div>
                      </div>
                      {settings.approvalTimeoutMinutes === null && (
                        <Callout tone="warning" className="mt-2.5">
                          Never auto-deny: a chat or worker that asks stays paused until you answer.
                        </Callout>
                      )}
                    </div>
                    <div className="mt-3 border-t border-line pt-3">
                      <div className="flex items-center justify-between gap-4">
                        <div>
                          <div className="text-[13px] text-text">Ollama context window</div>
                          <div className="text-[11px] text-text-muted">
                            Optional. Hub workers on Ollama ask for this many tokens, so long runs keep their early
                            messages. Off uses Ollama's default.
                          </div>
                        </div>
                        <Toggle
                          checked={settings.ollamaContextTokens !== null}
                          aria-label="Set the Ollama context window"
                          onChange={handleToggleOllamaContext}
                        />
                      </div>
                      {settings.ollamaContextTokens !== null && (
                        <div className="flex items-center gap-2 pt-2.5">
                          <label htmlFor="ollamaContextInput" className="text-[11px] text-text-muted">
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
                            className="h-8 w-32 rounded-lg border border-line-strong bg-surface-overlay px-2.5 text-[13px] text-text tabular-nums"
                          />
                        </div>
                      )}
                    </div>
                  </div>
                  <RoutingRules
                    routing={settings.routing}
                    onChange={(next, message) => persistSettings({ ...latestRef.current, routing: next }, message)}
                  />
                </section>
              )}

              {section === "limits" && (
                <section className="space-y-2.5">
                  <div>
                    <SectionHeader title="Job limits" />
                    <p className="mt-1.5 text-[11px] text-text-muted">
                      No cost or token limit is active by default, matching Claude Code and Antigravity.
                    </p>
                  </div>

                  <div className="divide-y divide-line rounded-lg border border-line bg-surface-card">
                    <div className="space-y-2.5 p-3.5">
                      <div className="flex items-center justify-between gap-4">
                        <div>
                          <div className="text-[13px] text-text">API cost limit per job and chat</div>
                          <div className="text-[11px] text-text-muted">
                            Optional cap in USD on what each job, and each chat, spends through an API key. Warns at 80%
                            and stops the job or reply when reached; Claude Code also gets what is left as{" "}
                            <span className="font-mono">--max-budget-usd</span>. Usage on your plan costs nothing and
                            never counts.
                          </div>
                        </div>
                        <Toggle
                          checked={costEnabled}
                          aria-label="Enable API cost limit"
                          onChange={handleToggleCostLimit}
                        />
                      </div>
                      {costEnabled && (
                        <div className="flex items-center gap-2 pt-1">
                          <label htmlFor="costLimitInput" className="text-[11px] text-text-muted">
                            Maximum per job or chat (USD)
                          </label>
                          <div className="relative w-32">
                            <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-[12px] text-text-muted">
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
                              className="h-8 w-full rounded-lg border border-line-strong bg-surface-overlay pr-2.5 pl-6 text-[13px] text-text tabular-nums"
                            />
                          </div>
                          <span className="text-[11px] text-text-muted">
                            {savingSettings ? "Saving…" : "Saved automatically"}
                          </span>
                        </div>
                      )}
                    </div>

                    <div className="space-y-2.5 p-3.5">
                      <div className="flex items-center justify-between gap-4">
                        <div>
                          <div className="text-[13px] text-text">Per-job token limit</div>
                          <div className="text-[11px] text-text-muted">
                            Optional ceiling on total input plus output tokens for a single job.
                          </div>
                        </div>
                        <Toggle
                          checked={tokenEnabled}
                          aria-label="Enable per-job token limit"
                          onChange={handleToggleTokenLimit}
                        />
                      </div>
                      {tokenEnabled && (
                        <div className="flex items-center gap-2 pt-1">
                          <label htmlFor="tokenLimitInput" className="text-[11px] text-text-muted">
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
                            className="h-8 w-40 rounded-lg border border-line-strong bg-surface-overlay px-2.5 text-[13px] text-text tabular-nums"
                          />
                          <span className="text-[11px] text-text-muted">input + output</span>
                        </div>
                      )}
                    </div>

                    <div className="space-y-2.5 p-3.5">
                      <div className="flex items-center justify-between gap-4">
                        <div>
                          <div className="text-[13px] text-text">Max runtime per worker</div>
                          <div className="text-[11px] text-text-muted">
                            Optional. A worker still running after this long is stopped.
                          </div>
                        </div>
                        <Toggle
                          checked={settings.workerMaxMinutes !== null}
                          aria-label="Enable max runtime per worker"
                          onChange={handleToggleWorkerMinutes}
                        />
                      </div>
                      {settings.workerMaxMinutes !== null && (
                        <div className="flex items-center gap-2 pt-1">
                          <label htmlFor="workerMinutesInput" className="text-[11px] text-text-muted">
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
                            className="h-8 w-28 rounded-lg border border-line-strong bg-surface-overlay px-2.5 text-[13px] text-text tabular-nums"
                          />
                        </div>
                      )}
                    </div>

                    <div className="flex items-center gap-2 bg-surface-card px-3.5 py-2.5 text-[11px] text-text-secondary">
                      <span className="size-[7px] shrink-0 rounded-full bg-success" />
                      <span>
                        Idle watchdog is always on: any run with no output for 30 minutes is stopped and its process
                        tree is closed.
                      </span>
                    </div>
                  </div>
                </section>
              )}

              {section === "switching" && (
                <section className="space-y-2.5">
                  <div>
                    <SectionHeader title="Model switching" />
                    <p className="mt-1.5 text-[11px] text-text-muted">How a chat moves to another model or provider.</p>
                  </div>

                  <div className="divide-y divide-line rounded-lg border border-line bg-surface-card">
                    <div className="flex items-center justify-between gap-4 p-3.5 max-sm:flex-wrap max-sm:gap-y-2.5">
                      <div className="min-w-0 flex-1 max-sm:basis-48">
                        <div className="text-[13px] text-text">Carry a chat over as</div>
                        <div className="text-[11px] text-text-muted">
                          What the new model gets when you switch. You can still pick the other one each time.
                        </div>
                      </div>
                      <Segmented
                        size="sm"
                        aria-label="Carry a chat over as"
                        options={SWITCH_CARRY_OPTIONS}
                        value={settings.switchCarry}
                        onChange={(switchCarry) => void persistSettings({ ...settings, switchCarry })}
                      />
                    </div>

                    <div className="flex items-center justify-between gap-4 p-3.5 max-sm:flex-wrap max-sm:gap-y-1">
                      <div className="min-w-0 flex-1 max-sm:basis-48">
                        <div className="text-[13px] text-text">Who writes the handoff</div>
                        <div className="text-[11px] text-text-muted">
                          Kept up to date in the background after replies. A local model costs no plan tokens.
                        </div>
                      </div>
                      <span className="max-sm:-ml-2.75">
                        <Menu
                          label="Who writes the handoff"
                          placement="bottom-end"
                          width={268}
                          trigger={(trigger) => (
                            <MenuButton trigger={trigger} icon="sparkle">
                              {HANDOFF_WRITER_OPTIONS.find((o) => o.value === settings.handoffWriter)?.label ??
                                "Local model (Ollama), else Haiku"}
                            </MenuButton>
                          )}
                        >
                          {HANDOFF_WRITER_OPTIONS.map((opt) => (
                            <MenuItem
                              key={opt.value}
                              checked={settings.handoffWriter === opt.value}
                              onSelect={() => void persistSettings({ ...settings, handoffWriter: opt.value })}
                            >
                              {opt.label}
                            </MenuItem>
                          ))}
                        </Menu>
                      </span>
                    </div>

                    <div className="flex items-center justify-between gap-4 p-3.5 max-sm:flex-wrap max-sm:gap-y-1">
                      <div className="min-w-0 flex-1 max-sm:basis-48">
                        <div className="text-[13px] text-text">Local model for handoffs</div>
                        <div className="text-[11px] text-text-muted">Used when the setting above is a local model.</div>
                      </div>
                      {(() => {
                        const ollamaModels = providers.find((p) => canonicalId(p.id) === "ollama")?.models ?? [];
                        return (
                          <span className="max-sm:-ml-2.75">
                            <Menu
                              label="Local model for handoffs"
                              placement="bottom-end"
                              width={256}
                              trigger={(trigger) => (
                                <MenuButton trigger={trigger} icon="cpu">
                                  {settings.handoffLocalModel ? (
                                    <span className="font-mono">{settings.handoffLocalModel}</span>
                                  ) : (
                                    "Auto (first Ollama model)"
                                  )}
                                </MenuButton>
                              )}
                            >
                              <MenuItem
                                checked={settings.handoffLocalModel === null}
                                onSelect={() => void persistSettings({ ...settings, handoffLocalModel: null })}
                              >
                                Auto (first Ollama model)
                              </MenuItem>
                              {ollamaModels.length > 0 ? (
                                ollamaModels.map((model) => (
                                  <MenuItem
                                    key={model}
                                    checked={settings.handoffLocalModel === model}
                                    onSelect={() => void persistSettings({ ...settings, handoffLocalModel: model })}
                                  >
                                    <span className="font-mono">{model}</span>
                                  </MenuItem>
                                ))
                              ) : (
                                <MenuNote>No Ollama models available right now.</MenuNote>
                              )}
                            </Menu>
                          </span>
                        );
                      })()}
                    </div>

                    <div className="flex items-center justify-between gap-4 p-3.5">
                      <div className="min-w-0 flex-1">
                        <div className="text-[13px] text-text">Warn when quota is low</div>
                        <div className="text-[11px] text-text-muted">
                          Shows the callout with a handoff and the model with the most quota left.
                        </div>
                      </div>
                      <div className="flex shrink-0 items-center gap-2">
                        <span className="text-[12px] text-text-secondary">at</span>
                        <input
                          type="number"
                          min={1}
                          max={99}
                          aria-label="Quota warning threshold percent"
                          disabled={settings.quotaWarnPct === null}
                          value={quotaWarnDraft}
                          onChange={(e) => setQuotaWarnDraft(e.target.value)}
                          onBlur={commitQuotaWarnDraft}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") commitQuotaWarnDraft();
                          }}
                          className="h-7 w-14 rounded-md border border-line-strong bg-surface-sunk px-2 text-right font-mono text-[12px] text-text tabular-nums outline-none focus:border-accent focus:shadow-focus disabled:opacity-50"
                        />
                        <span className="text-[12px] text-text-secondary">% left</span>
                        <span
                          className={`text-[12px] ${
                            settings.quotaWarnPct !== null ? "text-success" : "text-text-muted"
                          }`}
                        >
                          {settings.quotaWarnPct !== null ? "On" : "Off"}
                        </span>
                        <Toggle
                          status
                          checked={settings.quotaWarnPct !== null}
                          aria-label="Warn when quota is low"
                          onChange={handleToggleQuotaWarn}
                        />
                      </div>
                    </div>

                    <div className="flex items-center gap-2 bg-surface-sunk px-3.5 py-2.5 text-[11px] text-text-secondary">
                      <StatusDot status="done" />
                      <span>
                        Fallback is always the model with the most quota left. Local models have no quota and never
                        warn.
                      </span>
                    </div>
                  </div>
                </section>
              )}

              {section === "providers" && <CentralApiSection onChanged={() => void loadProviders()} />}
              {section === "providers" && (
                <section className="mt-6 space-y-2.5">
                  <div className="flex items-start justify-between gap-4">
                    <div className="min-w-0 flex-1">
                      <SectionHeader title="Providers" />
                      <p className="mt-1.5 text-[11px] text-text-muted">
                        API keys are stored only in Windows Credential Manager. Local endpoints are passed to workers
                        via process env vars, never written to global configs.
                      </p>
                    </div>
                    {/* As tall as the heading's line, so the button stays level with it at the phone's larger size too. */}
                    <span className="flex h-3.5 shrink-0 items-center">
                      <Button
                        size="sm"
                        icon="refresh"
                        busy={checkingProviders}
                        onClick={() => loadProviders("Checked local CLI paths, Credential Manager, and endpoints.")}
                      >
                        Check status
                      </Button>
                    </span>
                  </div>

                  <div className="divide-y divide-line rounded-lg border border-line bg-surface-card">
                    {orderedProviders.core.map(({ canon, status }) => {
                      if (canon === "claude") {
                        return (
                          <div
                            key={canon}
                            className="flex items-start justify-between gap-4 p-3.5 max-sm:flex-col max-sm:gap-1"
                          >
                            <div className="space-y-1">
                              <div className="flex items-center gap-2">
                                <ProviderChip provider="claudeCode">Claude Code</ProviderChip>
                                <span
                                  className={`inline-flex items-center gap-1.5 text-[12px] ${status.available ? "text-text-secondary" : "text-text-muted"}`}
                                >
                                  <span
                                    className={`size-[7px] shrink-0 rounded-full ${status.available ? "bg-success" : "bg-text-muted"}`}
                                  />
                                  {status.available ? "Installed (Plan login)" : "Not installed"}
                                </span>
                              </div>
                              <div className="font-mono text-[11px] text-text-muted">
                                {status.detail ?? "Install Claude Code CLI to run plan workers"}
                              </div>
                            </div>
                            <span className="shrink-0 text-[11px] leading-6.5 text-text-muted max-sm:leading-normal">
                              Uses local CLI login
                            </span>
                          </div>
                        );
                      }

                      if (canon === "antigravity") {
                        return (
                          <div
                            key={canon}
                            className="flex items-start justify-between gap-4 p-3.5 max-sm:flex-col max-sm:gap-1"
                          >
                            <div className="space-y-1">
                              <div className="flex items-center gap-2">
                                <ProviderChip provider="antigravity">Antigravity</ProviderChip>
                                <span
                                  className={`inline-flex items-center gap-1.5 text-[12px] ${status.available ? "text-text-secondary" : "text-text-muted"}`}
                                >
                                  <span
                                    className={`size-[7px] shrink-0 rounded-full ${status.available ? "bg-success" : "bg-text-muted"}`}
                                  />
                                  {status.available ? "Installed (agy CLI)" : "Not installed"}
                                </span>
                              </div>
                              <div className="font-mono text-[11px] text-text-muted">
                                {status.detail ?? "Install Antigravity CLI (agy) to run quota workers"}
                              </div>
                            </div>
                            <span className="shrink-0 text-[11px] leading-6.5 text-text-muted max-sm:leading-normal">
                              Uses local CLI login
                            </span>
                          </div>
                        );
                      }

                      if (canon === "anthropic" || canon === "openai" || canon === "xai") {
                        const { label, mark, placeholder } = KEY_ROWS[canon];
                        const targetName = `CentralHub:${canon}`;
                        const isOpen = openKeyForm === canon;

                        return (
                          <div key={canon} className="space-y-2.5 p-3.5">
                            <div className="flex items-start justify-between gap-4 max-sm:flex-col max-sm:gap-3">
                              <div className="space-y-1">
                                <div className="flex items-center gap-2">
                                  <ProviderChip provider={mark}>
                                    {label} <span className="font-mono">$</span>
                                  </ProviderChip>
                                  <span
                                    className={`inline-flex items-center gap-1.5 text-[12px] ${
                                      status.configured ? "text-text-secondary" : "text-text-muted"
                                    }`}
                                  >
                                    <span
                                      className={`size-[7px] shrink-0 rounded-full ${
                                        status.configured ? "bg-success" : "bg-text-muted"
                                      }`}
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
                                <div className="text-[11px] text-text-muted">
                                  Windows Credential Manager target: <span className="font-mono">{targetName}</span>
                                </div>
                              </div>
                              <div className="flex shrink-0 items-center gap-1.5 sm:-mt-0.5">
                                <Button size="sm" onClick={() => setOpenKeyForm(isOpen ? null : canon)}>
                                  {status.configured ? "Update key" : "Add key"}
                                </Button>
                                {status.configured && (
                                  <Button
                                    variant="danger"
                                    size="sm"
                                    disabled={savingKeyFor === canon}
                                    onClick={() => handleRemoveKey(canon, `${label} key`)}
                                  >
                                    Remove
                                  </Button>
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
                          <div
                            key={canon}
                            className="flex items-start justify-between gap-4 p-3.5 max-sm:flex-col max-sm:gap-1"
                          >
                            <div className="space-y-1">
                              <div className="flex items-center gap-2">
                                <ProviderChip provider="ollama">Ollama</ProviderChip>
                                <span
                                  className={`inline-flex items-center gap-1.5 text-[12px] ${status.available ? "text-text-secondary" : "text-text-muted"}`}
                                >
                                  <span
                                    className={`size-[7px] shrink-0 rounded-full ${status.available ? "bg-success" : "bg-text-muted"}`}
                                  />
                                  {status.available ? "Running" : "Server stopped"}
                                </span>
                              </div>
                              <div className="text-[11px] text-text-muted">
                                Endpoint:{" "}
                                <span className="font-mono text-text-secondary">
                                  {status.detail ?? "http://127.0.0.1:11434"}
                                </span>
                                {status.models.length > 0 && (
                                  <>
                                    . Models: <span className="font-mono">{status.models.join(", ")}</span>
                                  </>
                                )}
                              </div>
                            </div>
                            <span className="shrink-0 text-[11px] leading-6.5 text-text-muted max-sm:leading-normal">
                              Local (Harness A or B)
                            </span>
                          </div>
                        );
                      }

                      if (canon === "strata") {
                        return (
                          <div key={canon} className="space-y-3 p-3.5">
                            <div className="flex items-start justify-between gap-4 max-sm:flex-col max-sm:gap-3">
                              <div className="space-y-1">
                                <div className="flex items-center gap-2">
                                  <ProviderChip provider="strata">Strata</ProviderChip>
                                  <span
                                    className={`inline-flex items-center gap-1.5 text-[12px] ${status.available ? "text-text-secondary" : "text-text-muted"}`}
                                  >
                                    <span
                                      className={`size-[7px] shrink-0 rounded-full ${status.available ? "bg-success" : "bg-text-muted"}`}
                                    />
                                    {status.available ? "Running" : "Server stopped"}
                                  </span>
                                </div>
                                <div className="text-[11px] text-text-muted">
                                  Endpoint:{" "}
                                  <span className="font-mono text-text-secondary">
                                    {status.detail ?? "http://127.0.0.1:8080"}
                                  </span>
                                  . Reads <span className="font-mono">strata connect claude-code --output json</span>{" "}
                                  (read-only)
                                  {status.models.length > 0 && (
                                    <>
                                      . Models: <span className="font-mono">{status.models.join(", ")}</span>
                                    </>
                                  )}
                                </div>
                              </div>
                              <Button size="sm" className="sm:-mt-0.5" onClick={handleProbeStrata}>
                                Probe Strata
                              </Button>
                            </div>
                            <div className="flex items-center justify-between gap-4">
                              <label htmlFor="strata-idle" className="text-[12px] text-text-secondary">
                                Stop a model the hub started after
                              </label>
                              <select
                                id="strata-idle"
                                className={`${inputClass({ size: "sm" })} w-32!`}
                                value={
                                  settings.strataIdleMinutes === null ? "never" : String(settings.strataIdleMinutes)
                                }
                                disabled={savingSettings}
                                onChange={(e) =>
                                  persistSettings({
                                    ...settings,
                                    strataIdleMinutes: e.target.value === "never" ? null : Number(e.target.value),
                                  })
                                }
                              >
                                <option value="5">5 min</option>
                                <option value="15">15 min</option>
                                <option value="30">30 min</option>
                                <option value="60">60 min</option>
                                <option value="never">Never</option>
                              </select>
                            </div>
                          </div>
                        );
                      }

                      if (canon === "grok") {
                        const ready = status.available && status.configured;
                        const signedOut = status.available && !status.configured;
                        const count = status.models.length;
                        return (
                          <div key={canon} className="space-y-2.5 p-3.5">
                            <div className="flex items-start justify-between gap-4 max-sm:flex-col max-sm:gap-3">
                              <div className="space-y-1">
                                <div className="flex items-center gap-2">
                                  <ProviderChip provider="grok">Grok</ProviderChip>
                                  <span role="status">
                                    {ready ? (
                                      <Badge tone="success" icon="check">
                                        Ready
                                      </Badge>
                                    ) : signedOut ? (
                                      <Badge tone="warning" icon="alert">
                                        Sign in needed
                                      </Badge>
                                    ) : (
                                      <Badge>Not installed</Badge>
                                    )}
                                  </span>
                                </div>
                                <div className="text-[11px] text-text-muted" aria-live="polite">
                                  {ready
                                    ? `${status.maskedKey ? "Using your saved xAI API key." : "Signed in with your Grok plan."}${count > 0 ? ` ${count} ${count === 1 ? "model" : "models"}.` : ""}`
                                    : signingIn
                                      ? "Waiting for you to finish signing in in your browser…"
                                      : signedOut
                                        ? "Opens your browser. Uses your Grok plan, or save an xAI API key and pay per use."
                                        : "Installs xAI's command line tool for your Windows account."}
                                </div>
                              </div>
                              <div className="flex shrink-0 items-center gap-1.5 sm:-mt-0.5">
                                {signedOut ? (
                                  <>
                                    <Button
                                      size="sm"
                                      onClick={() => setOpenKeyForm((f) => (f === "grok" ? null : "grok"))}
                                    >
                                      Use API key
                                    </Button>
                                    <Button
                                      variant="primary"
                                      size="sm"
                                      busy={signingIn}
                                      onClick={() => void handleGrokSignIn()}
                                    >
                                      Sign in
                                    </Button>
                                  </>
                                ) : (
                                  <>
                                    <Button size="sm" aria-label="Locate Grok" onClick={() => void handleLocateGrok()}>
                                      Locate…
                                    </Button>
                                    {!status.available && (
                                      // Settings > Tools asks before it runs the installer and shows its output.
                                      <Button variant="primary" size="sm" onClick={() => setSection("tools")}>
                                        Install
                                      </Button>
                                    )}
                                  </>
                                )}
                              </div>
                            </div>
                            {signedOut && openKeyForm === "grok" && (
                              <CredentialForm
                                placeholder={KEY_ROWS.xai.placeholder}
                                saveLabel="Save key"
                                saving={savingKeyFor === "xai"}
                                onSave={(raw) => handleSaveKey("xai", "Grok API key", raw)}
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
                          className={`flex items-start justify-between gap-4 p-3.5 max-sm:flex-col max-sm:gap-1 ${status.available ? "" : "opacity-70"}`}
                        >
                          <div className="space-y-1">
                            <div className="flex items-center gap-2">
                              <ProviderChip provider="codex">Codex CLI</ProviderChip>
                              <span
                                className={`inline-flex items-center gap-1.5 text-[12px] ${
                                  status.available ? "text-text-secondary" : "text-text-muted"
                                }`}
                              >
                                <span
                                  className={`size-[7px] shrink-0 rounded-full ${status.available ? "bg-success" : "bg-text-muted"}`}
                                />
                                {status.available ? "Installed" : "Not installed"}
                              </span>
                            </div>
                            <div className="text-[11px] text-text-muted">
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
                          <span className="shrink-0 text-[11px] leading-6.5 text-text-muted max-sm:leading-normal">
                            Optional
                          </span>
                        </div>
                      );
                    })}

                    {orderedProviders.extras.map((extra) => (
                      <div
                        key={extra.id}
                        className="flex items-start justify-between gap-4 p-3.5 max-sm:flex-col max-sm:gap-1"
                      >
                        <div className="space-y-1">
                          <div className="flex items-center gap-2">
                            <ProviderChip provider={extra.label}>{extra.label}</ProviderChip>
                            <span
                              className={`inline-flex items-center gap-1.5 text-[12px] ${
                                extra.available ? "text-text-secondary" : "text-text-muted"
                              }`}
                            >
                              <span
                                className={`size-[7px] shrink-0 rounded-full ${extra.available ? "bg-success" : "bg-text-muted"}`}
                              />
                              {extra.available ? "Available" : "Unavailable"}
                            </span>
                          </div>
                          {extra.detail && <div className="font-mono text-[11px] text-text-muted">{extra.detail}</div>}
                        </div>
                        <span className="shrink-0 text-[11px] leading-6.5 text-text-muted max-sm:leading-normal">
                          {extra.kind}
                        </span>
                      </div>
                    ))}
                  </div>
                </section>
              )}

              {section === "rules" && (
                <RulesSettingsPage
                  value={settings.rules}
                  onChange={(rules) => void persistSettings({ ...latestRef.current, rules })}
                />
              )}

              {section === "tools" && (
                <ToolsSection
                  autoUpdate={settings.autoUpdateTools}
                  onAutoUpdate={(next) =>
                    persistSettings(
                      { ...latestRef.current, autoUpdateTools: next },
                      next ? "Tools will be updated automatically." : "Automatic tool updates turned off.",
                    )
                  }
                />
              )}

              {section === "phones" && <PhonesSettings />}
            </div>
          </div>
        </div>
      </div>
    </div>,
    document.body,
  );
}
