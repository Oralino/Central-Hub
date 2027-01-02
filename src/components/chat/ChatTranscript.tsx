// What a chat shows of its messages: the owner's bubbles, model switch markers and each reply with its
// messages, work lines and notes. Used by ChatView.
import { memo, useMemo, useState, type ReactNode } from "react";
import { stripHubNote, stripNextPrompt } from "../../chats/nextPrompt";
import { DecidedGroup, useDecided } from "../../approvals/ApprovalCards";
import { AnsweredGroup, useAnsweredQuestions } from "../QuestionCards";
import { ReplyWork } from "../ReplyWork";
import { useChatSubagents } from "../SubagentList";
import type { AddedServer, Suggestion } from "../../extensions/api";
import { SuggestionCard } from "../../extensions/SuggestionCard";
import { type ChatRef } from "../../chats/api";
import { useLiveChat, type PastTasks } from "../../chats/liveRuns";
import { splitAttached } from "../composer/attachedText";
import { answerIndex, placeInReplies, type Block, type ReplyNote } from "../../chats/replyGroups";
import { formatElapsed, formatMb } from "../../lib/format";
import { useChatFolder } from "../../files/folderContext";
import { StreamingReply } from "../../files/MarkdownBlocks";
import { ReplyQuestion } from "../../files/QuestionFence";
import { cleanEmbeds, fenceBareQuestions } from "../../files/directives";
import { isBareQuestion, lastQuestionSource } from "../../files/questions";
import { ReplyWithFiles } from "../../files/ReplyFiles";
import { Button, Icon, WorkLine, useToast } from "../../ui";

// Memoised (T-185): a streaming reply redraws the chat for every chunk, and a long one has
// hundreds of finished messages that must not be drawn again.
/** A sent message, with a "Steering" status while a message sent into a running reply is unread (T-110). The file list the hub adds for Claude Code (`withAttachments`) is shown as file
 * chips, not as the instruction text the agent reads. */
export const UserBubble = memo(function UserBubble({
  text,
  steering = false,
  steerAfterReply = false,
}: {
  text: string;
  steering?: boolean;
  /** The tool answers it after the current answer instead of reading it on the way (Grok, T-230). */
  steerAfterReply?: boolean;
}) {
  const { text: typed, files } = splitAttached(stripHubNote(text));
  return (
    <>
      <div className="hub-leading max-w-[80%] self-end rounded-xl border border-line-strong bg-surface-raised px-4 py-2.5 text-[14px] break-words text-text">
        {typed && <div className="whitespace-pre-wrap">{typed}</div>}
        {files.length > 0 && (
          <div className={`flex flex-wrap gap-1.5 ${typed ? "mt-2" : ""}`}>
            {files.map((f) => (
              <span
                key={f.path}
                title={f.path}
                className="inline-flex h-7 max-w-full items-center gap-1.5 rounded-md border border-line bg-surface-card px-2 text-[12px] text-text-secondary"
              >
                <Icon
                  name={/\.(png|jpe?g|webp|gif)$/i.test(f.name) ? "image" : "file"}
                  size={12}
                  className="shrink-0"
                />
                <span className="truncate">{f.name}</span>
              </span>
            ))}
          </div>
        )}
      </div>
      {steering && (
        <p className="flex items-center gap-1 self-end text-[11px] text-text-muted">
          <Icon name="clock" size={12} className="shrink-0" />
          {steerAfterReply ? "Sent: answered after the current reply" : "Steering: read after the current step"}
        </p>
      )}
    </>
  );
});

/** A reply's text as the chat draws it (T-121): Codex embed lines become file paths, and a bare
 * question object a model wrote without its fence becomes a question block. */
export const replyText = (text: string) => fenceBareQuestions(cleanEmbeds(text), isBareQuestion);

// Memoised (T-185): a streaming reply redraws the chat for every chunk, and a long one has
// hundreds of finished messages that must not be drawn again.
/** One message of an agent, rendered as Markdown (T-026) in the serif voice. */
const Reply = memo(function Reply({ text, live }: { text: string; live: boolean }) {
  const root = useChatFolder();
  return (
    <StreamingReply.Provider value={live}>
      <ReplyWithFiles
        text={replyText(stripNextPrompt(text, live))}
        root={root}
        className="hub-leading font-voice text-[16px] text-text"
      />
    </StreamingReply.Provider>
  );
});

/** A refusal, stop, failure or cost limit notice of a reply: these stay in the chat because the owner may need to act. */
function NoteLine({ item, toolName }: { item: ReplyNote; toolName: string }) {
  switch (item.kind) {
    case "refused":
      return (
        <div className="flex min-w-0 items-center gap-2 font-mono text-[12px] text-warning">
          <Icon name="alert" size={13} className="shrink-0" />
          <span className="shrink-0">Refused: {item.tool}</span>
          {item.detail && (
            <span className="min-w-0 truncate" title={item.detail}>
              {item.detail}
            </span>
          )}
        </div>
      );
    case "notice":
      return <p className="text-[13px] text-warning">{item.text}</p>;
    case "stopped":
      return (
        <p className="text-[13px] text-text-tertiary">
          {item.spared
            ? "Stopped. Background tasks keep running."
            : `Stopped. Everything ${toolName} started for this reply was closed.`}
        </p>
      );
    case "failed":
      return (
        <p className="text-[13px] text-danger">
          Failed: {item.error.replace(/\.$/, "")}.{" "}
          <span className="text-text-tertiary">Send the message again to retry.</span>
        </p>
      );
  }
}

