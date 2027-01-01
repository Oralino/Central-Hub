// A chat's tools on the phone: the desktop's Overview and artifacts (Changes, Files, Terminal) plus
// the phone's own browser, one at a time. Loaded by DeskScreen for `#/tools/<tool>/<id>`.
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { ArtifactHost } from "../artifacts/ArtifactPanel";
import { KIND_ICON } from "../artifacts/kinds";
import {
  artifactId,
  markSeen,
  openArtifact,
  openTerminalTab,
  setActiveArtifact,
  setFrontOwner,
  useArtifacts,
} from "../artifacts/store";
import { useCloseArtifacts } from "../artifacts/useCloseArtifacts";
import { chatKey, type ChatSummary } from "../chats/api";
import { ChatOverview, useHiddenSections } from "../components/ChatOverview";
import { FIXED_TABS, fixedSpec, toolOf, type PanelTool } from "../components/panelTools";
import type { Job } from "../jobs/api";
import { toTimestampMs } from "../lib/time";
import type { RosterPreset } from "../roster/api";
import { api as terminalApi } from "../terminal/client";
import { focusTerminal, getTerminal, setTerminalInputFilter, shellId } from "../terminal/sessions";
import { Button, EmptyState, Segmented, TabStrip, type TabItem } from "../ui";
import BrowserScreen from "./BrowserScreen";
import { jobHref } from "./routes";
import { applyCtrl, keySequence, type TermKey } from "./toolsKeys";

const TOOLS: { value: PanelTool; label: string }[] = [
  { value: "overview", label: "Overview" },
  { value: "changes", label: "Changes" },
  { value: "files", label: "Files" },
  { value: "terminal", label: "Terminal" },
  { value: "browser", label: "Browser" },
];

type Choice = { tool: PanelTool; fronts: Partial<Record<PanelTool, string>> };

/** Each chat's tool and front tabs, kept while the app stays open. */
const choices = new Map<string, Choice>();

type Props = {
  chat: ChatSummary;
  jobs: Job[];
  teams: RosterPreset[];
  teamInChats: boolean;
};

