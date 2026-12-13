// Terminal artifact (T-076): a real shell in the artifact's folder (ConPTY, shown with xterm.js).
// The terminal itself lives in `terminal/sessions.ts`, so it survives this component unmounting;
// this only shows it. Closing the tab ends the shell. The drawer is "The agent ran" (T-064): each
// command the agent ran in this folder can be put at the prompt, run, or copied. They go into this
// shell as if the owner typed them; the agent itself has no way to type here.
import "@xterm/xterm/css/xterm.css";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Button, Disclosure, useToast } from "../ui";
import { api } from "../terminal/client";
import {
  attachTerminal,
  getTerminal,
  openTerminal,
  shellId,
  terminalBusy,
  useTerminalSession,
} from "../terminal/sessions";
import { SubHeader } from "./parts";
import { agentCommands, clearAgentCommands, sendToAgent, subscribeAgentCommands, type ArtifactSpec } from "./store";
import type { BodyProps } from "./ArtifactPanel";

type TerminalSpec = Extract<ArtifactSpec, { kind: "terminal" }>;

export default function TerminalArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as TerminalSpec;
  const id = artifact.id;
  const toast = useToast();
  const container = useRef<HTMLDivElement>(null);
  const [selected, setSelected] = useState("");
  const session = useTerminalSession(id);
  const agent = useSyncExternalStore(subscribeAgentCommands, () => agentCommands(spec.root));
  // Whether a command is running in the shell: the Stop button shows only then.
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let alive = true;
    const check = () =>
      void terminalBusy(id)
        .then((b) => alive && setBusy(b))
        .catch(() => {});
    check();
    const timer = setInterval(check, 1000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [id]);
  const ran = [...agent].reverse();

  /** Puts a command at the prompt; `run` also presses Enter. Both go through the owner's shell. */
  const put = (command: string, run: boolean) => {
    const term = getTerminal(id);
    term?.paste(command);
    if (run) void api.terminalWrite(shellId(id), "\r").catch(() => {});
    term?.focus();
  };

  useEffect(() => {
    const el = container.current;
    if (!el) return;
    // Created by the first mount only; later mounts show the same terminal.
    openTerminal(id, spec.root || null);
    const detach = attachTerminal(id, el);
    const sub = getTerminal(id)?.onSelectionChange(() => setSelected(getTerminal(id)?.getSelection() ?? ""));
    setSelected(getTerminal(id)?.getSelection() ?? "");
    return () => {
      sub?.dispose();
      detach();
    };
    // The folder only matters when the terminal is first created.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  const sendSelection = async () => {
    const text = getTerminal(id)?.getSelection() ?? selected;
    if (!text) return;
    if (sendToAgent(text)) {
      toast.show({ tone: "success", message: "Added to the chat's message" });
      return;
    }
    try {
      await navigator.clipboard.writeText(text);
      toast.show({ tone: "info", message: "No chat is open, so the selection was copied to the clipboard" });
    } catch {
      toast.show({ tone: "danger", message: "No chat is open and Windows didn't allow the clipboard write." });
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            {busy && (
              <Button
                variant="danger"
                size="sm"
                title="Stop the running command (Ctrl+C)"
                onClick={() => {
                  void api.terminalWrite(shellId(id), "\u0003").catch(() => {});
                  getTerminal(id)?.focus();
                }}
              >
                {/* A solid square, level with the word: the outlined stop glyph read as a box
                    inside the button's own box. */}
                <span aria-hidden="true" className="size-2 shrink-0 rounded-xs bg-current" />
                Stop
              </Button>
            )}
            <Button
              variant="ghost"
              size="sm"
              iconOnly
              icon="trash"
              aria-label="Clear screen"
              title="Clear screen"
              onClick={() => {
                const term = getTerminal(id);
                term?.clear();
                term?.focus();
              }}
            />
          </>
        }
      >
        <span className="shrink-0 text-text-secondary">
          {session.shell ?? (session.status === "failed" ? "No shell" : "Starting")}
        </span>
        <span className="min-w-0 truncate font-mono" title={session.cwd ?? spec.root}>
          {session.cwd ?? spec.root}
        </span>
      </SubHeader>
      {ran.length > 0 && (
        <div className="shrink-0 border-b border-line p-2">
          <Disclosure id="terminal-agent-ran" title="The agent ran" icon="robot" summary={ran.length}>
            <ul className="flex max-h-44 flex-col gap-0.5 overflow-y-auto">
              {ran.map((r) => (
                <li key={`${r.at}-${r.command}`} className="flex items-center gap-2 text-[12px]">
                  <span className="w-20 shrink-0 whitespace-nowrap text-text-muted tabular-nums">
                    {new Date(r.at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}
                  </span>
                  <code className="min-w-0 flex-1 truncate font-mono text-text-secondary" title={r.command}>
                    {r.command}
                  </code>
                  <Button
                    variant="ghost"
                    size="sm"
                    title="Put it at the prompt without running it"
                    onClick={() => put(r.command, false)}
                  >
                    Type
                  </Button>
                  <Button variant="ghost" size="sm" title="Run it in this shell" onClick={() => put(r.command, true)}>
                    Run
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    iconOnly
                    icon="copy"
                    aria-label="Copy the command"
                    title="Copy"
                    onClick={() => void navigator.clipboard?.writeText(r.command).catch(() => {})}
                  />
                </li>
              ))}
            </ul>
            <div className="flex justify-end">
              <Button
                variant="ghost"
                size="sm"
                icon="trash"
                title="Remove this list"
                onClick={() => clearAgentCommands(spec.root)}
              >
                Clear list
              </Button>
            </div>
          </Disclosure>
        </div>
      )}
      <div className="min-h-0 flex-1 bg-surface-sunk px-3.5 py-3">
        <div ref={container} className="h-full w-full" aria-label={`${artifact.title} terminal`} />
      </div>
      <div className="flex shrink-0 items-center gap-2.5 border-t border-line px-3 py-1.5 text-[11px] text-text-muted">
        <span className="min-w-0 flex-1 truncate">You type here; the agent cannot.</span>
        <Button variant="ghost" size="sm" icon="send" disabled={selected === ""} onClick={() => void sendSelection()}>
          Send selection to chat
        </Button>
      </div>
    </div>
  );
}
