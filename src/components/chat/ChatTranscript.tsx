// What a chat shows of its messages: the owner's bubbles, model switch markers and each reply with its
// fold, answer and notes. Used by ChatView.
import { memo, useMemo, type ReactNode } from "react";
import { stripHubNote, stripNextPrompt } from "../../chats/nextPrompt";
import { DecidedGroup, useDecided } from "../../approvals/ApprovalCards";
import { AnsweredGroup, useAnsweredQuestions } from "../QuestionCards";
import { ReplyWork } from "../ReplyWork";
import { useChatSubagents } from "../SubagentList";
import { type AnsweredBy, type ChatRef } from "../../chats/api";
import { useLiveChat, type PastTasks } from "../../chats/liveRuns";
import { splitAttached } from "../composer/attachedText";
import { foldTitle, hasFold, placeInReplies, type Block, type ReplyNote } from "../../chats/replyGroups";
import { foldStepLine } from "../ActivityTrail";
import { useChatFolder } from "../../files/folderContext";
import { StreamingReply } from "../../files/MarkdownBlocks";
import { ReplyQuestion } from "../../files/QuestionFence";
import { cleanEmbeds, fenceBareQuestions } from "../../files/directives";
import { isBareQuestion, lastQuestionSource } from "../../files/questions";
import { ReplyWithFiles } from "../../files/ReplyFiles";
import { Button, Icon, ProviderMark, ReplyFold, Tooltip, type FoldItem, type IconName } from "../../ui";

// Memoised (T-185): a streaming reply redraws the chat for every chunk, and a long one has
// hundreds of finished messages that must not be drawn again.
/** A sent message, with a "Steering" status while a message sent into a running reply is unread (T-110). The file list the hub adds for Claude Code (`withAttachments`) is shown as file
 * chips, not as the instruction text the agent reads. */
