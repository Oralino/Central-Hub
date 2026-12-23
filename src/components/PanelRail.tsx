// The rail beside the side panel (T-151): shows and hides the panel's tools, and says what is going on
// while the panel is closed: how full the context is, files changed, work still running, and a page the
// chat's agent opened. Used by App, only on the chat screen.
import type { ChatRef, ChatTool } from "../chats/api";
import { api } from "../chats/client";
import { useLiveChat } from "../chats/liveRuns";
import { Button, Rail, RailButton, ShareRing } from "../ui";
import { PANEL_TOOLS, type PanelTool } from "./panelTools";
import { useChatPanelData } from "./useChatPanelData";

/** Stands in while no chat is open, so the hooks below keep their order. */
const NO_CHAT: ChatRef = { tool: "hub", id: "" };
const changesOf = (tool: ChatTool, id: string) => (id ? api.getChatChanges(tool, id) : Promise.resolve(null));

export function PanelRail({
  chat,
  contextPct,
  agentPage,
  shown,
  onTool,
  onToggle,
}: {
  chat: ChatRef | null;
  /** Share of the model's context in use; null while it isn't known. */
  contextPct: number | null;
  /** The chat's agent opened a page the owner hasn't looked at yet. */
  agentPage: boolean;
  /** The tool on show, or null while the panel is hidden. */
  shown: PanelTool | null;
  onTool: (tool: PanelTool) => void;
  onToggle: () => void;
}) {
  const live = useLiveChat(chat);
  const changes = useChatPanelData(chat ?? NO_CHAT, changesOf);
  const changed = changes?.isRepo ? changes.files.length + changes.more : 0;
  const background = live.backgroundTasks?.length ?? 0;

  const signal = (tool: PanelTool): { count?: number; live?: boolean; detail?: string } => {
    if (tool === "overview") {
      const parts = [
        contextPct === null ? "" : `context ${Math.round(contextPct)}% used`,
        live.run ? "working" : "",
        background ? `${background} in the background` : "",
      ].filter(Boolean);
      return { live: !!live.run || background > 0, detail: parts.join(", ") || undefined };
    }
    if (tool === "changes" && changed)
      return { count: changed, detail: `${changed} ${changed === 1 ? "file" : "files"} changed in this chat` };
    if (tool === "browser" && agentPage) return { live: true, detail: "the agent opened a page" };
    return {};
  };

  return (
    <Rail aria-label="Side panel tools" className="col-start-4 row-start-1">
      <div className="grid h-14 shrink-0 place-items-center">
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="panel"
          aria-label="Side panel"
          title={`${shown ? "Hide" : "Show"} the side panel (Ctrl+\\)`}
          aria-pressed={!!shown}
          className="aria-pressed:bg-surface-raised aria-pressed:text-text"
          onClick={onToggle}
        />
      </div>
      {PANEL_TOOLS.map((t) => (
        <RailButton
          key={t.id}
          icon={t.id === "overview" && contextPct !== null ? <ShareRing pct={contextPct} /> : t.icon}
          label={t.label}
          shortcut={t.keys}
          pressed={shown === t.id}
          onClick={() => onTool(t.id)}
          {...signal(t.id)}
        />
      ))}
    </Rail>
  );
}
