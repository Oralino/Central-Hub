// Transcript for Central's native Gemini chat (T-210). Used by GeminiChatScreen to render the
// message list, memoised Markdown replies, per-reply actions, and follow-the-end scrolling.
import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState, type UIEvent } from "react";
import { UserBubble } from "../components/chat/ChatTranscript";
import { Button, EmptyState, Markdown, Spinner, useToast } from "../ui";
import type { GeminiMessage } from "./chat";

/** A scroll this soon after a user interaction counts as the reader scrolling away from the end. */
const SCROLLED_MS = 1000;

/** Follows the bottom of the Gemini transcript while the reader stays near it, and jumps back to
 * the end when sending a message or switching chats. Used by GeminiTranscript. */
function useGeminiFollowEnd(
  chatId: string | null,
  messages: GeminiMessage[],
  pending: string | null,
  replying: boolean,
) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const endEl = useRef<HTMLDivElement | null>(null);
  const follow = useRef(true);
  const touchedAt = useRef(-SCROLLED_MS);
  const lastTop = useRef(0);
  const observer = useRef<ResizeObserver | null>(null);

  const toEnd = useCallback(() => {
    endEl.current?.scrollIntoView({ block: "end" });
  }, []);

  const endRef = useCallback(
    (el: HTMLDivElement | null) => {
      endEl.current = el;
      observer.current?.disconnect();
      const box = scrollRef.current;
      if (!el?.parentElement || !box) return;
      observer.current = new ResizeObserver(() => {
        if (follow.current) toEnd();
      });
      observer.current.observe(el.parentElement);
      observer.current.observe(box);
    },
    [toEnd],
  );

  // Switching chats or sending a new message always resumes following the end.
  useEffect(() => {
    follow.current = true;
    touchedAt.current = -SCROLLED_MS;
    toEnd();
  }, [chatId, toEnd]);

  /** How far above the end the view was when older messages were asked for: it stays there. */
  const fromEnd = useRef<{ px: number; first: string | undefined } | null>(null);
  const keepPlace = () => {
    const box = scrollRef.current;
    if (!box) return;
    follow.current = false;
    fromEnd.current = { px: box.scrollHeight - box.scrollTop, first: messages[0]?.text };
  };
  useLayoutEffect(() => {
    const box = scrollRef.current;
    const from = fromEnd.current;
    if (!box || !from || messages[0]?.text === from.first) return;
    fromEnd.current = null;
    box.scrollTop = box.scrollHeight - from.px;
  }, [messages]);
  useEffect(() => {
    fromEnd.current = null;
  }, [chatId]);

  useEffect(() => {
    if (pending !== null) {
      follow.current = true;
      touchedAt.current = -SCROLLED_MS;
    }
    if (follow.current) toEnd();
  }, [messages, pending, replying, toEnd]);

  const onTouch = () => {
    touchedAt.current = performance.now();
  };

  const onScroll = (e: UIEvent<HTMLDivElement>) => {
    const box = e.currentTarget;
    const up = box.scrollTop < lastTop.current && performance.now() - touchedAt.current < SCROLLED_MS;
    lastTop.current = box.scrollTop;
    if (up || !follow.current) {
      follow.current = box.scrollHeight - box.scrollTop - box.clientHeight < 120;
    }
  };

  return {
    scrollRef,
    endRef,
    keepPlace,
    scrollProps: {
      onScroll,
      onWheelCapture: onTouch,
      onTouchMoveCapture: onTouch,
      onPointerDownCapture: onTouch,
      onKeyDownCapture: onTouch,
    },
  };
}

/** One Gemini reply in the serif voice, memoised so long chats do not re-render earlier replies
 * while a newer reply streams in. Used by GeminiTranscript. */
