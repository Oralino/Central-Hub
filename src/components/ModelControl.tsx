import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { ChatTool, Effort, Engine, LocalSource, LocalSourceId, ModelCatalog, ModelFamily } from "../chats/api";
import {
  CTX_CHOICES,
  KEEP_ALIVE_CHOICES,
  ctxLabel,
  parseCtx,
  setModelOption,
  useModelOptions,
  type KeepAlive,
} from "../chats/modelOptions";
import { api as systemApi } from "../system/client";
import type { MemorySnapshot, ModelNeed } from "../system/api";
import { Button, Chip, Icon, Menu, MenuFlyout, MenuNote, Segmented, Toggle, inputClass, useMenuClose } from "../ui";
import { EFFORT_LABEL, ENGINE_LABEL, fitEffort, sameModelId, type ModelPick } from "./NewChatControls";

// The model button and its menu (T-089, mockup scenes 9 and 9b): a Claude tab and a Local tab on a
// rounded switch, options for the chosen model under the list. It sits right of the message box, next
// to Send. Picking a model keeps the menu open so the options under it can be set; Esc or a click
// outside closes it.

const CLAUDE_BLURB: Record<string, string> = {
  fable: "Most capable. Deep research and the hardest problems.",
  opus: "Hard problems and big refactors.",
  sonnet: "Everyday work. Fast and capable.",
  haiku: "Quick and cheap. Simple jobs.",
  opusplan: "Opus plans in Plan mode, Sonnet writes the code. Outside Plan mode it runs as Sonnet.",
};

/** The order the Local tab lists providers in. */
const LOCAL_ORDER: LocalSourceId[] = ["ollama", "freellm", "anthropic", "openai", "strata"];
const PAID: LocalSourceId[] = ["anthropic", "openai"];
const FLYOUT_WIDTH = 288;
const MENU_WIDTH = 400;

export const OPEN_SETTINGS_EVENT = "hub:open-settings";

/** Asks App to open Settings on a section (for "Add key"). */
export const openSettings = (section: string) =>
  window.dispatchEvent(new CustomEvent<string>(OPEN_SETTINGS_EVENT, { detail: section }));

type Flyout = { kind: "source"; id: LocalSourceId } | { kind: "more" };

/** One line of a provider's status, and whether it is usable. */
function sourceStatus(s: LocalSource): { on: boolean; text: string } {
  const on = s.models.length > 0;
  if (!on) {
    const why = s.note ?? "Not available.";
    return { on, text: PAID.includes(s.id) ? why.replace(/^No key saved\..*/, "no key saved") : why };
  }
  if (PAID.includes(s.id)) return { on, text: "per token · key saved" };
  if (s.id === "freellm") return { on, text: "free · hosted" };
  return { on, text: s.id === "ollama" ? "running · free, on this PC" : "installed · free, on this PC" };
}

export interface ModelControlProps {
  catalog: ModelCatalog | null;
  catalogError?: string | null;
  /** Called each time the menu opens, to refresh the lists. */
  onOpen?: () => void;
  /** The model that would be used for the next message (a pending switch counts). */
  value: ModelPick | null;
  /** The chat's present model, for "current". */
  currentTarget?: ModelPick | null;
  /** Text for the button; the picked family's label when absent. */
  triggerLabel?: string;
  effort: Effort | null;
  onEffort: (e: Effort) => void;
  engine: Engine | null;
  onEngine: (e: Engine) => void;
  onPickModel: (tool: ChatTool, family: ModelFamily) => void;
  onPickLocal: (sourceId: LocalSourceId, family: ModelFamily) => void;
  /** Shown at the bottom of the menu (the model switch's "Carry this chat over as"). */
  footer?: ReactNode;
  /** "Check again" on a provider that is off: read the lists afresh. */
  onRecheck?: () => void;
  triggerRef?: React.RefObject<HTMLButtonElement | null>;
}

