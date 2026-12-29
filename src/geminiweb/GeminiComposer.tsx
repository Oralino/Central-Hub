// Message composer for Central's native Gemini chat (T-210). Used by GeminiChatScreen; keeps
// voice dictation, model picker, notice callout and double-send guard in one focused component.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useVoice } from "../components/composer/useVoice";
import { Button, Callout, Icon, Menu, MenuItem, MenuNote, Spinner, useToast } from "../ui";
import type { GeminiChat } from "./chat";

export interface GeminiComposerProps {
  gemini: GeminiChat;
  draft: string;
  onDraftChange: (update: string | ((prev: string) => string)) => void;
  onShowPage: () => void;
}

/** Bottom composer dock for sending messages to Gemini web, picking a mode and dictating.
 * Keeps draft state in the parent so unsent text survives status changes. */
export function GeminiComposer({ gemini, draft, onDraftChange, onShowPage }: GeminiComposerProps) {
  const toast = useToast();
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const draftRef = useRef(draft);
  draftRef.current = draft;

  const sendingRef = useRef(false);
  const [sending, setSending] = useState(false);

  const voice = useVoice(
    (text) => {
      if (!text) return;
      onDraftChange((d) => (d && !/\s$/.test(d) ? `${d} ${text}` : `${d}${text}`));
    },
    (message) => toast.show({ tone: "danger", message }),
  );

  // Stop dictation if the owner switches Gemini chats so words do not land in another chat.
  useEffect(() => {
    voice.cancel();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gemini.chatId]);

  // Grow and shrink the textarea with its text up to max-h-60.
  useLayoutEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [draft]);

  const handleSend = async () => {
    const text = draftRef.current;
    if (!text.trim() || gemini.replying || sendingRef.current) return;
    sendingRef.current = true;
    setSending(true);
    voice.cancel();
    try {
      const accepted = await gemini.send(text);
      if (accepted && draftRef.current === text) {
        onDraftChange("");
      }
    } finally {
      sendingRef.current = false;
      setSending(false);
    }
  };

  return (
    <div className="mx-auto w-full max-w-3xl shrink-0 px-6 pb-4">
      {gemini.notice && (
        <Callout tone="warning" className="mb-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="min-w-0 flex-1">{gemini.notice}</span>
            <div className="flex shrink-0 items-center gap-1">
              <Button variant="secondary" size="sm" onClick={onShowPage}>
                Show Google's page
              </Button>
              <Button
                variant="ghost"
                size="sm"
                iconOnly
                icon="x"
                aria-label="Dismiss notice"
                onClick={gemini.clearNotice}
              />
            </div>
          </div>
        </Callout>
      )}
      <div className="rounded-xl border border-line-strong bg-surface-card px-3 pt-3 pb-2.5 transition-[border-color,box-shadow] duration-[120ms] focus-within:border-accent focus-within:shadow-focus">
        <textarea
          ref={textareaRef}
          rows={1}
          value={draft}
          onChange={(e) => onDraftChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              if (!gemini.replying) void handleSend();
            }
          }}
          placeholder="Message Gemini"
          aria-label="Message Gemini"
          className="max-h-60 min-h-8 w-full resize-none overflow-y-auto bg-transparent px-1 py-1 text-[14px] text-text outline-none placeholder:text-text-muted focus-visible:shadow-none!"
        />
        {voice.listening && (
          <p className="flex items-center gap-2 px-1 pt-1 text-[12px] text-text-muted" role="status">
            <span className="text-accent">Listening</span>
            <span className="min-w-0 truncate">{voice.interim || "Speak now. Press the mic to stop."}</span>
          </p>
        )}
        <div className="mt-1.5 flex items-center gap-1">
          {voice.supported && (
            <Button
              variant="ghost"
              size="lg"
              iconOnly
              icon="mic"
              aria-label={voice.listening ? "Stop dictating" : "Dictate a message"}
              aria-pressed={voice.listening}
              tooltip={voice.listening ? "Stop dictating" : "Dictate a message"}
              className={voice.listening ? "border-accent! bg-accent-tint! text-accent!" : ""}
              onClick={() => {
                textareaRef.current?.focus();
                voice.toggle();
              }}
            />
          )}
          <div className="flex-1" />
          <Menu
            label="Gemini model"
            placement="top-end"
            width={270}
            onOpen={gemini.loadModes}
            trigger={(trigger) => (
              <Button
                {...trigger}
                variant="ghost"
                size="sm"
                icon="sparkle"
                disabled={gemini.replying}
                className="min-w-0 shrink!"
              >
                <span className="truncate">{gemini.mode ?? "Model"}</span>
                <Icon name="chev-d" size={12} className="shrink-0 text-text-muted" />
              </Button>
            )}
          >
            {gemini.modes === null ? (
              <MenuNote>
                <span className="flex items-center gap-2">
                  <Spinner />
                  Loading models
                </span>
              </MenuNote>
            ) : gemini.modes.length === 0 ? (
              <MenuNote>No models available</MenuNote>
            ) : (
              gemini.modes.map((m) => (
                <MenuItem
                  key={m.id}
                  checked={m.current}
                  disabled={!m.available}
                  description={m.detail || undefined}
                  onSelect={() => gemini.setMode(m.id)}
                >
                  {m.label}
                </MenuItem>
              ))
            )}
          </Menu>
          {gemini.replying ? (
            <Button size="lg" icon="stop" onClick={gemini.stop}>
              Stop
            </Button>
          ) : (
            <Button
              variant="primary"
              size="lg"
              iconOnly
              icon="send"
              aria-label="Send"
              title="Send (Enter)"
              disabled={!draft.trim() || sending}
              onClick={() => void handleSend()}
            />
          )}
        </div>
      </div>
      <p className="pt-2 text-center text-[11px] text-text-muted">
        Gemini can make mistakes. Chats are saved in your Google account, not in Central.
      </p>
    </div>
  );
}
