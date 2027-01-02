import { BOTTOM_ROW } from "./composer/fitRow";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { ChatTool, Effort, Engine, LocalSource, LocalSourceId, ModelCatalog, ModelFamily } from "../chats/api";
import { matchModel } from "../chats/modelMatch";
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
import {
  Button,
  Chip,
  Icon,
  Menu,
  MenuNote,
  ProviderMark,
  Segmented,
  Toggle,
  inputClass,
  useMenuClose,
  type Provider,
} from "../ui";
import { EFFORT_LABEL, ENGINE_LABEL, fitEffort, type ModelPick } from "./NewChatControls";

// The model button and its menu (T-089, brain/design/mockups/model-menu-proposal.html): a Model tab
// (the hosted coding agents: Claude Code, Antigravity, more later), a Local tab (Ollama, Strata) and an
// API tab (Central API, Anthropic API, OpenAI API; T-096, T-205) on a rounded switch. Each provider is a group that opens in place, one at a time,
// so the card never grows a side panel or changes width. Options for the chosen model sit under the
// list. It sits right of the message box, next to Send. Picking a model keeps the menu open so the
// options can be set; Esc or a click outside closes it.

const CLAUDE_BLURB: Record<string, string> = {
  fable: "Most capable. Deep research and the hardest problems.",
  opus: "Hard problems and big refactors.",
  sonnet: "Everyday work. Fast and capable.",
  haiku: "Quick and cheap. Simple jobs.",
  opusplan: "Opus plans in Plan mode, Sonnet writes the code. Outside Plan mode it runs as Sonnet.",
};

/** The providers each tab lists, in order. Local: runs on this PC. API: reached with a key or a hosted gateway. */
const LOCAL_ORDER: LocalSourceId[] = ["ollama", "strata"];
const API_ORDER: LocalSourceId[] = ["freellm", "anthropic", "openai", "xai"];
const PAID: LocalSourceId[] = ["anthropic", "openai", "xai"];

type Tab = "model" | "local" | "api";

/** The tab that holds the picked model, so the menu opens on it. */
const tabOf = (pick: ModelPick | null): Tab =>
  !pick?.source ? "model" : API_ORDER.includes(pick.source) ? "api" : "local";
const MENU_WIDTH = 400;

/** The logo each local provider shows. */
const SOURCE_MARK: Record<LocalSourceId, Provider> = {
  ollama: "ollama",
  freellm: "freellm",
  anthropic: "anthropicApi",
  openai: "openAi",
  xai: "grokApi",
  strata: "strata",
};

export const OPEN_SETTINGS_EVENT = "hub:open-settings";

/** Asks App to open Settings on a section (for "Add key"). */
export const openSettings = (section: string) =>
  window.dispatchEvent(new CustomEvent<string>(OPEN_SETTINGS_EVENT, { detail: section }));

/** The group that is open: a hosted agent ("claudeCode", "antigravity", "codex", "grok") or a local provider id. */
type GroupId = "claudeCode" | "antigravity" | "codex" | "grok" | LocalSourceId;

/** One line of a provider's status, and whether it is usable. */
function sourceStatus(s: LocalSource): { on: boolean; text: string } {
  const on = s.models.length > 0;
  if (!on) {
    const why = s.note ?? "Not available.";
    return { on, text: PAID.includes(s.id) ? why.replace(/^No key saved\..*/, "no key saved") : why };
  }
  if (PAID.includes(s.id)) return { on, text: "per token, key saved" };
  if (s.id === "freellm") return { on, text: s.hint };
  return { on, text: s.id === "ollama" ? "running, free on this PC" : "installed, free on this PC" };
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
        : pick.tool === "codex"
          ? catalog.codex
          : pick.tool === "grok"
            ? catalog.grok
            : [];
  return matchModel(list, pick.model);
}

/** The group that holds the picked model, so the menu opens with it showing. */
function groupOf(pick: ModelPick | null): GroupId {
  if (pick?.source) return pick.source;
  return pick?.tool === "antigravity" || pick?.tool === "codex" || pick?.tool === "grok" ? pick.tool : "claudeCode";
}