export default function ToolsScreen({ chat, jobs, teams, teamInChats }: Props) {
  const owner = chatKey(chat);
  const folder = chat.folder ?? null;
  const [{ tool, fronts }, setChoice] = useState<Choice>(() => choices.get(owner) ?? { tool: "overview", fronts: {} });
  useEffect(() => void choices.set(owner, { tool, fronts }), [owner, tool, fronts]);
  const artifacts = useArtifacts();
  const [hidden] = useHiddenSections();
  const { closeTabs, dialog } = useCloseArtifacts();
  useLayoutEffect(() => setFrontOwner(owner), [owner]);

  const setTool = (next: PanelTool) => setChoice((c) => ({ ...c, tool: next }));
  const setFront = (of: PanelTool, id: string | undefined) =>
    setChoice((c) => ({ ...c, fronts: { ...c.fronts, [of]: id } }));

  // The same tabs as the desktop's side panel (useChatPanel).
  const ofTool = artifacts.open.filter((a) => a.owner === owner && toolOf(a.spec.kind) === tool);
  const fixed = folder
    ? (FIXED_TABS[tool] ?? []).map((ft) => {
        const spec = fixedSpec(ft.kind, folder);
        return { ...ft, spec, id: ofTool.find((a) => a.key === artifactId(spec))?.id ?? `open:${ft.kind}` };
      })
    : [];
  const others = ofTool.filter((a) => !fixed.some((ft) => ft.id === a.id));
  const active = ofTool.some((a) => a.id === fronts[tool])
    ? fronts[tool]!
    : tool === "overview"
      ? null
      : ([...fixed, ...others].find((x) => ofTool.some((a) => a.id === x.id))?.id ?? null);
  const tabs: TabItem[] = [
    ...(tool === "overview" ? [{ id: "overview", label: "Overview", icon: "list" as const, closable: false }] : []),
    ...fixed.map((ft) => ({ id: ft.id, label: ft.label, icon: KIND_ICON[ft.kind], closable: false })),
    ...others.map((a) => ({ id: a.id, label: a.title, icon: KIND_ICON[a.spec.kind] })),
  ];

  // Changes and Files show the chat's folder as soon as they are on screen.
  const firstFixed = !active && folder ? (FIXED_TABS[tool]?.[0]?.kind ?? null) : null;
  useEffect(() => {
    if (firstFixed && folder) openArtifact(fixedSpec(firstFixed, folder), "owner", owner);
  }, [firstFixed, folder, owner]);

  // Something was asked for (a file in the tree, a commit, an agent's row): show it in its tool.
  const lastFocus = useRef(artifacts.focus);
  useEffect(() => {
    if (artifacts.focus === lastFocus.current) return;
    lastFocus.current = artifacts.focus;
    const wanted = artifacts.open.find((a) => a.id === artifacts.activeId);
    if (!wanted || wanted.owner !== owner) return;
    const of = toolOf(wanted.spec.kind);
    setChoice((c) => ({ tool: of, fronts: { ...c.fronts, [of]: wanted.id } }));
  }, [artifacts.focus, artifacts.open, artifacts.activeId, owner]);

  useEffect(() => {
    if (active) markSeen(active);
  }, [active]);

  // Closing the tab in front shows the one to its left, as on the desktop.
  const order = useRef<Partial<Record<PanelTool, string[]>>>({});
  const tabIds = tabs.map((t) => t.id).join("\n");
  const wantedFront = fronts[tool];
  useEffect(() => {
    const ids = tabIds ? tabIds.split("\n") : [];
    const before = order.current[tool] ?? [];
    if (wantedFront && !ids.includes(wantedFront)) {
      const left = before[before.indexOf(wantedFront) - 1];
      const next = left === "overview" ? undefined : left;
      setChoice((c) => ({ ...c, fronts: { ...c.fronts, [tool]: next } }));
    }
    order.current[tool] = ids;
  }, [tool, tabIds, wantedFront]);

  const select = (id: string) => {
    const missing = fixed.find((ft) => ft.id === id && id.startsWith("open:"));
    if (missing) return void openArtifact(missing.spec, "owner", owner);
    setFront(tool, id === "overview" ? undefined : id);
    if (id !== "overview") setActiveArtifact(id);
  };

  // The newest job started from this chat, as App picks it.
  const job = jobs.reduce<Job | undefined>(
    (best, j) =>
      j.chatId === chat.id && (!best || toTimestampMs(j.createdAt) >= toTimestampMs(best.createdAt)) ? j : best,
    undefined,
  );

  const strip = (tool === "overview" ? tabs.length > 1 : tabs.length > 0) && (
    <div className="flex h-11 shrink-0 items-stretch border-b border-line">
      <TabStrip
        aria-label="Open tabs"
        tabs={tabs}
        activeId={active ?? "overview"}
        onSelect={select}
        onClose={(id) => closeTabs([id])}
      />
    </div>
  );
  const host = active && <ArtifactHost ids={ofTool.map((a) => a.id)} activeId={active} />;

  let body;
  if (tool === "browser") body = <BrowserScreen owner={owner} root={folder} />;
  else if (tool === "overview")
    body = (
      <>
        {strip}
        {active ? (
          host
        ) : (
          <div className="flex min-h-0 flex-1 flex-col gap-2.5 overflow-y-auto px-4 py-3 *:shrink-0">
            <ChatOverview
              chat={chat}
              hidden={hidden}
              context={null}
              thisComputer={false}
              spend={null}
              tasks={null}
              teams={{
                teams,
                chatsOn: teamInChats,
                leadName: null,
                onEdit: () => (window.location.hash = "#/roster"),
              }}
              job={job}
              onOpenJob={(id) => (window.location.hash = jobHref(id))}
              onOpenAgent={(of, agent) =>
                openArtifact(
                  { kind: "agentlog", root: of.repoPath, jobId: of.id, agentId: agent.id, title: agent.model },
                  "owner",
                  owner,
                )
              }
            />
          </div>
        )}
      </>
    );
  else if (!folder)
    body = (
      <EmptyState icon="folder" title="This chat has no folder">
        Changes, files and the terminal work in a chat that has one.
      </EmptyState>
    );
  else if (tool === "terminal" && !active)
    body = (
      <EmptyState
        icon="terminal"
        title="No terminal open"
        action={
          <Button size="touch" onClick={() => focusTerminal(openTerminalTab(folder))}>
            Open a terminal
          </Button>
        }
      >
        It runs on your PC, in the chat's folder.
      </EmptyState>
    );
  else
    body = (
      <>
        {strip}
        {host}
        {tool === "terminal" && active && <TerminalKeys key={active} tabId={active} />}
      </>
    );

  return <KeyboardRoom tool={tool} onTool={setTool} body={body} dialog={dialog} />;
}