function familyOf(catalog: ModelCatalog | null, pick: ModelPick | null): ModelFamily | null {
  if (!catalog || !pick || !pick.model) return null;
  const list = pick.source
    ? (catalog.local.find((s) => s.id === pick.source)?.models ?? [])
    : pick.tool === "claudeCode"
      ? catalog.claudeInstalled
        ? catalog.claude
        : []
      : pick.tool === "antigravity"
        ? catalog.antigravity
        : [];
  return list.find((f) => sameModelId(f.id, pick.model)) ?? null;
}

export function ModelControl(props: ModelControlProps) {
  const { catalog, catalogError, value, triggerLabel, effort, footer, triggerRef } = props;
  const family = familyOf(catalog, value);
  const source = value?.source ? (catalog?.local.find((s) => s.id === value.source) ?? null) : null;
  const [tab, setTab] = useState<"claude" | "local">(value?.source ? "local" : "claude");
  const [flyout, setFlyout] = useState<Flyout | null>(null);
  const [flyAnchor, setFlyAnchor] = useState<HTMLElement | null>(null);
  const [query, setQuery] = useState("");

  const baseLabel = triggerLabel ?? (family ? family.label : catalog ? "Pick a model" : "Models…");
  const label = source
    ? `${baseLabel.replace(/ via .*$/, "")} · ${source.label.replace("FreeLLMAPI", "FreeLLM")}`
    : family && family.efforts.length > 0 && effort
      ? `${baseLabel} · ${EFFORT_LABEL[effort]}`
      : baseLabel;

  const openFlyout = (f: Flyout | null, el?: HTMLElement) => {
    // Closing the list while the keyboard is inside it: focus goes back to its row, or Esc and the
    // arrows would stop reaching the menu.
    if (!f && flyAnchor) {
      const active = document.activeElement;
      if (active instanceof HTMLElement && active.closest('[role="group"]')) {
        flyAnchor.querySelector<HTMLElement>("button")?.focus();
      }
    }
    setFlyout(f);
    setFlyAnchor(f ? (el ?? null) : null);
  };

  return (
    <Menu
      label="Model"
      placement="top-end"
      trapTab
      width={MENU_WIDTH}
      reserveRight={flyout ? FLYOUT_WIDTH + 6 : 0}
      onOpen={() => {
        setTab(value?.source ? "local" : "claude");
        setFlyout(null);
        setFlyAnchor(null);
        setQuery("");
        props.onOpen?.();
      }}
      trigger={(trigger) => (
        <Button
          {...trigger}
          ref={(el) => {
            trigger.ref(el);
            if (triggerRef) triggerRef.current = el;
          }}
          variant="ghost"
          size="lg"
          aria-label={`Model: ${label}`}
          className="max-w-64 min-w-0"
        >
          <span className="truncate">{label}</span>
          <Icon name="chev-d" size={12} className="shrink-0 text-text-muted" />
        </Button>
      )}
    >
      <div className="p-1 pb-1.5">
        <Segmented
          fill
          aria-label="Model source"
          value={tab}
          onChange={(t) => {
            setTab(t);
            openFlyout(null);
          }}
          options={[
            { value: "claude", label: "Claude" },
            { value: "local", label: "Local" },
          ]}
        />
      </div>
      {!catalog ? (
        <MenuNote>{catalogError ?? "Reading the model list…"}</MenuNote>
      ) : tab === "claude" ? (
        <ClaudeTab
          {...props}
          catalog={catalog}
          family={family}
          flyout={flyout}
          flyAnchor={flyAnchor}
          openFlyout={openFlyout}
        />
      ) : (
        <LocalTab
          {...props}
          catalog={catalog}
          family={family}
          source={source}
          flyout={flyout}
          flyAnchor={flyAnchor}
          openFlyout={openFlyout}
          query={query}
          setQuery={setQuery}
        />
      )}
      {footer}
    </Menu>
  );
}

/** Puts the keyboard focus on the first item of the flyout a row just opened. */
function focusFlyout(row: HTMLElement) {
  requestAnimationFrame(() =>
    requestAnimationFrame(() =>
      row
        .closest<HTMLElement>('[role="menu"]')
        ?.querySelector<HTMLElement>('[role="group"] [role^="menuitem"]')
        ?.focus(),
    ),
  );
}