export function ModelControl(props: ModelControlProps) {
  const { catalog, catalogError, value, triggerLabel, effort, footer, triggerRef } = props;
  const family = familyOf(catalog, value);
  const source = value?.source ? (catalog?.local.find((s) => s.id === value.source) ?? null) : null;
  const [tab, setTab] = useState<Tab>(tabOf(value));
  const [open, setOpen] = useState<GroupId | null>(groupOf(value));
  const [query, setQuery] = useState("");

  const baseLabel = triggerLabel ?? (family ? family.label : catalog ? "Pick a model" : "Models…");
  // The label is the model, then what qualifies it (a local source, or the effort). The chat box's
  // bottom row (composer/fitRow.ts) drops the second part first, then shows only an icon.
  const qualifier = source ? source.label : family && family.efforts.length > 0 && effort ? EFFORT_LABEL[effort] : null;
  // A label that already names the level the qualifier adds ("Gemini 4 Neon (Medium)", T-112) drops it; agy
  // writes some levels its own way ("XHigh" for "Extra high"), so they compare without case or spaces.
  const flat = (t: string) => t.toLowerCase().replace(/\s+/g, "");
  const levelInLabel = !source && qualifier && effort ? / \(([^)]+)\)$/.exec(baseLabel) : null;
  const named =
    levelInLabel && [flat(qualifier ?? ""), effort ?? ""].includes(flat(levelInLabel[1]))
      ? baseLabel.slice(0, levelInLabel.index)
      : baseLabel;
  const main = source ? baseLabel.replace(/ via .*$/, "") : named;
  const label = qualifier ? `${main} (${qualifier})` : main;

  /** Opens a group (closing the one that was open), or closes it when it is the open one. */
  const toggle = (id: GroupId) => setOpen((cur) => (cur === id ? null : id));

  return (
    <Menu
      label="Model"
      placement="top-end"
      trapTab
      width={MENU_WIDTH}
      onOpen={() => {
        setTab(tabOf(value));
        setOpen(groupOf(value));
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
          tooltip={`Model: ${label}`}
          className="max-w-64 min-w-0"
        >
          <span data-fit-only={`${BOTTOM_ROW.modelIcon}-${BOTTOM_ROW.modelIcon}`} style={{ display: "none" }}>
            <Icon name="sparkle" size={17} />
          </span>
          <span className="flex min-w-0 items-baseline" data-fit-hide={BOTTOM_ROW.modelIcon}>
            <span className="truncate">{main}</span>
            {qualifier && (
              <span className="shrink-0 whitespace-pre" data-fit-hide={BOTTOM_ROW.effort}>{` (${qualifier})`}</span>
            )}
          </span>
          <span className="inline-flex shrink-0" data-fit-hide={BOTTOM_ROW.modelIcon}>
            <Icon name="chev-d" size={12} className="text-text-muted" />
          </span>
        </Button>
      )}
    >
      <div className="sticky top-0 z-10 bg-surface-overlay p-1 pb-1.5">
        <Segmented
          fill
          aria-label="Model source"
          value={tab}
          onChange={setTab}
          options={[
            { value: "model", label: "Model" },
            { value: "local", label: "Local" },
            { value: "api", label: "API" },
          ]}
        />
      </div>
      {!catalog ? (
        <MenuNote>{catalogError ?? "Reading the model list…"}</MenuNote>
      ) : tab === "model" ? (
        <ModelTab {...props} catalog={catalog} family={family} open={open} toggle={toggle} />
      ) : (
        <LocalTab
          {...props}
          order={tab === "api" ? API_ORDER : LOCAL_ORDER}
          catalog={catalog}
          source={source}
          open={open}
          toggle={toggle}
          query={query}
          setQuery={setQuery}
        />
      )}
      {footer}
    </Menu>
  );
}

/**
 * A provider as a group that opens in place (the mockup's accordion): a header row with the logo, a
 * line of status and a chevron, and its models indented under it. Hover only highlights; a click,
 * Enter or ArrowRight opens it, ArrowLeft closes it. Used by both tabs; replaces the old side flyout
 * that shifted the whole card.
 */