/** A saved chat's transcript, with each reply's subagents and finished task lists (T-149). Called
 * by ChatView; the new-chat view uses TranscriptBlocks directly. */
export function ChatTranscript({
  chat,
  doneTasks,
  suggestions = [],
  onExtensionAdded,
  ...props
}: Omit<Parameters<typeof TranscriptBlocks>[0], "workFor"> & {
  chat: ChatRef;
  /** The current task list once it is finished. */
  doneTasks: PastTasks | null;
  /** Extension suggestions raised during this chat, placed in the reply they came from (T-211). */
  suggestions?: Suggestion[];
  onExtensionAdded?: (text: string, added: AddedServer[]) => void;
}) {
  const subs = useChatSubagents(chat).filter((s) => s.hub);
  const pastTasks = useLiveChat(chat).pastTasks ?? [];
  const lists = doneTasks ? [...pastTasks, doneTasks] : pastTasks;
  const subsIn = placeInReplies(props.blocks, subs, (s) => s.startedMs);
  const tasksIn = placeInReplies(props.blocks, lists, (p) => p.atMs);
  const suggestionsIn = placeInReplies(props.blocks, suggestions, (s) => s.createdAtMs);
  return (
    <TranscriptBlocks
      {...props}
      workFor={(key) => (
        <>
          <ReplyWork chat={chat} subs={subsIn.get(key) ?? []} taskLists={tasksIn.get(key) ?? []} />
          {(suggestionsIn.get(key) ?? []).map((s) => (
            <SuggestionCard key={s.id} suggestion={s} onAdded={onExtensionAdded} />
          ))}
        </>
      )}
    />
  );
}

/** The transcript: the owner's messages, model switch markers and one block per reply (T-097). */
export function TranscriptBlocks({
  blocks,
  workFor,
  toolName,
  steerAfterReply,
  chatId,
  runStartedAt,
  onViewHandoff,
  onAnswerQuestion,
}: {
  blocks: Block[];
  /** What a reply started (T-149); absent before the chat exists. */
  workFor?: (replyKey: string) => ReactNode;
  toolName: string;
  steerAfterReply?: boolean;
  chatId: string | null;
  runStartedAt: number | null;
  onViewHandoff: (h: { text: string; tokens?: number }) => void;
  /** Sends a question card's answer (T-121); absent when the chat can't take a message. */
  onAnswerQuestion?: (text: string) => Promise<void>;
}) {
  const newestKey = [...blocks].reverse().find((b) => b.kind === "reply")?.key;
  /** The owner's message after the reply at `i` (model switch markers skipped): its questions' answer. */
  const answerAfter = (i: number): string | null => {
    const next = blocks.slice(i + 1).find((b) => b.kind !== "switch");
    return next?.kind === "user" ? stripHubNote(next.text) : null;
  };
  return (
    <>
      {blocks.map((b, i) =>
        b.kind === "user" ? (
          <UserBubble key={b.key} text={b.text} steering={b.steering} steerAfterReply={steerAfterReply} />
        ) : b.kind === "switch" ? (
          <div key={b.key} className="my-1 flex items-center gap-2.5 text-[11px] text-text-muted">
            <span aria-hidden="true" className="h-px min-w-3 flex-1 bg-line-strong" />
            <span className="min-w-0 text-center">{b.message.text}</span>
            {b.message.handoffText && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onViewHandoff({ text: b.message.handoffText ?? "", tokens: b.message.handoffTokens })}
              >
                View handoff
              </Button>
            )}
            <span aria-hidden="true" className="h-px min-w-3 flex-1 bg-line-strong" />
          </div>
        ) : (
          <ReplyView
            key={b.key}
            block={b}
            toolName={toolName}
            chatId={chatId}
            runStartedAt={runStartedAt}
            work={workFor?.(b.key)}
            questionAnswer={answerAfter(i)}
            onAnswerQuestion={b.key === newestKey ? onAnswerQuestion : undefined}
          />
        ),
      )}
    </>
  );
}

/** One reply, in the order it came: the agent's messages, a WorkLine for the work between them, then its
 * subagents, notes and one last row (T-207). New things are only ever added below, so nothing the owner
 * reads moves; once it is done, "Show only the answer" hides what came before it. */