/** A two-line list row: name and what it is for, a check when picked. */
function ModelRow({
  title,
  description,
  hint,
  checked,
  disabled,
  chevron,
  action,
  onSelect,
  onHover,
  rowRef,
}: {
  title: string;
  description?: string;
  hint?: ReactNode;
  checked?: boolean;
  disabled?: boolean;
  chevron?: boolean;
  action?: ReactNode;
  onSelect?: () => void;
  onHover?: (el: HTMLElement) => void;
  rowRef?: (el: HTMLElement | null) => void;
}) {
  return (
    <div
      ref={rowRef}
      onMouseEnter={(e) => onHover?.(e.currentTarget)}
      className={`flex items-center gap-2 rounded-md px-2 py-1.5 ${disabled ? "" : "hover:bg-surface-raised"}`}
    >
      <button
        type="button"
        role={checked === undefined ? "menuitem" : "menuitemradio"}
        aria-checked={checked}
        aria-disabled={disabled || undefined}
        tabIndex={-1}
        onClick={(e) => {
          if (disabled) return;
          // A row that opens a list (a provider, "More models") opens it on click and Enter too, and
          // moves focus into it: hovering is not the only way in.
          if (chevron && onHover) {
            const row = e.currentTarget.parentElement as HTMLElement;
            onHover(row);
            focusFlyout(row);
          } else onSelect?.();
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowRight" && onHover && chevron) {
            e.preventDefault();
            e.stopPropagation();
            const row = e.currentTarget.parentElement as HTMLElement;
            onHover(row);
            focusFlyout(row);
          }
        }}
        className={`flex min-w-0 flex-1 items-center gap-2 rounded-sm text-left outline-none focus-visible:shadow-focus ${
          disabled ? "cursor-default text-text-muted" : "text-text"
        }`}
      >
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[13px] font-medium">{title}</span>
          {description && <span className="block text-[12px] text-text-muted">{description}</span>}
        </span>
        {hint && <span className="shrink-0 text-[12px] text-text-muted">{hint}</span>}
        {checked && <Icon name="check" size={14} className="shrink-0 text-text-secondary" />}
        {chevron && <Icon name="chev-r" size={12} className="shrink-0 text-text-muted" />}
      </button>
      {action}
    </div>
  );
}

function OptionsTitle({ children }: { children: ReactNode }) {
  return <p className="px-2 pt-2 pb-1 text-[11px] text-text-muted">{children}</p>;
}

