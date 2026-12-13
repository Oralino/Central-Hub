// Task artifact (T-075): the live output of one background command, or the transcript of one
// subagent, read from the files Claude Code writes. It refreshes every second while the task is
// still in the chat's live list, and once more when it ends. Read only: Stop stays in the
// Background tasks row.
import { useEffect, useRef, useState } from "react";
import { api as chatApi } from "../chats/client";
import type { TaskOutput } from "../chats/api";
import { useLiveChat } from "../chats/liveRuns";
import { Badge, Icon } from "../ui";
import { SubHeader, useArtifactExport } from "./parts";
import type { ArtifactSpec } from "./store";
import type { BodyProps } from "./ArtifactPanel";

type TaskSpec = Extract<ArtifactSpec, { kind: "task" }>;

export default function TaskArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as TaskSpec;
  const live = useLiveChat({ tool: "claudeCode", id: spec.chatId });
  const running = (live.backgroundTasks ?? []).some((t) => t.id === spec.taskId);
  const [out, setOut] = useState<TaskOutput | null>(null);
  const [error, setError] = useState<string | null>(null);
  const box = useRef<HTMLPreElement>(null);
  // Stay at the end of the output unless the owner scrolled up to read.
  const pinned = useRef(true);

  useEffect(() => {
    let alive = true;
    const load = () =>
      chatApi
        .readBackgroundOutput(spec.chatId, spec.taskId, spec.agent)
        .then((o) => {
          if (!alive) return;
          setOut(o);
          setError(null);
        })
        .catch((e) => alive && setError(typeof e === "string" ? e : "Couldn't read the output."));
    void load();
    if (!running) return () => void (alive = false);
    const timer = setInterval(() => void load(), 1000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [spec.chatId, spec.taskId, spec.agent, running]);

  useEffect(() => {
    const el = box.current;
    if (el && pinned.current) el.scrollTop = el.scrollHeight;
  }, [out?.text]);

  useArtifactExport(artifact.id, { text: () => out?.text ?? "", fileName: `${spec.taskId}.txt` });

  const empty = !out || !out.found || out.text === "";
  const body = error
    ? error
    : empty
      ? running
        ? spec.agent
          ? "Waiting for the subagent to say something…"
          : "Waiting for output…"
        : spec.agent
          ? "The subagent's transcript isn't available."
          : "This command printed nothing."
      : (out.truncated ? "… earlier output cut off …\n" : "") + out.text;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          running ? (
            <Badge tone="accent" dot="running">
              running
            </Badge>
          ) : (
            <Badge>finished</Badge>
          )
        }
      >
        <Icon name={spec.agent ? "robot" : "terminal"} size={13} className="text-text-tertiary" />
        <span className="truncate text-text-secondary" title={spec.title}>
          {spec.title}
        </span>
      </SubHeader>
      <pre
        ref={box}
        aria-live="polite"
        onScroll={(e) => {
          const el = e.currentTarget;
          pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
        className="min-h-0 flex-1 overflow-auto bg-surface-sunk px-4 py-3 font-mono text-[12px] leading-[20px] whitespace-pre-wrap text-text-secondary"
      >
        {body}
      </pre>
    </div>
  );
}
