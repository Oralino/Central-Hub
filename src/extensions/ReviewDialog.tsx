// Review-before-add dialog for an extension from a chat, Discover or Add your own (T-211, T-212).
// Lets the owner pick how it runs, which tools get it, any required inputs, inspect masked
// config diffs, and sign in online after adding.
import { useEffect, useMemo, useRef, useState } from "react";
import type { AddedServer, CatalogueEntry, Extension, Plan, Tool, ToolStatus } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import { DiffBlock } from "./DiffBlock";
import { GROK_FROM_CLAUDE, TOOL_LABEL } from "./list";
import {
  addButtonLabel,
  chatToolSupported,
  formatToolList,
  initialSelectedTools,
  knownValues,
  isSafeHttpsUrl,
  missingRequiredInputs,
  optionLabels,
  pickDefaultOption,
  serverName,
  signInWaitText,
  toolChoices,
  trustCopy,
} from "./suggest";
import { toolProvider } from "./ui";
import { openLink, useOpenExternal } from "../lib/useOpenExternal";
import { getPhoneTransport } from "../phone/transport";
import {
  Button,
  Callout,
  Checkbox,
  Dialog,
  Field,
  FormField,
  Icon,
  ProviderMark,
  Segmented,
  Spinner,
  inputClass,
  exactText,
} from "../ui";

/** True when rendered inside the phone web app rather than the desktop window. */
function isPhoneApp(): boolean {
  return getPhoneTransport() !== null || Boolean(document.querySelector(".phone-shell"));
}

interface PreviewEntry {
  tool: Tool;
  plan: Plan;
}