const GeminiReply = memo(function GeminiReply({
  text,
  question,
  isLast,
  showActions,
  onRetry,
  onContinue,
}: {
  text: string;
  question: string | null;
  isLast: boolean;
  showActions: boolean;
  onRetry: () => void;
  onContinue: (question: string | null, reply: string) => void;
}) {
  const toast = useToast();
  const [copied, setCopied] = useState(false);
  const copyTimer = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
    },
    [],
  );

  const handleCopy = () => {
    void navigator.clipboard.writeText(text).then(
      () => {
        setCopied(true);
        if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
        copyTimer.current = window.setTimeout(() => setCopied(false), 1500);
      },
      () => toast.show({ tone: "danger", message: "Couldn't copy: Windows didn't allow the clipboard write." }),
    );
  };

  return (
    <div className="group flex flex-col gap-1.5">
      <Markdown text={text} className="hub-leading font-voice text-[16px] text-text" />
      {showActions && (
        <div
          className={`-ml-2 flex flex-wrap items-center gap-0.5 ${
            isLast
              ? ""
              : "opacity-0 transition-opacity duration-150 group-focus-within:opacity-100 group-hover:opacity-100"
          }`}
        >
          <Button variant="ghost" size="sm" icon={copied ? "check" : "copy"} onClick={handleCopy}>
            {copied ? "Copied" : "Copy"}
          </Button>
          {isLast && (
            <Button variant="ghost" size="sm" icon="refresh" onClick={onRetry}>
              Try again
            </Button>
          )}
          <Button variant="ghost" size="sm" icon="chat" onClick={() => onContinue(question, text)}>
            Continue in a Central chat
          </Button>
        </div>
      )}
    </div>
  );
});

export interface GeminiTranscriptProps {
  chatId: string | null;
  messages: GeminiMessage[];
  pending: string | null;
  replying: boolean;
  /** Null when the chat's first message is already shown. */
  onLoadOlder: (() => void) | null;
  loadingOlder: boolean;
  onRetry: () => void;
  onContinue: (question: string | null, reply: string) => void;
}

/** Scrollable Gemini message feed with empty state, pending bubble and live reply status.
 * Used by GeminiChatScreen when status is "chat". */
export function GeminiTranscript({
  chatId,
  messages,
  pending,
  replying,
  onLoadOlder,
  loadingOlder,
  onRetry,
  onContinue,
}: GeminiTranscriptProps) {
  const { scrollRef, endRef, scrollProps, keepPlace } = useGeminiFollowEnd(chatId, messages, pending, replying);
  const empty = messages.length === 0 && pending === null && !replying;

  let lastReplyIndex = -1;
  for (let i = messages.length - 1; i >= 0; i--) {
    if (messages[i].role === "gemini") {
      lastReplyIndex = i;
      break;
    }
  }

  return (
    <div ref={scrollRef} {...scrollProps} className="flex min-h-0 flex-1 flex-col overflow-y-auto">
      {empty ? (
        <div className="flex flex-1 items-center justify-center px-6">
          <EmptyState icon="sparkle" title="What can Gemini help with?">
            Messages go through your Google account on Gemini web.
          </EmptyState>
        </div>
      ) : (
        <div className="mx-auto flex w-full max-w-3xl flex-col gap-3.5 px-6 py-6">
          {onLoadOlder && (
            <Button
              variant="ghost"
              size="sm"
              className="self-center"
              busy={loadingOlder}
              onClick={() => {
                keepPlace();
                onLoadOlder();
              }}
            >
              Load older messages
            </Button>
          )}
          {messages.map((msg, i) => {
            if (msg.role === "user") {
              return <UserBubble key={`u-${i}`} text={msg.text} />;
            }
            const isLast = i === lastReplyIndex;
            const prev = i > 0 ? messages[i - 1] : null;
            const question = prev?.role === "user" ? prev.text : null;
            return (
              <GeminiReply
                key={`g-${i}`}
                text={msg.text}
                question={question}
                isLast={isLast}
                showActions={!isLast || !replying}
                onRetry={onRetry}
                onContinue={onContinue}
              />
            );
          })}
          {pending !== null && <UserBubble text={pending} />}
          {(replying || pending !== null) && (
            <div role="status" className="flex items-center gap-2 text-[12px] text-text-tertiary">
              <Spinner />
              <span>Gemini is replying</span>
            </div>
          )}
          <div ref={endRef} />
        </div>
      )}
    </div>
  );
}