function ProviderGroup({
  provider,
  title,
  subtitle,
  hint,
  open,
  checked,
  disabled,
  action,
  onToggle,
  children,
}: {
  provider: Provider;
  title: string;
  subtitle?: string;
  /** Short text before the chevron: a model count, or "current". */
  hint?: ReactNode;
  open: boolean;
  /** Set for a provider with one model (Central API): the row itself picks it, with a check when picked. */
  checked?: boolean;
  /** A provider that is off: no chevron, no list, the action (Add key) instead. */
  disabled?: boolean;
  action?: ReactNode;
  onToggle: () => void;
  children?: ReactNode;
}) {
  return (
    <div
      role="group"
      aria-label={title}
      onKeyDown={(e) => {
        const head = e.currentTarget.querySelector<HTMLElement>("[data-group-head]");
        const onHead = e.target === head;
        if (e.key === "ArrowRight" && onHead && !disabled) {
          e.preventDefault();
          if (checked !== undefined) return;
          if (!open) onToggle();
          else e.currentTarget.querySelector<HTMLElement>('[data-group-body] [role^="menuitem"]')?.focus();
        } else if (e.key === "ArrowLeft" && open && !disabled) {
          e.preventDefault();
          e.stopPropagation();
          head?.focus();
          onToggle();
        }
      }}
    >
      <div
        className={`flex items-center gap-2.5 rounded-md px-2 py-1.5 ${
          disabled ? "" : open ? "bg-surface-raised" : "hover:bg-surface-raised"
        }`}
      >
        <button
          type="button"
          role={checked === undefined ? "menuitem" : "menuitemradio"}
          data-group-head
          aria-checked={checked}
          aria-expanded={disabled || checked !== undefined ? undefined : open}
          aria-disabled={disabled || undefined}
          tabIndex={-1}
          onClick={() => !disabled && onToggle()}
          className={`flex min-w-0 flex-1 items-center gap-2.5 rounded-sm text-left outline-none focus-visible:shadow-focus ${
            disabled ? "cursor-default opacity-60" : ""
          }`}
        >
          <ProviderMark provider={provider} />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-[13px] font-medium text-text">{title}</span>
            {subtitle && <span className="block text-[12px] text-text-muted">{subtitle}</span>}
          </span>
          {!disabled && hint && <span className="shrink-0 text-[12px] text-text-muted">{hint}</span>}
          {checked && <Icon name="check" size={14} className="shrink-0 text-text" />}
          {!disabled && checked === undefined && (
            <Icon
              name="chev-r"
              size={12}
              className={`shrink-0 text-text-muted transition-transform ${open ? "rotate-90" : ""}`}
            />
          )}
        </button>
        {action}
      </div>
      {open && !disabled && (
        <div data-group-body className="mt-0.5 mb-1 ml-5.5 border-l border-line pl-2.5">
          {children}
        </div>
      )}
    </div>
  );
}

/** A two-line list row: name and what it is for, a check when picked. */
function ModelRow({
  title,
  description,
  hint,
  checked,
  onSelect,
}: {
  title: string;
  description?: string;
  hint?: ReactNode;
  checked?: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      role="menuitemradio"
      aria-checked={!!checked}
      tabIndex={-1}
      onClick={onSelect}
      className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-text outline-none hover:bg-surface-raised focus-visible:shadow-focus"
    >
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[13px] font-medium">{title}</span>
        {description && <span className="block text-[12px] text-text-muted">{description}</span>}
      </span>
      {hint && <span className="shrink-0 text-[12px] text-text-muted">{hint}</span>}
      {checked && <Icon name="check" size={14} className="shrink-0 text-text-secondary" />}
    </button>
  );
}

function OptionsTitle({ children }: { children: ReactNode }) {
  return <p className="px-2 pt-2 pb-1 text-[11px] text-text-muted">{children}</p>;
}

/** "N models", or "1 model". */
const countLabel = (n: number) => `${n} ${n === 1 ? "model" : "models"}`;