export default function ReviewDialog({
  entry,
  tool,
  initialValues,
  onClose,
  onRecord,
  onDone,
}: {
  entry: CatalogueEntry;
  /** The chat's tool when opened from a chat suggestion, or null from Discover / Add your own. */
  tool: Tool | null;
  initialValues?: Record<string, string>;
  onClose: () => void;
  /** Called before and after sign-in, and on partial failure, with everything added so far in this dialog. */
  onRecord?: (added: AddedServer[]) => Promise<void>;
  onDone: (added: AddedServer[]) => void;
}) {
  const openExternal = useOpenExternal();
  const phone = isPhoneApp();
  const defaultOpt = useMemo(() => pickDefaultOption(entry, tool), [entry, tool]);
  const [optionId, setOptionId] = useState<string>(defaultOpt?.id ?? "");
  const [statuses, setStatuses] = useState<ToolStatus[]>([]);
  const [installedExts, setInstalledExts] = useState<Extension[]>([]);
  const [selectedTools, setSelectedTools] = useState<Tool[]>(() =>
    defaultOpt ? initialSelectedTools(defaultOpt, [], tool) : [],
  );
  const touchedToolsRef = useRef(false);
  const addedSoFarRef = useRef<AddedServer[]>([]);
  const [values, setValues] = useState<Record<string, string>>(() => ({ ...initialValues }));
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [showChanges, setShowChanges] = useState(false);
  const [loadingChanges, setLoadingChanges] = useState(false);
  const [previewPlans, setPreviewPlans] = useState<PreviewEntry[]>([]);
  const previewPlansRef = useRef<PreviewEntry[]>([]);
  previewPlansRef.current = previewPlans;
  const [busy, setBusy] = useState(false);
  const [signingInTool, setSigningInTool] = useState<Tool | null>(null);
  /** The new server is being started for the first time (T-212). */
  const [trying, setTrying] = useState(false);
  /** Finding out whether the new plugin needs a sign-in (T-214). */
  const [checking, setChecking] = useState(false);
  /** Ends that check early; the card then offers the sign-in. */
  const skipCheckRef = useRef<(() => void) | null>(null);
  /** Added, but it didn't start: the reason. */
  const [tryFailed, setTryFailed] = useState<string | null>(null);
  /** "Skip for now" was pressed for this sign-in: a second press would skip the next one too. */
  const [skipping, setSkipping] = useState(false);
  /** Also kept outside the state: `handleAdd` reads it after its wait. */
  const skippedRef = useRef(false);
  const [error, setError] = useState<string | null>(null);

  const option = useMemo(
    () => entry.options.find((o) => o.id === optionId) ?? defaultOpt,
    [entry.options, optionId, defaultOpt],
  );
  const claudeHasForGrok = useMemo(() => {
    if (entry.kind !== "mcp") return false;
    const key = serverName(entry);
    return installedExts.some(
      (e) =>
        e.tool === "claudeCode" &&
        e.kind === "mcp" &&
        !e.parent &&
        e.enabled &&
        e.name.toLowerCase() === key &&
        e.provides.includes(GROK_FROM_CLAUDE),
    );
  }, [entry, installedExts]);
  const choices = useMemo(
    () => (option ? toolChoices(option, statuses, claudeHasForGrok) : []),
    [option, statuses, claudeHasForGrok],
  );
  const optLabels = useMemo(() => optionLabels(entry.options), [entry.options]);
  const trust = trustCopy(entry.trust);
  const chatSupported = chatToolSupported(entry, tool);

  function discardPreviewPlans() {
    const current = previewPlansRef.current;
    if (current.length === 0) return;
    previewPlansRef.current = [];
    setPreviewPlans([]);
    for (const p of current) api.discardPlan(p.plan.planId).catch(() => {});
  }

  useEffect(() => {
    let alive = true;
    api
      .listExtensions()
      .then((inv) => {
        if (!alive) return;
        setStatuses(inv.tools);
        setInstalledExts(inv.extensions);
        const key = serverName(entry);
        const fromClaude =
          entry.kind === "mcp" &&
          inv.extensions.some(
            (e) =>
              e.tool === "claudeCode" &&
              e.kind === "mcp" &&
              !e.parent &&
              e.enabled &&
              e.name.toLowerCase() === key &&
              e.provides.includes(GROK_FROM_CLAUDE),
          );
        if (!touchedToolsRef.current && option) {
          setSelectedTools(initialSelectedTools(option, inv.tools, tool, fromClaude));
        }
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [entry, option, tool]);

  // Discard any unapplied preview plans and clear typed secret values on close/unmount.
  useEffect(() => {
    return () => {
      discardPreviewPlans();
    };
  }, []);

  function handleClose() {
    if (busy) return;
    discardPreviewPlans();
    setValues({});
    onClose();
  }

  function handleOptionChange(nextId: string) {
    if (busy || nextId === optionId) return;
    discardPreviewPlans();
    setShowChanges(false);
    setOptionId(nextId);
    setValues({});
    setFieldErrors({});
    setError(null);
    const nextOpt = entry.options.find((o) => o.id === nextId);
    if (nextOpt) {
      const nextChoices = toolChoices(nextOpt, statuses, claudeHasForGrok);
      const allowed = new Set(nextChoices.filter((c) => !c.disabled).map((c) => c.tool));
      const kept = selectedTools.filter((t) => allowed.has(t));
      setSelectedTools(kept.length > 0 ? kept : initialSelectedTools(nextOpt, statuses, tool, claudeHasForGrok));
    }
  }

  function toggleTool(tool: Tool, checked: boolean) {
    touchedToolsRef.current = true;
    discardPreviewPlans();
    setShowChanges(false);
    setError(null);
    setSelectedTools((prev) =>
      checked ? (prev.includes(tool) ? prev : [...prev, tool]) : prev.filter((t) => t !== tool),
    );
  }

  function setValue(key: string, next: string) {
    discardPreviewPlans();
    setShowChanges(false);
    setValues((prev) => ({ ...prev, [key]: next }));
    setFieldErrors((prev) => {
      if (!prev[key]) return prev;
      const copy = { ...prev };
      delete copy[key];
      return copy;
    });
  }

  async function toggleShowChanges() {
    if (!option) return;
    if (showChanges) {
      discardPreviewPlans();
      setShowChanges(false);
      return;
    }
    if (selectedTools.length === 0) {
      setError("Pick at least one tool to see its config changes.");
      return;
    }
    setLoadingChanges(true);
    setError(null);
    const created: PreviewEntry[] = [];
    try {
      for (const tool of selectedTools) {
        const res = await api.planExtension(entry.id, option.id, tool, knownValues(option, values), option.shown);
        created.push({ tool, plan: res.plan });
      }
      previewPlansRef.current = created;
      setPreviewPlans(created);
      setShowChanges(true);
    } catch (e) {
      for (const p of created) api.discardPlan(p.plan.planId).catch(() => {});
      setError(errorText(e));
    } finally {
      setLoadingChanges(false);
    }
  }

  async function handleAdd() {
    if (!option || busy) return;
    const missing = missingRequiredInputs(option, values);
    if (missing.length > 0) {
      const nextErrs: Record<string, string> = {};
      for (const key of missing) nextErrs[key] = "Enter a value to continue.";
      setFieldErrors(nextErrs);
      return;
    }
    if (selectedTools.length === 0) {
      setError("Pick at least one tool.");
      return;
    }

    discardPreviewPlans();
    setShowChanges(false);
    setBusy(true);
    setError(null);

    const planned: { tool: Tool; name: string; plan: Plan }[] = [];
    try {
      for (const tool of selectedTools) {
        const res = await api.planExtension(entry.id, option.id, tool, knownValues(option, values), option.shown);
        planned.push({ tool, name: res.name, plan: res.plan });
      }
    } catch (e) {
      for (const p of planned) api.discardPlan(p.plan.planId).catch(() => {});
      setError(errorText(e));
      setBusy(false);
      return;
    }

    const applied: AddedServer[] = [];
    for (let i = 0; i < planned.length; i++) {
      const item = planned[i];
      try {
        const res = await api.applyChange(item.plan.planId);
        const server: AddedServer = {
          tool: item.tool,
          title: entry.title,
          name: item.name,
          changeId: res.changeId,
          undoable: res.undoable,
          signIn: option.runs === "online" ? "needed" : "notNeeded",
        };
        applied.push(server);
        addedSoFarRef.current = [...addedSoFarRef.current, server];
      } catch (e) {
        for (const rest of planned.slice(i + 1)) api.discardPlan(rest.plan.planId).catch(() => {});
        if (addedSoFarRef.current.length > 0) {
          await onRecord?.(addedSoFarRef.current).catch(() => {});
          // Only what is left stays ticked, so trying again never adds one twice.
          setSelectedTools(planned.slice(i).map((p) => p.tool));
          setError(
            `Added to ${formatToolList(addedSoFarRef.current.map((a) => a.tool))}, but ${TOOL_LABEL[item.tool]} failed: ${errorText(e)}`,
          );
        } else {
          setError(`${TOOL_LABEL[item.tool]} failed: ${errorText(e)}`);
        }
        setBusy(false);
        return;
      }
    }

    // Recorded before the sign-in, which can take minutes: closing Central then loses nothing.
    await onRecord?.(addedSoFarRef.current).catch(() => {});

    let checkSkipped = false;
    // A plugin can bring its own online server or ChatGPT app. Known only once it is installed (T-214).
    if (option.runs === "plugin") {
      setChecking(true);
      const skipped = new Promise<null>((resolve) => (skipCheckRef.current = () => resolve(null)));
      // When a check fails, the sign-in below runs into the same thing and its card says why.
      const states = await Promise.race([
        skipped,
        Promise.all(applied.map((s) => api.pluginSignInState(s.tool, s.name).catch(() => "needed" as const))),
      ]);
      skipCheckRef.current = null;
      checkSkipped = states === null;
      applied.forEach((s, i) => (s.signIn = states?.[i] ?? "needed"));
      setChecking(false);
      if (applied.some((s) => s.signIn !== "notNeeded")) await onRecord?.(addedSoFarRef.current).catch(() => {});
    }

    if (option.runs !== "local" && !phone && !checkSkipped) {
      for (const server of applied.filter((s) => s.signIn === "needed")) {
        setSigningInTool(server.tool);
        setSkipping(false);
        skippedRef.current = false;
        try {
          server.signIn = await api.signInExtension(server.tool, server.name);
        } catch {
          // A failed or skipped sign-in never undoes the add; keep it as "needed".
          server.signIn = "needed";
        }
      }
      setSigningInTool(null);
    }

    // One start is enough for all ticked tools: they run the same command on this PC.
    if (option.runs === "local" && !phone && applied.length > 0) {
      setTrying(true);
      setSkipping(false);
      let failed: string | null = null;
      try {
        await api.tryExtension(applied[0].tool, applied[0].name);
      } catch (e) {
        failed = skippedRef.current ? null : errorText(e);
      }
      skippedRef.current = false;
      setTrying(false);
      if (failed) {
        setTryFailed(failed);
        setBusy(false);
        return;
      }
    }

    if (onRecord) {
      try {
        await onRecord(addedSoFarRef.current);
      } catch (e) {
        setError(errorText(e));
        setBusy(false);
        return;
      }
    }

    finish();
  }

  /** Closes the dialog and lets the chat, or Discover, go on with what was added. */
  function finish() {
    const doneAdded = [...addedSoFarRef.current];
    setValues({});
    setBusy(false);
    onClose();
    onDone(doneAdded);
  }

  if (!option) return null;

  const hasSource = isSafeHttpsUrl(entry.sourceUrl);
  const hasHomepage = isSafeHttpsUrl(entry.homepage) && entry.homepage !== entry.sourceUrl;
  const nFiles = selectedTools.length;

  return (
    <Dialog
      open
      onClose={handleClose}
      closeDisabled={busy}
      title={`Add ${entry.title}`}
      description={entry.id.startsWith("own:") ? "Pasted by you" : `${trust.publisherPrefix} ${entry.publisher}`}
      size="md"
      footer={
        <>
          <Button size="sm" onClick={handleClose} disabled={busy}>
            {tryFailed ? "Close" : "Cancel"}
          </Button>
          {tryFailed ? (
            <Button variant="primary" size="sm" onClick={finish}>
              Use it anyway
            </Button>
          ) : (
            <Button
              variant="primary"
              size="sm"
              onClick={() => void handleAdd()}
              busy={busy}
              disabled={selectedTools.length === 0}
            >
              {signingInTool
                ? "Waiting for sign-in"
                : trying
                  ? "Starting it"
                  : busy
                    ? "Adding"
                    : addButtonLabel(option, phone, entry.trust)}
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {entry.trust === "unreviewed" && (
          <Callout tone="warning">
            <div className="font-medium">Nobody has reviewed this one</div>
            <div>
              {option.runs === "online"
                ? "It gets everything your chats send it."
                : "It runs on your PC with the same access to files and the internet as you."}
            </div>
          </Callout>
        )}

        {entry.options.length > 1 && (
          <div className="flex flex-col gap-1.5">
            <div className="text-[12px] text-text-secondary">How it runs</div>
            <div className="overflow-x-auto">
              <Segmented
                aria-label="How it runs"
                size="sm"
                value={option.id}
                onChange={handleOptionChange}
                options={optLabels.map((o) => ({ value: o.id, label: o.label }))}
              />
            </div>
          </div>
        )}

        <div className="flex flex-col gap-2">
          <div className="text-[12px] text-text-secondary">Use it in</div>
          {tool && !chatSupported && (
            <Callout tone="info">
              {TOOL_LABEL[tool]} isn't supported by this extension. You can still add it to another tool.
            </Callout>
          )}
          <div className="flex flex-wrap gap-x-4 gap-y-2">
            {choices.map((c) => (
              <div key={c.tool} className="flex flex-col gap-0.5">
                <Checkbox
                  checked={selectedTools.includes(c.tool)}
                  disabled={c.disabled || busy}
                  onChange={(checked) => toggleTool(c.tool, checked)}
                  label={
                    <span className="inline-flex items-center gap-1.5">
                      <ProviderMark provider={toolProvider(c.tool)} size="sm" />
                      <span>{c.label}</span>
                    </span>
                  }
                />
                {c.reason && <span className="pl-6 text-[11px] text-text-muted">{c.reason}</span>}
              </div>
            ))}
          </div>
          {option.runs === "online" && (
            <p className="text-[11px] text-text-muted">
              Tick others to use it there too. Each may ask you to sign in once.
            </p>
          )}
        </div>

        {option.runs === "local" && entry.trust !== "unreviewed" && (
          <Callout tone="warning">It runs on your PC with the same access to files and the internet as you.</Callout>
        )}

        <div className="flex flex-col gap-1.5">
          <div className="text-[12px] text-text-secondary">
            {option.runs === "online" ? "Connects to" : "Runs this command"}
          </div>
          <div className="rounded-lg border border-line bg-surface-sunk px-3 py-2 font-mono text-[12px] break-all whitespace-pre-wrap text-text">
            {option.shown}
          </div>
          {option.runs === "local" && option.version && (
            <p className="text-[11px] text-text-muted">
              Fixed to version {option.version}. Central doesn't update it by itself.
            </p>
          )}
          {option.runs === "local" && !option.version && (
            <p className="text-[11px] text-text-muted">Not fixed to a version, so it can change by itself.</p>
          )}
          {option.runs === "online" && (
            <p className="text-[11px] text-text-muted">
              It gets what your chats send it, and what you allow when you sign in.
            </p>
          )}
        </div>

        {option.inputs.length > 0 && (
          <div className="flex flex-col gap-3">
            {option.inputs.map((inp) => {
              const label = `${inp.label}${inp.required ? " (required)" : ""}`;
              const hint = [
                inp.description?.replace(/[^.!?)]$/, "$&."),
                inp.secret
                  ? tool
                    ? "Saved in the config of each tool you pick. The chat never shows it."
                    : "Saved in the config of each tool you pick."
                  : null,
              ]
                .filter(Boolean)
                .join(" ");
              if (inp.choices.length > 0) {
                return (
                  <FormField key={inp.key} label={label} hint={hint || undefined} error={fieldErrors[inp.key]}>
                    {(control) => (
                      <select
                        {...control}
                        value={values[inp.key] ?? inp.default ?? ""}
                        disabled={busy}
                        onChange={(e) => setValue(inp.key, e.target.value)}
                        className={inputClass()}
                      >
                        {!inp.required && <option value="">Choose one</option>}
                        {inp.choices.map((ch) => (
                          <option key={ch} value={ch}>
                            {ch}
                          </option>
                        ))}
                      </select>
                    )}
                  </FormField>
                );
              }
              return (
                <Field
                  key={inp.key}
                  label={label}
                  hint={hint || undefined}
                  error={fieldErrors[inp.key]}
                  type={inp.secret ? "password" : "text"}
                  {...exactText}
                  placeholder={inp.default ?? undefined}
                  value={values[inp.key] ?? ""}
                  disabled={busy}
                  onChange={(e) => setValue(inp.key, e.target.value)}
                />
              );
            })}
          </div>
        )}

        {option.runs === "plugin" ? (
          <p className="text-[12px] text-text-muted">
            {option.tools.map((t) => TOOL_LABEL[t]).join(", ")} runs this command itself. Undo isn't available;
            uninstall it in Extensions.
          </p>
        ) : (
          <div className="flex flex-col gap-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-start gap-2 text-[12px] text-text-secondary">
                <Icon name="file" size={14} className="mt-0.5 shrink-0 text-text-muted" />
                <span>
                  {nFiles} {nFiles === 1 ? "config file changes" : "config files change"}. Each is backed up first, and
                  you can undo.
                </span>
              </div>
              <Button
                variant="ghost"
                size="sm"
                className="-mx-2.75"
                busy={loadingChanges}
                disabled={busy || nFiles === 0}
                onClick={() => void toggleShowChanges()}
              >
                {showChanges ? "Hide changes" : "Show changes"}
              </Button>
            </div>
            {showChanges && previewPlans.length > 0 && (
              <div className="flex flex-col gap-3">
                {previewPlans.map(({ tool, plan }) => (
                  <div key={tool}>
                    <div className="text-[11px] font-medium text-text-secondary">{TOOL_LABEL[tool]}</div>
                    {plan.files.map((f) => (
                      <div key={f} className="font-mono text-[11px] break-all text-text-muted">
                        {f}
                      </div>
                    ))}
                    <DiffBlock diff={plan.diff} showMaskNote={false} />
                  </div>
                ))}
                <p className="text-[11px] text-text-muted">Env and header values are hidden: ••••• means unchanged.</p>
              </div>
            )}
          </div>
        )}

        {(hasSource || hasHomepage) && (
          <div className="-ml-2.75 flex flex-wrap items-center gap-2">
            {hasSource && (
              <Button
                variant="ghost"
                size="sm"
                icon="external"
                disabled={busy}
                onClick={() => openExternal(() => openLink(entry.sourceUrl ?? undefined))}
              >
                Open source code
              </Button>
            )}
            {hasHomepage && (
              <Button
                variant="ghost"
                size="sm"
                icon="external"
                disabled={busy}
                onClick={() => openExternal(() => openLink(entry.homepage ?? undefined))}
              >
                Open homepage
              </Button>
            )}
          </div>
        )}

        {tryFailed && (
          <Callout tone="danger">
            <p role="alert">{entry.title} was added, but it didn't start.</p>
            <p className="mt-1 wrap-anywhere">{tryFailed}</p>
            <p className="mt-1">
              {tool ? "You can undo it on its card in the chat." : "You can remove it under Installed."}
            </p>
          </Callout>
        )}

        {checking && (
          <div
            role="status"
            aria-live="polite"
            className="flex flex-wrap items-center justify-between gap-2 text-[12px] text-text-secondary"
          >
            <span className="flex min-w-0 items-center gap-2">
              <Spinner size={14} />
              Checking whether {entry.title} needs a sign-in
            </span>
            <Button variant="ghost" size="sm" onClick={() => skipCheckRef.current?.()}>
              Skip for now
            </Button>
          </div>
        )}

        {(signingInTool || trying) && (
          <div
            role="status"
            aria-live="polite"
            className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line bg-surface-card px-3 py-2.5"
          >
            <div className="flex min-w-0 items-center gap-2 text-[12px] text-text">
              <Spinner size={14} />
              <span>
                {signingInTool
                  ? signInWaitText(entry.title, signingInTool, option.runs === "plugin")
                  : `Starting ${entry.title} for the first time. Its download can take a minute.`}
              </span>
            </div>
            <Button
              variant="ghost"
              size="sm"
              disabled={skipping}
              onClick={() => {
                setSkipping(true);
                skippedRef.current = true;
                api.cancelSignIn().catch(() => {});
              }}
            >
              Skip for now
            </Button>
          </div>
        )}

        {phone && option.runs === "online" && (
          <p className="text-[11px] text-text-muted">Finish signing in on your PC.</p>
        )}

        {error && (
          <p role="alert" className="text-[12px] text-danger">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}
