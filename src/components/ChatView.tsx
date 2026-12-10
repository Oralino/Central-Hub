import { useEffect, useRef, useState, type ReactNode } from "react";
import { IconArrowUp, IconBrain, IconChevronDown, IconPaperclip, IconSparkles, IconTool } from "@tabler/icons-react";
import { api } from "../chats/client";
import type { ChatSummary, Transcript } from "../chats/api";
import { TOOL_NAME } from "../chats/ProjectsTree";

const TOOL_CHIP = {
  claudeCode: "text-claude bg-claude-bg",
  antigravity: "text-agy bg-agy-bg",
  codex: "text-codex bg-codex-bg",
} as const;

// Main chat screen from DESIGN.md "Chat (home)": header, conversation, composer with
// model and thinking pickers. With `chat` set it shows an imported chat's history, loaded
// from `load_transcript` when opened (T-009); continuing it from the hub is T-010.
export default function ChatView({ chat }: { chat: ChatSummary | null }) {
  const [transcript, setTranscript] = useState<Transcript | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const end = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setTranscript(null);
    setError(null);
    setNote(null);
    if (!chat) return;
    let live = true;
    api
      .loadTranscript(chat.tool, chat.id)
      .then((t) => live && setTranscript(t))
      .catch((e) => live && setError(typeof e === "string" ? e : "Couldn't load this chat."));
    return () => {
      live = false;
    };
  }, [chat]);

  useEffect(() => end.current?.scrollIntoView({ block: "end" }), [transcript]);

  const folderName = chat?.folder?.split("\\").filter(Boolean).pop();

  return (
    <main className="flex min-h-0 flex-col bg-page">
      <header className="flex h-11 shrink-0 items-center gap-2 border-b border-line px-3.5">
        {chat ? (
          <>
            <span className="min-w-0 truncate font-medium">
              {folderName && <span className="font-normal text-fg-muted">{folderName} / </span>}
              {chat.title}
            </span>
            <span className={`shrink-0 rounded-md px-1.5 py-px text-[11px] ${TOOL_CHIP[chat.tool]}`}>{TOOL_NAME[chat.tool]}</span>
          </>
        ) : (
          <span className="font-medium">New chat</span>
        )}
      </header>

      {chat ? (
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
          <div className="mx-auto flex max-w-[760px] flex-col gap-3">
            {error && <p className="text-danger">{error}</p>}
            {!transcript && !error && <p className="text-fg-muted">Loading this chat…</p>}
            {transcript?.truncated && <p className="text-center text-[11px] text-fg-muted">Older messages aren't shown.</p>}
            {transcript && !transcript.historyAvailable && (
              <p className="rounded-lg bg-sunk px-3 py-2 text-fg-2">
                Earlier messages of this chat stay in {TOOL_NAME[transcript.tool]}; the hub can't read them.
              </p>
            )}
            {transcript?.messages.map((m, i) =>
              m.role === "user" ? (
                <div key={i} className="max-w-[80%] self-end whitespace-pre-wrap rounded-xl bg-bubble px-3 py-2 text-[14px]">
                  {m.text}
                </div>
              ) : m.role === "assistant" ? (
                <div key={i} className="font-[family-name:var(--font-voice)] text-[14px] leading-[1.6] whitespace-pre-wrap">
                  {m.text}
                </div>
              ) : (
                <div key={i} className="flex items-center gap-1.5 font-[family-name:var(--font-mono)] text-[11px] text-fg-muted">
                  <IconTool size={14} aria-hidden="true" />
                  {m.text}
                </div>
              ),
            )}
            <div ref={end} />
          </div>
        </div>
      ) : (
        <div className="flex flex-1 flex-col items-center justify-center gap-1 px-6 text-center">
          <p className="font-[family-name:var(--font-voice)] text-[18px]">What are we building?</p>
          <p className="text-fg-muted">Ask your assistant anything, or describe an app and it'll plan the work.</p>
        </div>
      )}

      <div className="px-3.5 pb-3">
        {note && (
          <p className="pb-1.5 text-[12px] text-fg-muted" role="status">
            {note}
          </p>
        )}
        <div className="rounded-xl border border-line-strong bg-raised px-2.5 py-2">
          <textarea
            rows={2}
            placeholder={chat ? `Reply in this ${TOOL_NAME[chat.tool]} chat` : "Reply to your assistant"}
            className="w-full resize-none bg-transparent px-0.5 text-[14px] outline-none placeholder:text-fg-muted"
          />
          <div className="flex items-center gap-1">
            <Picker icon={<IconSparkles size={16} aria-hidden="true" />} label="Opus 5.5" />
            <Picker icon={<IconBrain size={16} aria-hidden="true" />} label="Medium" />
            <button className="rounded-lg p-1 text-fg-2 hover:bg-hover" aria-label="Attach">
              <IconPaperclip size={16} aria-hidden="true" />
            </button>
            <div className="flex-1" />
            <button
              className="rounded-lg bg-primary p-1.5 text-on-primary"
              aria-label="Send"
              onClick={() =>
                chat && setNote(`Replying from the hub isn't available yet. Continue this chat in ${TOOL_NAME[chat.tool]} for now.`)
              }
            >
              <IconArrowUp size={16} aria-hidden="true" />
            </button>
          </div>
        </div>
      </div>
    </main>
  );
}

function Picker({ icon, label }: { icon: ReactNode; label: string }) {
  return (
    <button className="flex items-center gap-1 rounded-lg px-2 py-1 text-[12px] text-fg-2 hover:bg-hover">
      {icon}
      {label}
      <IconChevronDown size={14} aria-hidden="true" />
    </button>
  );
}