function ReplyView({
  block,
  toolName,
  chatId,
  runStartedAt,
  work,
  questionAnswer,
  onAnswerQuestion,
}: {
  block: Extract<Block, { kind: "reply" }>;
  toolName: string;
  chatId: string | null;
  runStartedAt: number | null;
  /** Its subagents and finished task list (T-149). */
  work: ReactNode;
  /** The owner's message after this reply, which answers a question card in it (T-121). */
  questionAnswer: string | null;
  onAnswerQuestion?: (text: string) => Promise<void>;
}) {
  const { parts, running } = block;
  const answer = answerIndex(block);
  const [answerOnly, setAnswerOnly] = useState(false);
  const texts = parts.filter((p) => p.kind === "text");
  const allText = texts.map((t) => replyText(stripNextPrompt(t.text, t.live))).join("\n\n");
  const question = useMemo(
    () => ({ answer: questionAnswer, onAnswer: onAnswerQuestion, last: lastQuestionSource(allText) }),
    [questionAnswer, onAnswerQuestion, allText],
  );
  const decided = useDecided(chatId, running ? runStartedAt : null);
  const answered = useAnsweredQuestions(chatId, running ? runStartedAt : null);
  const modelLabel = texts[texts.length - 1]?.modelLabel;
  const hidden = answerOnly && answer > 0;
  // Its note already says how it ended.
  const cutOff = block.notes.some((n) => n.kind === "stopped" || n.kind === "failed");
  return (
    <ReplyQuestion.Provider value={question}>
      {parts.map((p, i) =>
        hidden && i !== answer ? null : p.kind === "work" ? (
          <WorkLine key={i} items={p.items} attached={parts[i - 1]?.kind === "text"} />
        ) : (
          <Reply key={i} text={p.text} live={p.live} />
        ),
      )}
      {answered.length > 0 && <AnsweredGroup records={answered} />}
      {decided.length > 0 && <DecidedGroup records={decided} />}
      {work}
      {block.notes.map((n, i) => (
        <NoteLine key={i} item={n} toolName={toolName} />
      ))}
      {!running && !cutOff && (block.worked || modelLabel || parts.some((p) => p.kind === "work")) && (
        <DoneRow
          block={block}
          modelLabel={modelLabel}
          answer={answer >= 0 ? (parts[answer] as { text: string }).text : null}
          answerOnly={hidden}
          onAnswerOnly={answer > 0 ? setAnswerOnly : undefined}
        />
      )}
    </ReplyQuestion.Provider>
  );
}

/** "Done in 2m 2s, 9 steps", which takes the place of the Working row when a reply ends (T-207). A reply
 * read from history has no time. */
function DoneRow({
  block,
  modelLabel,
  answer,
  answerOnly,
  onAnswerOnly,
}: {
  block: Extract<Block, { kind: "reply" }>;
  /** Which model wrote it, in a chat that switched models (T-046). Known only once the reply is saved, so
   * it shows here: above the reply it would push the text down. */
  modelLabel?: string;
  answer: string | null;
  answerOnly: boolean;
  /** Absent when there is nothing but the answer. */
  onAnswerOnly?: (only: boolean) => void;
}) {
  const toast = useToast();
  const [copied, setCopied] = useState(false);
  const steps = block.parts.reduce(
    (n, p) => n + (p.kind === "work" ? p.items.filter((i) => i.kind === "step").length : 0),
    0,
  );
  const facts = [
    block.worked ? `Done in ${formatElapsed(block.worked.seconds)}` : steps > 0 && "Done",
    steps > 0 && `${steps} ${steps === 1 ? "step" : "steps"}`,
    block.worked?.peakMb && `peak ${formatMb(block.worked.peakMb)} RAM`,
    modelLabel,
  ].filter(Boolean);
  return (
    <div className="flex min-h-7 flex-wrap items-center gap-x-1 text-[12px] text-text-muted">
      {facts.length > 0 && (
        <span className="mr-1.5 flex items-center gap-2 tabular-nums">
          <Icon name="check" size={13} className="shrink-0" />
          {facts.join(", ")}
        </span>
      )}
      {/* On a phone these often start a line of their own. */}
      <span className="flex flex-wrap items-center gap-x-1 max-sm:-ml-2.75">
        {onAnswerOnly && (
          <Button
            variant="ghost"
            size="sm"
            icon={answerOnly ? "chev-d" : "chev-u"}
            aria-expanded={!answerOnly}
            onClick={() => onAnswerOnly(!answerOnly)}
          >
            {answerOnly ? "Show the work" : "Show only the answer"}
          </Button>
        )}
        {answer !== null && (
          <Button
            variant="ghost"
            size="sm"
            icon={copied ? "check" : "copy"}
            onClick={() =>
              void navigator.clipboard.writeText(stripNextPrompt(answer).trim()).then(
                () => {
                  setCopied(true);
                  setTimeout(() => setCopied(false), 1500);
                },
                () =>
                  toast.show({ tone: "danger", message: "Couldn't copy: Windows didn't allow the clipboard write." }),
              )
            }
          >
            {copied ? "Copied" : "Copy answer"}
          </Button>
        )}
      </span>
    </div>
  );
}