function ClaudeTab({
  catalog,
  family,
  value,
  currentTarget,
  effort,
  onEffort,
  onPickModel,
  flyout,
  flyAnchor,
  openFlyout,
}: ModelControlProps & {
  catalog: ModelCatalog;
  family: ModelFamily | null;
  flyout: Flyout | null;
  flyAnchor: HTMLElement | null;
  openFlyout: (f: Flyout | null, el?: HTMLElement) => void;
}) {
  const opts = useModelOptions();
  const inClaude = !!value && !value.source && value.tool === "claudeCode";
  const inAgy = !!value && !value.source && value.tool === "antigravity";
  const effortValue = family ? fitEffort(family, effort) : null;
  if (!catalog.claudeInstalled) return <MenuNote>Claude Code isn't installed.</MenuNote>;
  return (
    <>
      {catalog.claude.map((f) => (
        <ModelRow
          key={f.id}
          title={f.label}
          description={CLAUDE_BLURB[f.id]}
          checked={inClaude && sameModelId(value.model, f.id)}
          hint={
            currentTarget &&
            !currentTarget.source &&
            currentTarget.tool === "claudeCode" &&
            sameModelId(currentTarget.model, f.id) &&
            !(inClaude && sameModelId(value?.model ?? "", f.id))
              ? "current"
              : undefined
          }
          onSelect={() => onPickModel("claudeCode", f)}
          onHover={() => openFlyout(null)}
        />
      ))}
      {family && (inClaude || inAgy) && (
        <>
          <OptionsTitle>Options for {family.label}</OptionsTitle>
          {inClaude && (
            <div className="flex items-center gap-2 px-2 py-1.5 text-[13px]">
              <span className="min-w-0 flex-1">
                <span className="font-medium text-text">Fast mode</span>
                <span className="text-[12px] text-text-muted"> · faster output, higher cost</span>
                {opts.fast && (
                  <span className="block text-[11px] text-text-muted">
                    Claude Code only uses it when extra usage is turned on for your plan.
                  </span>
                )}
              </span>
              <Toggle checked={opts.fast} onChange={(v) => setModelOption({ fast: v })} aria-label="Fast mode" />
            </div>
          )}
          {family.efforts.length > 0 && (
            <div className="px-2 pb-1">
              <p className="pt-1 pb-1.5 text-[11px] text-text-muted">Effort</p>
              <div className="flex flex-wrap gap-1">
                {family.efforts.map((e) => (
                  <Chip key={e} pressed={effortValue === e} onToggle={() => onEffort(e)}>
                    {EFFORT_LABEL[e]}
                  </Chip>
                ))}
              </div>
            </div>
          )}
        </>
      )}
      <div className="mt-1 border-t border-line pt-1">
        <ModelRow
          title="More models"
          description={
            catalog.antigravityError ? catalog.antigravityError : `${catalog.antigravity.length} through Antigravity`
          }
          chevron
          disabled={catalog.antigravity.length === 0}
          onSelect={() => {}}
          onHover={(el) => catalog.antigravity.length > 0 && openFlyout({ kind: "more" }, el)}
        />
      </div>
      {flyout?.kind === "more" && flyAnchor && (
        <MenuFlyout anchor={flyAnchor} width={FLYOUT_WIDTH} label="More models">
          <p className="px-2 pt-1.5 pb-1 text-[11px] text-text-muted">
            Antigravity · {catalog.antigravity.length} models
          </p>
          {catalog.antigravity.map((f) => (
            <ModelRow
              key={f.id}
              title={f.label}
              checked={inAgy && sameModelId(value.model, f.id)}
              onSelect={() => onPickModel("antigravity", f)}
            />
          ))}
        </MenuFlyout>
      )}
    </>
  );
}

function LocalTab({
  catalog,
  source,
  value,
  currentTarget,
  engine,
  onEngine,
  onPickLocal,
  onRecheck,
  flyout,
  flyAnchor,
  openFlyout,
  query,
  setQuery,
}: ModelControlProps & {
  catalog: ModelCatalog;
  family: ModelFamily | null;
  source: LocalSource | null;
  flyout: Flyout | null;
  flyAnchor: HTMLElement | null;
  openFlyout: (f: Flyout | null, el?: HTMLElement) => void;
  query: string;
  setQuery: (q: string) => void;
}) {
  const close = useMenuClose();
  const sources = useMemo(
    () =>
      LOCAL_ORDER.map((id) => catalog.local.find((s) => s.id === id)).filter((s): s is LocalSource => s !== undefined),
    [catalog],
  );
  const q = query.trim().toLowerCase();
  const hits = q
    ? sources.flatMap((s) => s.models.filter((m) => m.label.toLowerCase().includes(q)).map((m) => ({ s, m })))
    : [];
  const flySource = flyout?.kind === "source" ? (sources.find((s) => s.id === flyout.id) ?? null) : null;
  const isSelected = (s: LocalSource, m: ModelFamily) => value?.source === s.id && sameModelId(value.model, m.id);
  const isCurrent = (s: LocalSource, m: ModelFamily) =>
    currentTarget?.source === s.id && sameModelId(currentTarget.model, m.id);

  return (
    <>
      <div className="relative px-1 pb-1.5">
        <Icon name="search" size={14} className="pointer-events-none absolute top-[9px] left-3.5 text-text-muted" />
        <input
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            openFlyout(null);
          }}
          onKeyDown={(e) => e.key === "Escape" && query && (e.stopPropagation(), setQuery(""))}
          placeholder="Search all models"
          aria-label="Search all models"
          className={`${inputClass({ size: "sm" })} pl-8`}
        />
      </div>
      {q ? (
        hits.length === 0 ? (
          <MenuNote>No model matches "{query.trim()}".</MenuNote>
        ) : (
          hits.map(({ s, m }) => (
            <ModelRow
              key={`${s.id}:${m.id}`}
              title={m.label}
              description={s.label}
              checked={isSelected(s, m)}
              onSelect={() => onPickLocal(s.id, m)}
            />
          ))
        )
      ) : (
        sources.map((s) => {
          const st = sourceStatus(s);
          return (
            <ModelRow
              key={s.id}
              title={s.label.replace("FreeLLMAPI", "FreeLLM")}
              description={st.text}
              disabled={!st.on}
              chevron={st.on}
              hint={st.on ? `${s.models.length} ${s.models.length === 1 ? "model" : "models"}` : undefined}
              onSelect={() => {}}
              onHover={(el) => openFlyout(st.on ? { kind: "source", id: s.id } : null, el)}
              action={!st.on ? <ProviderAction source={s} close={close} onRecheck={onRecheck} /> : undefined}
            />
          );
        })
      )}
      {flySource && flyAnchor && (
        <MenuFlyout anchor={flyAnchor} width={FLYOUT_WIDTH} label={`${flySource.label} models`}>
          <p className="px-2 pt-1.5 pb-1 text-[11px] text-text-muted">
            {flySource.label} · {flySource.models.length} {flySource.models.length === 1 ? "model" : "models"}
          </p>
          {flySource.models.map((m) => (
            <ModelRow
              key={m.id}
              title={m.label}
              description={flySource.modelDetails?.[m.id]}
              checked={isSelected(flySource, m)}
              hint={isCurrent(flySource, m) && !isSelected(flySource, m) ? "current" : undefined}
              onSelect={() => onPickLocal(flySource.id, m)}
            />
          ))}
        </MenuFlyout>
      )}
      {source && value?.source && (
        <LocalOptions source={source} model={value.model} engine={engine} onEngine={onEngine} />
      )}
    </>
  );
}