/** The part of `ref` the phone's keyboard covers, in pixels: iOS draws the keyboard over the page. */
function useKeyboardOverlap(ref: RefObject<HTMLDivElement | null>): number {
  const [overlap, setOverlap] = useState(0);
  useEffect(() => {
    const viewport = window.visualViewport;
    if (!viewport) return;
    const measure = () => {
      const bottom = ref.current?.getBoundingClientRect().bottom ?? 0;
      setOverlap(Math.max(0, Math.round(bottom - viewport.offsetTop - viewport.height)));
    };
    measure();
    viewport.addEventListener("resize", measure);
    viewport.addEventListener("scroll", measure);
    return () => {
      viewport.removeEventListener("resize", measure);
      viewport.removeEventListener("scroll", measure);
    };
  }, [ref]);
  return overlap;
}

/** The screen's frame: the tool picker on top, the tool below it, kept clear of the keyboard. */
function KeyboardRoom({
  tool,
  onTool,
  body,
  dialog,
}: {
  tool: PanelTool;
  onTool: (tool: PanelTool) => void;
  body: ReactNode;
  dialog: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const overlap = useKeyboardOverlap(ref);
  return (
    <div ref={ref} className="flex min-h-0 flex-col" style={{ paddingBottom: overlap }}>
      <div className="shrink-0 overflow-x-auto border-b border-line px-4 py-1.5">
        <Segmented aria-label="Tool" options={TOOLS} value={tool} onChange={onTool} />
      </div>
      {body}
      {dialog}
    </div>
  );
}

const KEYS: { key: TermKey | "Ctrl"; label?: string }[] = [
  { key: "Esc" },
  { key: "Tab" },
  { key: "Ctrl" },
  { key: "Up" },
  { key: "Down" },
  { key: "Left" },
  { key: "Right" },
  { key: "|", label: "Pipe" },
  { key: "/", label: "Slash" },
  { key: "-", label: "Hyphen" },
  { key: "~", label: "Tilde" },
];

/** The keys a phone's keyboard lacks. Ctrl stays on for the next key, from this row or typed. */
function TerminalKeys({ tabId }: { tabId: string }) {
  const [ctrl, setCtrl] = useState(false);
  useEffect(() => {
    if (!ctrl) return;
    setTerminalInputFilter(tabId, (data) => {
      // Longer input is a paste or the terminal's own reply, not the next key.
      if (data.length !== 1) return data;
      setCtrl(false);
      return applyCtrl(data);
    });
    return () => setTerminalInputFilter(tabId, null);
  }, [ctrl, tabId]);

  const press = (key: TermKey | "Ctrl") => {
    if (key === "Ctrl") return setCtrl((on) => !on);
    const appCursor = getTerminal(tabId)?.modes.applicationCursorKeysMode;
    void terminalApi.terminalWrite(shellId(tabId), keySequence(key, { ctrl, appCursor })).catch(() => {});
    setCtrl(false);
  };

  return (
    <div
      role="group"
      aria-label="Terminal keys"
      className="flex shrink-0 gap-1 overflow-x-auto border-t border-line bg-surface-sunk px-2 py-1.5"
      // Keeps the focus in the terminal, so the phone's keyboard stays up.
      onMouseDown={(e) => e.preventDefault()}
    >
      {KEYS.map(({ key, label }) => (
        <Button
          key={key}
          size="touch"
          variant={key === "Ctrl" && ctrl ? "secondary" : "ghost"}
          icon={key === "Ctrl" && ctrl ? "check" : undefined}
          aria-pressed={key === "Ctrl" ? ctrl : undefined}
          aria-label={label}
          className="min-w-10 shrink-0 font-mono"
          onClick={() => press(key)}
        >
          {key}
        </Button>
      ))}
    </div>
  );
}