/** The Model tab: Claude Code, Antigravity, Codex and Grok groups, then options for the picked model. */
function ModelTab({
  catalog,
  family,
  value,
  currentTarget,
  effort,
  onEffort,
  onPickModel,
  open,
  toggle,
}: ModelControlProps & {
  catalog: ModelCatalog;
  family: ModelFamily | null;
  open: GroupId | null;
  toggle: (id: GroupId) => void;
}) {
  const opts = useModelOptions();
  const inClaude = !!value && !value.source && value.tool === "claudeCode";
  const inAgy = !!value && !value.source && value.tool === "antigravity";
  const inCodex = !!value && !value.source && value.tool === "codex";
  const inGrok = !!value && !value.source && value.tool === "grok";
  const effortValue = family ? fitEffort(family, effort) : null;
  // The row each model is shown on, so only one row is ever checked.
  const claudeRow = inClaude ? matchModel(catalog.claude, value.model)?.id : undefined;
  const agyRow = inAgy ? matchModel(catalog.antigravity, value.model)?.id : undefined;
  const codexRow = inCodex ? matchModel(catalog.codex, value.model)?.id : undefined;
  const grokRow = inGrok ? matchModel(catalog.grok, value.model)?.id : undefined;
  const currentRow =
    currentTarget && !currentTarget.source && currentTarget.tool === "claudeCode"
      ? matchModel(catalog.claude, currentTarget.model)?.id
      : undefined;
  return (
    <>
      <ProviderGroup
        provider="claudeCode"
        title="Claude Code"
        subtitle={catalog.claudeInstalled ? countLabel(catalog.claude.length) : "Claude Code isn't installed."}
        hint={open !== "claudeCode" && inClaude ? "current" : undefined}
        open={open === "claudeCode"}
        disabled={!catalog.claudeInstalled}
        onToggle={() => toggle("claudeCode")}
      >
        {catalog.claude.map((f) => (
          <ModelRow
            key={f.id}
            title={f.label}
            description={CLAUDE_BLURB[f.id]}
            checked={f.id === claudeRow}
            hint={f.id === currentRow && currentRow !== claudeRow ? "current" : undefined}
            onSelect={() => onPickModel("claudeCode", f)}
          />
        ))}
      </ProviderGroup>
      <ProviderGroup
        provider="antigravity"
        title="Antigravity"
        subtitle={catalog.antigravityError ?? countLabel(catalog.antigravity.length)}
        hint={open !== "antigravity" && inAgy ? "current" : undefined}
        open={open === "antigravity"}
        disabled={catalog.antigravity.length === 0}
        onToggle={() => toggle("antigravity")}
      >
        {catalog.antigravity.map((f) => (
          <ModelRow
            key={f.id}
            title={f.label}
            checked={f.id === agyRow}
            onSelect={() => onPickModel("antigravity", f)}
          />
        ))}
      </ProviderGroup>
      <ProviderGroup
        provider="codex"
        title="Codex"
        subtitle={catalog.codexError ?? countLabel(catalog.codex.length)}
        hint={open !== "codex" && inCodex ? "current" : undefined}
        open={open === "codex"}
        disabled={catalog.codex.length === 0}
        onToggle={() => toggle("codex")}
      >
        {catalog.codex.map((f) => (
          <ModelRow key={f.id} title={f.label} checked={f.id === codexRow} onSelect={() => onPickModel("codex", f)} />
        ))}
      </ProviderGroup>
      <ProviderGroup
        provider="grok"
        title="Grok"
        subtitle={catalog.grokError ?? countLabel(catalog.grok.length)}
        hint={open !== "grok" && inGrok ? "current" : undefined}
        open={open === "grok"}
        disabled={catalog.grok.length === 0}
        onToggle={() => toggle("grok")}
      >
        {catalog.grok.map((f) => (
          <ModelRow key={f.id} title={f.label} checked={f.id === grokRow} onSelect={() => onPickModel("grok", f)} />
        ))}
      </ProviderGroup>
      {family && (inClaude || ((inAgy || inCodex || inGrok) && family.efforts.length > 0)) && (
        <div className="sticky bottom-0 mt-1 border-t border-line bg-surface-overlay">
          <OptionsTitle>Options for {family.label}</OptionsTitle>
          {inClaude && (
            <div className="flex items-center gap-2 px-2 py-1.5 text-[13px]">
              <span className="min-w-0 flex-1">
                <span className="font-medium text-text">Fast mode</span>
                <span className="text-[12px] text-text-muted"> (faster output, higher cost)</span>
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
        </div>
      )}
    </>
  );
}

/** The Local and API tabs: a search box, one group per provider in `order`, then options for the picked model. */
function LocalTab({
  order,
  catalog,
  source,
  value,
  currentTarget,
  engine,
  onEngine,
  onPickLocal,
  onRecheck,
  open,
  toggle,
  query,
  setQuery,
}: ModelControlProps & {
  order: LocalSourceId[];
  catalog: ModelCatalog;
  source: LocalSource | null;
  open: GroupId | null;
  toggle: (id: GroupId) => void;
  query: string;
  setQuery: (q: string) => void;
}) {
  const close = useMenuClose();
  const sources = useMemo(
    () => order.map((id) => catalog.local.find((s) => s.id === id)).filter((s): s is LocalSource => s !== undefined),
    [catalog, order],
  );
  const q = query.trim().toLowerCase();
  const hits = q
    ? sources.flatMap((s) => s.models.filter((m) => m.label.toLowerCase().includes(q)).map((m) => ({ s, m })))
    : [];
  const isSelected = (s: LocalSource, m: ModelFamily) =>
    value?.source === s.id && matchModel(s.models, value.model)?.id === m.id;
  const isCurrent = (s: LocalSource, m: ModelFamily) =>
    currentTarget?.source === s.id && matchModel(s.models, currentTarget.model)?.id === m.id;

  return (
    <>
      <div className="px-1 pb-1.5">
        <div className="relative">
          <Icon
            name="search"
            size={14}
            className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-text-muted"
          />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && query && (e.stopPropagation(), setQuery(""))}
            placeholder={order === API_ORDER ? "Search API models" : "Search local models"}
            aria-label={order === API_ORDER ? "Search API models" : "Search local models"}
            className={`${inputClass({ size: "sm" })} pl-8`}
          />
        </div>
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
          const only = s.id === "freellm" ? s.models[0] : undefined;
          if (only)
            return (
              <ProviderGroup
                key={s.id}
                provider={SOURCE_MARK[s.id]}
                title={s.label}
                subtitle={st.text}
                hint={isCurrent(s, only) && !isSelected(s, only) ? "current" : undefined}
                open={false}
                checked={isSelected(s, only)}
                onToggle={() => onPickLocal(s.id, only)}
              />
            );
          return (
            <ProviderGroup
              key={s.id}
              provider={SOURCE_MARK[s.id]}
              title={s.label}
              subtitle={st.text}
              hint={countLabel(s.models.length)}
              open={open === s.id}
              disabled={!st.on}
              onToggle={() => toggle(s.id)}
              action={!st.on ? <ProviderAction source={s} close={close} onRecheck={onRecheck} /> : undefined}
            >
              {s.models.map((m) => (
                <ModelRow
                  key={m.id}
                  title={m.label}
                  description={s.modelDetails?.[m.id]}
                  checked={isSelected(s, m)}
                  hint={isCurrent(s, m) && !isSelected(s, m) ? "current" : undefined}
                  onSelect={() => onPickLocal(s.id, m)}
                />
              ))}
            </ProviderGroup>
          );
        })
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
  const inSettings = source.id === "freellm" && /^Not connected|refused the key/.test(source.note ?? "");
  return (
    <button
      type="button"
      role="menuitem"
      tabIndex={-1}
      onClick={() => {
        close?.();
        if (paid || inSettings) openSettings("providers");
        else onRecheck?.();
      }}
      className="shrink-0 rounded-sm px-1 text-[12px] text-text-secondary underline underline-offset-2 outline-none hover:text-text focus-visible:shadow-focus"
    >
      {paid ? "Add key" : inSettings ? "Open settings" : "Check again"}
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
      <OptionsTitle>Options for {source.id === "freellm" ? source.label : `${model} (${source.label})`}</OptionsTitle>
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
        <OptionRow label="Context window" stacked>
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
            className={`${inputClass({ mono: true, size: "sm" })} w-18!`}
          />
        </OptionRow>
      )}
      {isOllama && (
        <OptionRow label="Free memory when idle" stacked>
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

/** One option of a local or API model: its name, then the choices. `stacked` puts them on their own line, for
 * choices that don't fit beside the name (T-224). */
function OptionRow({ label, stacked, children }: { label: string; stacked?: boolean; children: ReactNode }) {
  if (stacked)
    return (
      <div className="px-2 py-1">
        <p className="pb-1.5 text-[13px] font-medium text-text">{label}</p>
        <div className="flex flex-wrap items-center gap-1">{children}</div>
      </div>
    );
  return (
    <div className="flex items-center gap-2 px-2 py-1">
      <span className="shrink-0 text-[13px] font-medium text-text">{label}</span>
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
