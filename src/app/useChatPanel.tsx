// The chat's side panel (T-151): which tools show, each half's tabs, and what the rail, the keyboard and
// opened artifacts do to them. App lays out the parts this returns.
import { lazy, Suspense, useEffect, useLayoutEffect, useRef } from "react";
import { type View } from "../components/Sidebar";
import { NEW_CHAT_KEY, useFrontTabs, usePanel, useRailDrag } from "../components/usePanel";
import { FIXED_TABS, fixedSpec, toolForKey, toolOf, type PanelTool } from "../components/panelTools";
import { type SidePanelHalf } from "../components/SidePanel";
import { OverviewMenu, useHiddenSections } from "../components/ChatOverview";
import { chatKey, type ChatSummary } from "../chats/api";
import { type TabItem } from "../ui";
import { useBrowserOpenRequests } from "../artifacts/browserEvents";
import {
  artifactId,
  JOBS_OWNER,
  markSeen,
  openArtifact,
  openBrowserTab,
  openTerminalTab,
  setActiveArtifact,
  setFrontOwner,
  setFullscreen,
  useArtifacts,
} from "../artifacts/store";
import { TerminalRunningDot } from "../artifacts/TerminalRunningDot";
import { KIND_ICON } from "../artifacts/kinds";

const ArtifactActions = lazy(() => import("../artifacts/ArtifactPanel").then((m) => ({ default: m.ArtifactActions })));

/** Puts the keyboard in a terminal of the side panel; its code is a chunk of its own. */
const focusTerminal = (id: string) => void import("../terminal/sessions").then((s) => s.focusTerminal(id));