/** What a provider that is off offers: a key to add, or a fresh look. */
function ProviderAction({
  source,
  close,
  onRecheck,
}: {
  source: LocalSource;
  close: (() => void) | null;
  onRecheck?: () => void;
}) {
  const paid = PAID.includes(source.id);
  return (
    <button
      type="button"
      role="menuitem"
      tabIndex={-1}
      onClick={() => {
        close?.();
        if (paid) openSettings("providers");
        else onRecheck?.();
      }}
      className="shrink-0 rounded-sm px-1 text-[12px] text-text-secondary underline underline-offset-2 outline-none hover:text-text focus-visible:shadow-focus"
    >
      {paid ? "Add key" : "Check again"}
    </button>
  );
}

/** Options for the chosen local model, pinned under the list. Options it cannot use are not shown. */
function LocalOptions({
  source,
  model,
  engine,
  onEngine,
}: {
  source: LocalSource;
  model: string;
  engine: Engine | null;
  onEngine: (e: Engine) => void;
}) {
  const opts = useModelOptions();
  const isOllama = source.id === "ollama";
  const [custom, setCustom] = useState("");
  const [customBad, setCustomBad] = useState(false);
  const customActive = opts.numCtx !== null && !(CTX_CHOICES as readonly number[]).includes(opts.numCtx);
  const shownEngine = engine ?? source.engines[0] ?? "plain";
  // Ollama takes a context window per request only on the text-only path; Claude Code's
  // requests carry none, so the row is for text-only chats.
  const showCtx = isOllama && shownEngine === "plain";

  const commitCustom = () => {
    if (!custom.trim()) return setCustomBad(false);
    const n = parseCtx(custom);
    setCustomBad(n === null);
    if (n !== null) setModelOption({ numCtx: n });
  };

  return (
    <div className="mt-1 border-t border-line">
      <OptionsTitle>
        Options for {model} · {source.label}
      </OptionsTitle>
      {source.engines.length > 1 && (
        <OptionRow label="Runs as">
          {source.engines.map((e) => (
            <Chip key={e} pressed={shownEngine === e} onToggle={() => onEngine(e)}>
              {e === "plain" ? "Text only" : ENGINE_LABEL[e]}
            </Chip>
          ))}
        </OptionRow>
      )}
      {showCtx && (
        <OptionRow label="Context window">
          <Chip pressed={opts.numCtx === null} onToggle={() => setModelOption({ numCtx: null })}>
            Model default
          </Chip>
          {CTX_CHOICES.map((n) => (
            <Chip key={n} pressed={opts.numCtx === n} onToggle={() => setModelOption({ numCtx: n })}>
              {ctxLabel(n)}
            </Chip>
          ))}
          <input
            value={custom || (customActive ? String(opts.numCtx) : "")}
            onChange={(e) => {
              setCustom(e.target.value);
              setCustomBad(false);
            }}
            onBlur={commitCustom}
            onKeyDown={(e) => e.key === "Enter" && commitCustom()}
            placeholder="custom"
            aria-label="Custom context window in tokens"
            aria-invalid={customBad || undefined}
            className={`${inputClass({ mono: true, size: "sm" })} w-18`}
          />
        </OptionRow>
      )}
      {isOllama && (
        <OptionRow label="Free memory when idle">
          <Chip pressed={opts.keepAlive === null} onToggle={() => setModelOption({ keepAlive: null })}>
            Model default
          </Chip>
          {KEEP_ALIVE_CHOICES.map((k) => (
            <Chip
              key={k.value}
              pressed={opts.keepAlive === k.value}
              onToggle={() => setModelOption({ keepAlive: k.value as KeepAlive })}
            >
              {k.label}
            </Chip>
          ))}
        </OptionRow>
      )}
      {customBad && (
        <p className="px-2 pb-1 text-[11px] text-danger">
          Enter a number of tokens from 2048 up, such as 96k or 100000.
        </p>
      )}
      {isOllama && (
        <p className="px-2 pb-1 text-[11px] text-text-muted">
          {shownEngine === "plain"
            ? "Sent with each reply. Frees memory only when no reply is running. These two settings apply to every chat. Model default leaves the model's and the server's own settings alone."
            : "Claude Code's requests carry no context window: the model keeps its own. Idle time is set after each reply."}
        </p>
      )}
      {(isOllama || source.id === "strata") && <MemoryCheck source={source.id} model={model} />}
    </div>
  );
}

function OptionRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-2 px-2 py-1">
      <span className="w-36 shrink-0 text-[13px] font-medium text-text">{label}</span>
      <div className="flex min-w-0 flex-1 flex-wrap items-center justify-end gap-1">{children}</div>
    </div>
  );
}

/** "Needs about 6 GB of graphics memory; 9.2 GB free." read when the menu shows a local model. */
function MemoryCheck({ source, model }: { source: string; model: string }) {
  const [state, setState] = useState<{ need: ModelNeed | null; mem: MemorySnapshot | null } | "loading">("loading");
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    setState("loading");
    Promise.all([
      systemApi.modelMemoryNeed(source, model).catch(() => null),
      systemApi.systemMemory().catch(() => null),
    ]).then(([need, mem]) => alive.current && setState({ need, mem }));
    return () => {
      alive.current = false;
    };
  }, [source, model]);
  if (state === "loading") return <p className="px-2 pb-1.5 text-[11px] text-text-muted">Checking memory…</p>;
  const { need, mem } = state;
  if (!need || !mem)
    return <p className="px-2 pb-1.5 text-[11px] text-text-muted">Memory check unavailable for this model.</p>;
  const gpuFree = mem.gpus.length > 0 ? mem.gpus.reduce((s, g) => s + g.freeMb, 0) : null;
  const room = need.scope === "graphics" ? gpuFree : (gpuFree ?? 0) + mem.ramFreeMb;
  const needGb = need.bytes / 1_073_741_824;
  const fmt = (mb: number) => `${(mb / 1024).toFixed(1)} GB`;
  const tight = room !== null && need.bytes / 1_048_576 > room;
  return (
    <p className={`flex items-start gap-1.5 px-2 pb-1.5 text-[11px] ${tight ? "text-warning" : "text-text-muted"}`}>
      {tight && <Icon name="alert" size={12} className="mt-px shrink-0" />}
      <span>
        {tight ? "May not fit: needs" : "Needs"} about {needGb.toFixed(1)} GB
        {room === null ? "; no graphics memory reading." : `; ${fmt(room)} free.`}
      </span>
    </p>
  );
}
