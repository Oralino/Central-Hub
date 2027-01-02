import type { Dispatch, RefObject, ReactNode, SetStateAction } from "react";
import type { ChatSummary, ChatTool, Effort, Engine, LocalSourceId, ModelFamily, SwitchTarget } from "../chats/api";
import { fitEffort, type useNewChatPicks } from "./NewChatControls";
import { matchModel } from "../chats/modelMatch";
import type { ModelControlProps } from "./ModelControl";

type NewChat = ReturnType<typeof useNewChatPicks>;

/**
 * What the model button needs from ChatView (T-089): for a new chat the picks, for an open chat the
 * pending model switch or, when nothing is pending, the chat's own model. A change to an open chat's
 * effort or engine becomes a pending switch to the same model, as a model pick does; going back to
 * what the chat runs on takes the pending switch away.
 */
export function buildModelControlProps(a: {
  chat: ChatSummary | null;
  newChat: NewChat;
  /** The level the open chat runs at, when known (T-215). */
  activeEffort: Effort | null;
  pendingSwitch: SwitchTarget | null;
  /** A switch on its way: what the chat runs on from now, though its history can't say so yet (T-215). */
  sentSwitch: SwitchTarget | null;
  setPendingSwitch: Dispatch<SetStateAction<SwitchTarget | null>>;
  activeModel: string;
  activeSource: LocalSourceId | null;
  activeModelLabel: string;
  pendingEngine: Engine | null;
  pickOpenModel: (tool: ChatTool, f: ModelFamily) => void;
  pickOpenLocal: (sourceId: LocalSourceId, f: ModelFamily) => void;
  footer: ReactNode;
  triggerRef: RefObject<HTMLButtonElement | null>;
}): ModelControlProps {
  const { chat, newChat, pendingSwitch, sentSwitch, setPendingSwitch } = a;
  const onOpen = () => {
    // Cheap while the list is fresh: `loadCatalog` keeps it and decides when to read again.
    newChat.reloadCatalog();
    newChat.reloadStrata(true);
  };
  const common = {
    catalog: newChat.catalog,
    catalogError: newChat.catalogError,
    onOpen,
    onRecheck: () => {
      newChat.reloadCatalog();
      newChat.reloadStrata(true);
    },
    triggerRef: a.triggerRef,
  };

  if (!chat) {
    const { picks, setPicks } = newChat;
    return {
      ...common,
      value: { tool: picks.tool, model: picks.model, source: picks.source },
      effort: newChat.effort,
      onEffort: (e: Effort) => setPicks((p) => ({ ...p, effort: e })),
      engine: newChat.engine,
      onEngine: (e: Engine) => setPicks((p) => ({ ...p, engine: e })),
      onPickModel: (tool, f) =>
        setPicks((p) => ({ ...p, tool, source: null, model: f.id, effort: fitEffort(f, p.effort) })),
      // `tool` and `effort` are kept for when the owner goes back to a Claude Code or Antigravity
      // model; with a `source` set, the source decides how the chat runs, never `tool`.
      onPickLocal: (id, f) => setPicks((p) => ({ ...p, source: id, model: f.id })),
    };
  }

  const currentTarget = sentSwitch ?? { tool: chat.tool, model: a.activeModel, source: a.activeSource };
  const family =
    newChat.catalog && !a.activeSource
      ? matchModel(
          chat.tool === "antigravity"
            ? newChat.catalog.antigravity
            : chat.tool === "codex"
              ? newChat.catalog.codex
              : chat.tool === "grok"
                ? newChat.catalog.grok
                : newChat.catalog.claude,
          a.activeModel,
        )
      : null;
  const activeEngine: Engine | null = a.activeSource ? (chat.tool === "hub" ? "plain" : "claudeCode") : null;
  const canPickEffort = chat.tool !== "hub";
  const current: SwitchTarget | null =
    sentSwitch ??
    (family && canPickEffort
      ? { tool: chat.tool, model: family.id, effort: a.activeEffort, source: null, engine: null }
      : null);
  const shown = pendingSwitch ?? sentSwitch;
  return {
    ...common,
    value: shown ? { tool: shown.tool, model: shown.model, source: shown.source } : currentTarget,
    currentTarget,
    triggerLabel: shown ? undefined : a.activeModelLabel,
    effort: shown ? shown.effort : a.activeEffort,
    onEffort: (e) => {
      const base = pendingSwitch ?? current;
      if (!base) return;
      const isCurrent =
        !!current &&
        e === current.effort &&
        base.tool === current.tool &&
        base.model === current.model &&
        base.source === current.source;
      setPendingSwitch(isCurrent ? null : { ...base, effort: e });
    },
    engine: pendingSwitch ? a.pendingEngine : sentSwitch ? sentSwitch.engine : activeEngine,
    onEngine: (e) => {
      const tool: ChatTool = e === "plain" ? "hub" : "claudeCode";
      if (pendingSwitch) setPendingSwitch({ ...pendingSwitch, engine: e, tool });
      else if (a.activeSource) {
        setPendingSwitch({ tool, model: a.activeModel, effort: null, source: a.activeSource, engine: e });
      }
    },
    onPickModel: a.pickOpenModel,
    onPickLocal: a.pickOpenLocal,
    footer: a.footer,
  };
}
