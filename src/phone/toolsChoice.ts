// What each chat's tools screen shows on the phone, and how a tap in the chat gets there (T-226). The
// chat screen has no side panel, so DeskScreen puts the file in front here and goes to ToolsScreen.
import { useEffect, useLayoutEffect, useRef } from "react";
import { NEW_CHAT_OWNER, setFrontOwner, useArtifacts, type Artifact } from "../artifacts/store";
import { chatKey, type ChatSummary } from "../chats/api";
import { toolOf, type PanelTool } from "../components/panelTools";
import { toolsHref } from "./routes";
import { pageAddress } from "./toolsKeys";

export interface Choice {
  tool: PanelTool;
  fronts: Partial<Record<PanelTool, string>>;
  /** A page a viewer asked to open in the browser, until BrowserScreen takes it. */
  page?: string;
}

/** Each chat's tool and front tabs, kept while the app stays open. */
export const choices = new Map<string, Choice>();

export const firstChoice = (owner: string): Choice => choices.get(owner) ?? { tool: "overview", fronts: {} };

/** The choice with `artifact` in front. The phone's browser has no tabs, so a page is passed on by address. */
export function withFront(choice: Choice, artifact: Artifact): Choice {
  const { spec } = artifact;
  const tool = toolOf(spec.kind);
  if (spec.kind === "browser") return { ...choice, tool, page: spec.url && pageAddress(spec.root, spec.url) };
  return { ...choice, tool, fronts: { ...choice.fronts, [tool]: artifact.id } };
}

/** Beside the chat on screen: files it opens belong to it, and opening one shows it on the tools screen.
 * Draws nothing; a component of its own, so a change in the open files doesn't redraw the chat. */
export function OpenInTools({ chat }: { chat: ChatSummary | null }) {
  const owner = chat ? chatKey(chat) : NEW_CHAT_OWNER;
  useLayoutEffect(() => {
    setFrontOwner(owner);
    return () => setFrontOwner(NEW_CHAT_OWNER);
  }, [owner]);

  const { focus, open, activeId } = useArtifacts();
  const lastFocus = useRef(focus);
  useEffect(() => {
    if (focus === lastFocus.current) return;
    lastFocus.current = focus;
    const wanted = open.find((a) => a.id === activeId);
    if (!chat || !wanted || wanted.owner !== owner) return;
    choices.set(owner, withFront(firstChoice(owner), wanted));
    window.location.hash = toolsHref(chat);
  }, [focus, open, activeId, chat, owner]);
  return null;
}