/** The side panel of `chat`; `view` is the screen App shows, `closeTabs` asks before it ends a shell. */
export function useChatPanel(chat: ChatSummary | null, view: View, closeTabs: (ids: string[]) => void) {
  // The side panel (T-151): one or two stacked tools, picked on the rail or from each half's header.
  // It stays as it is when the chat changes; only the tab in front belongs to each chat.
  const panelKey = chat ? chatKey(chat) : NEW_CHAT_KEY;
  const panel = usePanel();
  const panelRef = useRef<HTMLDivElement>(null);
  const [fronts, setFront] = useFrontTabs(panelKey);
  const [hiddenSections, toggleSection] = useHiddenSections();
  // Every artifact belongs to the chat it was opened in (T-125): code, changes, files, history,
  // terminals, browsers, task output and agent logs show in that chat's side panel only, even when
  // two chats share a folder. A chat's agent opens its browser in its own chat, whichever chat is in
  // front. Other chats' browsers stay mounted, hidden, so their pages keep running and their agents
  // can use them. Artifacts live in their own store; in Jobs they open as a drawer.
  const artifacts = useArtifacts();
  useBrowserOpenRequests();
  const chatFolder = chat?.folder ?? null;
  // What an artifact opened from here belongs to (the store reads it when no owner is given).
  const frontOwner = view === "jobs" ? JOBS_OWNER : panelKey;
  useLayoutEffect(() => setFrontOwner(frontOwner), [frontOwner]);
  const mine = artifacts.open.filter((a) => a.owner === panelKey);
  const hostIds = artifacts.open.filter((a) => a.owner === panelKey || a.spec.kind === "browser").map((a) => a.id);
  // Off the chat screen the side panel is gone: other chats' browsers wait in a hidden host
  // instead (in Jobs, the drawer holds Jobs' own).
  const parkedBrowsers =
    view === "chat"
      ? []
      : artifacts.open
          .filter((a) => a.spec.kind === "browser" && !(view === "jobs" && a.owner === JOBS_OWNER))
          .map((a) => a.id);

  const panelShown = view === "chat" && panel.mode !== null;

  // Opens one of a tool's items. A shell or a page starts only when the owner asks for one.
  const openIn = (t: PanelTool) => {
    if (t === "browser") openBrowserTab(chatFolder ?? "");
    else if (t === "terminal" && chatFolder) focusTerminal(openTerminalTab(chatFolder));
  };

  /** Builds the tabs, active artifact, handlers and header actions for one half of the side panel. */
  const buildHalf = (t: PanelTool) => {
    const ofTool = mine.filter((a) => toolOf(a.spec.kind) === t);
    const fixed = chatFolder
      ? (FIXED_TABS[t] ?? []).map((ft) => {
          const spec = fixedSpec(ft.kind, chatFolder);
          return { ...ft, spec, id: ofTool.find((a) => a.key === artifactId(spec))?.id ?? `open:${ft.kind}` };
        })
      : [];
    const others = ofTool.filter((a) => !fixed.some((ft) => ft.id === a.id));
    const wantedFront = fronts[t];
    // Overview is itself unless one of its logs was picked; a tool without a choice shows its first tab.
    const active = ofTool.some((a) => a.id === wantedFront)
      ? wantedFront!
      : t === "overview"
        ? null
        : ([...fixed, ...others].find((x) => ofTool.some((a) => a.id === x.id))?.id ?? null);
    const tabs: TabItem[] = [
      ...(t === "overview" ? [{ id: "overview", label: "Overview", icon: "list" as const, closable: false }] : []),
      ...fixed.map((ft) => ({ id: ft.id, label: ft.label, icon: KIND_ICON[ft.kind], closable: false })),
      ...others.map((a) => ({
        id: a.id,
        label: a.title,
        icon: a.spec.kind === "task" && a.spec.agent ? ("robot" as const) : KIND_ICON[a.spec.kind],
        marker: a.spec.kind === "terminal" && panelShown ? <TerminalRunningDot id={a.id} /> : undefined,
        title:
          a.spec.kind === "task" || a.spec.kind === "agentlog" || a.spec.kind === "subagent"
            ? a.spec.title
            : "path" in a.spec && a.spec.path
              ? a.spec.path
              : a.spec.root || undefined,
      })),
    ];
    const onActivate = (id: string) => {
      const missing = fixed.find((ft) => ft.id === id && id.startsWith("open:"));
      if (missing) openArtifact(missing.spec);
      else if (id === "new") openIn(t);
      else {
        setFront(t, id === "overview" ? undefined : id);
        if (id !== "overview") setActiveArtifact(id);
        // Arrow keys on the tabs keep the keyboard there.
        if (t === "terminal" && !document.activeElement?.matches("[role=tab]:focus-visible")) focusTerminal(id);
      }
    };
    const actions = active ? (
      <Suspense fallback={null}>
        <ArtifactActions activeId={active} />
      </Suspense>
    ) : t === "overview" && chat ? (
      <OverviewMenu hidden={hiddenSections} onToggle={toggleSection} />
    ) : undefined;
    const half: SidePanelHalf = {
      tool: t,
      tabs,
      active,
      onActivate,
      onClose: (id) => closeTabs([id]),
      onNew: t === "browser" || (t === "terminal" && chatFolder) ? () => openIn(t) : undefined,
      actions,
    };
    return {
      half,
      wantedFront,
      tabIds: tabs.map((tab) => tab.id).join("\n"),
      firstFixed: panelShown && chatFolder && !active ? (FIXED_TABS[t]?.[0]?.kind ?? null) : null,
    };
  };

  const { tool, below } = panel;
  const topBuilt = buildHalf(tool);
  const belowBuilt = below ? buildHalf(below) : null;

  // Closing the tab in front shows the one to its left: a commit opened from History goes back there.
  const tabOrder = useRef<Partial<Record<PanelTool, string[]>>>({});
  const topTabIds = topBuilt.tabIds;
  const topWantedFront = topBuilt.wantedFront;
  const belowTabIds = belowBuilt?.tabIds ?? "";
  const belowWantedFront = belowBuilt?.wantedFront;
  useEffect(() => {
    const sync = (t: PanelTool, idsJoined: string, wanted: string | undefined) => {
      const ids = idsJoined ? idsJoined.split("\n") : [];
      const prev = tabOrder.current[t] ?? [];
      if (wanted && !ids.includes(wanted)) {
        const left = prev[prev.indexOf(wanted) - 1];
        setFront(t, left === "overview" ? undefined : left);
      }
      tabOrder.current[t] = ids;
    };
    sync(tool, topTabIds, topWantedFront);
    if (below) sync(below, belowTabIds, belowWantedFront);
  }, [tool, topTabIds, topWantedFront, below, belowTabIds, belowWantedFront, setFront]);

  /** Prepares a tool before showing it: focuses Overview/unseen items and opens a first shell or page. */
  const prepareTool = (t: PanelTool) => {
    if (t === "overview") setFront("overview", undefined);
    // The page the rail's dot is about, rather than the one the owner looked at last.
    const news = mine.find((a) => a.unseen && toolOf(a.spec.kind) === t);
    if (news) setFront(t, news.id);
    const items = mine.filter((a) => toolOf(a.spec.kind) === t);
    if ((t === "browser" || t === "terminal") && !items.length) openIn(t);
    else if (t === "terminal") focusTerminal(items.some((a) => a.id === fronts[t]) ? fronts[t]! : items[0].id);
  };

  const switchTop = (t: PanelTool) => {
    prepareTool(t);
    panel.setTop(t);
  };
  const switchBelow = (t: PanelTool) => {
    prepareTool(t);
    panel.setBelow(t);
  };

  const { drag, startDrag, consumeDragClick } = useRailDrag({
    panelRef,
    panelShown,
    onOpenPanel: () => {
      if (!panelShown) panel.toggle();
    },
    onDrop: (t, zone) => {
      if (zone === "below") switchBelow(t);
      else switchTop(t);
    },
  });

  // The rail: pressing a shown tool removes it; pressing another replaces the top half.
  const pressTool = (t: PanelTool) => {
    if (consumeDragClick()) return;
    const removing = panelShown && (t === tool || t === below);
    if (!removing) prepareTool(t);
    panel.pressTool(t);
  };

  // Changes and Files show the chat's folder as soon as they are on screen, in whichever half.
  const topFirstFixed = topBuilt.firstFixed;
  const belowFirstFixed = belowBuilt?.firstFixed ?? null;
  useEffect(() => {
    if (topFirstFixed && chatFolder) openArtifact(fixedSpec(topFirstFixed, chatFolder));
    if (belowFirstFixed && chatFolder) openArtifact(fixedSpec(belowFirstFixed, chatFolder));
  }, [topFirstFixed, belowFirstFixed, chatFolder]);
  // The owner asked for an artifact (a file in a reply, Review, an agent's row): show it in its tool.
  const lastFocus = useRef(artifacts.focus);
  useEffect(() => {
    if (artifacts.focus === lastFocus.current) return;
    lastFocus.current = artifacts.focus;
    const wanted = artifacts.open.find((a) => a.id === artifacts.activeId);
    if (!wanted || view !== "chat" || wanted.owner !== panelKey) return;
    const t = toolOf(wanted.spec.kind);
    setFront(t, wanted.id);
    panel.show(t);
  }, [artifacts.focus, artifacts.open, artifacts.activeId, view, panelKey, panel, setFront]);
  // What the agent opened by itself stops being news once it is on screen.
  const topActiveId = topBuilt.half.active;
  const belowActiveId = belowBuilt?.half.active ?? null;
  useEffect(() => {
    if (panelShown && topActiveId) markSeen(topActiveId);
    if (panelShown && belowActiveId) markSeen(belowActiveId);
  }, [panelShown, topActiveId, belowActiveId, artifacts.open]);
  // Filling the window ends with the panel or the chat screen.
  const panelFull = panelShown && artifacts.fullscreen;
  useEffect(() => {
    if (view === "chat" && !panelShown) setFullscreen(false);
  }, [view, panelShown]);
  // Ctrl+Shift+A, D, F and B, Ctrl+` and Ctrl+\ (panelTools.ts).
  const pressRef = useRef({ pressTool, toggle: panel.toggle });
  pressRef.current = { pressTool, toggle: panel.toggle };
  useEffect(() => {
    if (view !== "chat") return;
    const onKey = (e: KeyboardEvent) => {
      const t = toolForKey(e);
      if (!t || e.repeat) return;
      e.preventDefault();
      if (t === "toggle") pressRef.current.toggle();
      else pressRef.current.pressTool(t);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [view]);

  return {
    panel,
    panelRef,
    tool,
    below,
    top: topBuilt.half,
    belowHalf: belowBuilt?.half ?? null,
    topActiveId,
    belowActiveId,
    panelFull,
    hiddenSections,
    toggleSection,
    chatFolder,
    mine,
    hostIds,
    parkedBrowsers,
    switchTop,
    switchBelow,
    pressTool,
    drag,
    startDrag,
    /** Jobs has artifacts open, which show in a drawer. */
    jobsDrawer: view === "jobs" && artifacts.open.some((a) => a.owner === JOBS_OWNER),
  };
}