export const UserBubble = memo(function UserBubble({ text, steering = false }: { text: string; steering?: boolean }) {
  const { text: typed, files } = splitAttached(stripHubNote(text));
  return (
    <>
      <div className="max-w-[80%] self-end rounded-xl border border-line-strong bg-surface-raised px-4 py-2.5 text-[14px] break-words text-text">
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
          Steering · read after the current step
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
/** An agent's reply, rendered as Markdown (T-026) in the serif voice. */
const Reply = memo(function Reply({ text, live = false }: { text: string; live?: boolean }) {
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

function ToolLine({ tool, detail, refused }: { tool: string; detail?: string; refused?: boolean }) {
  return (
    <div
      className={`flex min-w-0 items-center gap-2 font-mono text-[12px] ${refused ? "text-warning" : "text-text-muted"}`}
    >
      <Icon name={refused ? "alert" : toolIcon(tool)} size={13} className="shrink-0" />
      <span className={`shrink-0 ${refused ? "" : "text-text-secondary"}`}>{refused ? `Refused: ${tool}` : tool}</span>
      {detail && (
        <span className="min-w-0 truncate" title={detail}>
          {detail}
        </span>
      )}
    </div>
  );
}

/** A refusal, stop, failure or cost limit notice of a reply: these stay in the chat because the owner may need to act. */
function NoteLine({ item, toolName }: { item: ReplyNote; toolName: string }) {
  switch (item.kind) {
    case "refused":
      return <ToolLine tool={item.tool} detail={item.detail} refused />;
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

/** The newest reply's fold, which "Jump to steps" scrolls to (T-116, T-119). */
export const NEWEST_FOLD_ID = "reply-fold-newest";

/** A saved chat's transcript, with each reply's subagents and finished task lists (T-149). Called
 * by ChatView; the new-chat view uses TranscriptBlocks directly. */
export function ChatTranscript({
  chat,
  doneTasks,
  ...props
}: Omit<Parameters<typeof TranscriptBlocks>[0], "workFor"> & {
  chat: ChatRef;
  /** The current task list once it is finished. */
  doneTasks: PastTasks | null;
}) {
  const subs = useChatSubagents(chat).filter((s) => s.hub);
  const pastTasks = useLiveChat(chat).pastTasks ?? [];
  const lists = doneTasks ? [...pastTasks, doneTasks] : pastTasks;
  const subsIn = placeInReplies(props.blocks, subs, (s) => s.startedMs);
  const tasksIn = placeInReplies(props.blocks, lists, (p) => p.atMs);
  return (
    <TranscriptBlocks
      {...props}
      workFor={(key) => <ReplyWork chat={chat} subs={subsIn.get(key) ?? []} taskLists={tasksIn.get(key) ?? []} />}
    />
  );
}

/** The transcript: the owner's messages, model switch markers and one block per reply (T-097). */
export function TranscriptBlocks({
  blocks,
  workFor,
  toolName,
  chatId,
  runStartedAt,
  onViewHandoff,
  stepsRequest,
  onNewestFoldOpen,
  onAnswerQuestion,
}: {
  blocks: Block[];
  /** What a reply started (T-149); absent before the chat exists. */
  workFor?: (replyKey: string) => ReactNode;
  toolName: string;
  chatId: string | null;
  runStartedAt: number | null;
  onViewHandoff: (h: { text: string; tokens?: number }) => void;
  /** Bumped by "Jump to steps" in the Working row: opens the newest reply's fold. */
  stepsRequest: number;
  /** Told whether the newest reply's fold is open (T-119). */
  onNewestFoldOpen: (open: boolean) => void;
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
          <UserBubble key={b.key} text={b.text} steering={b.steering} />
        ) : b.kind === "switch" ? (
          <div key={b.key} className="my-1 flex items-center gap-2.5 text-[11px] text-text-muted">
            <span aria-hidden="true" className="h-px flex-1 bg-line-strong" />
            <span className="shrink-0">{b.message.text}</span>
            {b.message.handoffText && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onViewHandoff({ text: b.message.handoffText ?? "", tokens: b.message.handoffTokens })}
              >
                View handoff
              </Button>
            )}
            <span aria-hidden="true" className="h-px flex-1 bg-line-strong" />
          </div>
        ) : (
          <ReplyView
            key={b.key}
            block={b}
            toolName={toolName}
            chatId={chatId}
            runStartedAt={runStartedAt}
            newest={b.key === newestKey}
            work={workFor?.(b.key)}
            stepsRequest={b.key === newestKey ? stepsRequest : 0}
            onFoldOpen={b.key === newestKey ? onNewestFoldOpen : undefined}
            questionAnswer={answerAfter(i)}
            onAnswerQuestion={b.key === newestKey ? onAnswerQuestion : undefined}
          />
        ),
      )}
    </>
  );
}

/** Which model wrote a Central API reply, and what was asked before it (T-195). */
function AnsweredLine({ by }: { by: AnsweredBy }) {
  const tried = by.tried ?? [];
  const name = (model: string) => <span className="font-mono break-all text-text-secondary">{model}</span>;
  return (
    <div className="flex items-center gap-1.5 text-xs text-text-muted" data-answered-by={by.model}>
      <ProviderMark provider={by.entryId} name={by.entryName} size="sm" />
      <p className="min-w-0">
        Answered by {name(by.model)}
        {tried.length === 1 && (
          <>
            , after {name(tried[0].model)} {tried[0].why}
          </>
        )}
        {tried.length > 1 && (
          <>
            , after{" "}
            <Tooltip
              content={
                <span className="flex flex-col gap-0.5">
                  {tried.map((t) => (
                    <span key={t.model}>
                      {t.model} {t.why}
                    </span>
                  ))}
                </span>
              }
            >
              <span
                tabIndex={0}
                className="rounded-sm underline decoration-dotted underline-offset-2 outline-none focus-visible:shadow-focus"
              >
                {tried.length} others didn&apos;t answer
              </span>
            </Tooltip>
          </>
        )}
      </p>
    </div>
  );
}

/** One reply: its fold (thoughts, progress texts, answered approvals and questions), then the answer, then
 * any refusal or failure. The newest reply's fold stays open once it is done (T-116). */
function ReplyView({
  block,
  toolName,
  chatId,
  runStartedAt,
  newest,
  work,
  stepsRequest,
  onFoldOpen,
  questionAnswer,
  onAnswerQuestion,
}: {
  block: Extract<Block, { kind: "reply" }>;
  toolName: string;
  chatId: string | null;
  runStartedAt: number | null;
  newest: boolean;
  /** Its subagents and finished task list (T-149). */
  work: ReactNode;
  stepsRequest: number;
  onFoldOpen?: (open: boolean) => void;
  /** The owner's message after this reply, which answers a question card in it (T-121). */
  questionAnswer: string | null;
  onAnswerQuestion?: (text: string) => Promise<void>;
}) {
  const answerText = block.answer?.text ?? "";
  const liveAnswer = Boolean(block.answer?.live && block.running);
  const question = useMemo(
    () => ({
      answer: questionAnswer,
      onAnswer: onAnswerQuestion,
      last: lastQuestionSource(replyText(stripNextPrompt(answerText, liveAnswer))),
    }),
    [questionAnswer, onAnswerQuestion, answerText, liveAnswer],
  );
  const decided = useDecided(chatId, block.running ? runStartedAt : null);
  const answered = useAnsweredQuestions(chatId, block.running ? runStartedAt : null);
  const extra =
    decided.length > 0 || answered.length > 0 ? (
      <>
        {answered.length > 0 && <AnsweredGroup records={answered} />}
        {decided.length > 0 && <DecidedGroup records={decided} />}
      </>
    ) : undefined;
  return (
    <>
      {hasFold(block, decided.length + answered.length) && (
        <ReplyFold
          id={newest ? NEWEST_FOLD_ID : undefined}
          title={foldTitle(block)}
          items={block.steps.map((s): FoldItem => {
            if (s.kind !== "step") return s;
            return { kind: "step", running: s.running, ...foldStepLine(s.tool, s.detail, s.running, s.denied) };
          })}
          running={block.running}
          defaultOpen={newest}
          openRequest={stepsRequest}
          extra={extra}
          onOpenChange={onFoldOpen}
        />
      )}
      {work}
      {block.answer && (
        <div className="flex flex-col gap-0.5">
          {block.answer.modelLabel && <span className="text-[11px] text-text-muted">{block.answer.modelLabel}</span>}
          <ReplyQuestion.Provider value={question}>
            <Reply text={block.answer.text} live={block.answer.live && block.running} />
          </ReplyQuestion.Provider>
        </div>
      )}
      {block.answered && block.answer && !block.running && <AnsweredLine by={block.answered} />}
      {block.notes.map((n, i) => (
        <NoteLine key={i} item={n} toolName={toolName} />
      ))}
    </>
  );
}

// Icon for a tool call line, by the tool's name (Read, Edit, Bash, start_job ...).
// Picks an icon for a tool from the words providers use in its name; first match wins.
const TOOL_ICONS: [words: string[], icon: IconName][] = [
  [["read", "view", "edit", "write"], "file"],
  [["grep", "search", "glob", "find"], "search"],
  [["bash", "command", "shell"], "terminal"],
  [["job", "task"], "jobs"],
  [["web", "fetch"], "cloud"],
];

function toolIcon(tool: string): IconName {
  const name = tool.toLowerCase();
  return TOOL_ICONS.find(([words]) => words.some((w) => name.includes(w)))?.[1] ?? "tool";
}
