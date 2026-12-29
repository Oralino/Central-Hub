// Central's own Gemini chat (T-210): draws a GeminiChat from the approved mockup
// brain/design/mockups/gemini-chat-native.html. The unsent message belongs to GeminiWebView, so it
// survives status changes and a look at Google's page.
import { Badge, Button, Callout, Card, Icon, Menu, MenuButton, MenuItem, MenuNote, NavItem, Spinner } from "../ui";
import type { GeminiChat } from "./chat";
import { GeminiComposer } from "./GeminiComposer";
import { GeminiTranscript } from "./GeminiTranscript";

export interface GeminiChatScreenProps {
  gemini: GeminiChat;
  draft: string;
  onDraftChange: (update: string | ((prev: string) => string)) => void;
  /** Swaps this screen for Google's own page. */
  onShowPage: () => void;
  /** Opens Google's sign-in on its own page. */
  onSignIn: () => void;
  onOpenInBrowser: () => void;
  /** Starts a new Central chat with a reply; `question` is the message it answered. */
  onContinue: (question: string | null, reply: string) => void;
}

export default function GeminiChatScreen({
  gemini,
  draft,
  onDraftChange,
  onShowPage,
  onSignIn,
  onOpenInBrowser,
  onContinue,
}: GeminiChatScreenProps) {
  const title = gemini.title ?? "New chat";
  const inChat = gemini.status === "chat";

  return (
    // The chat list folds into the header by this view's own width, since the sidebar can be resized.
    <section aria-label="Gemini" className="@container flex min-h-0 min-w-0 bg-bg">
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <header className="flex h-13 shrink-0 items-center gap-2.5 border-b border-line px-5">
          <h1 title={title} className="min-w-0 truncate text-[15px] font-semibold text-text">
            {title}
          </h1>
          <span className="hidden shrink-0 @2xl:block">
            <Badge icon="sparkle">Gemini web</Badge>
          </span>
          <div className="flex-1" />
          {inChat && (
            <div className="flex items-center gap-1.5 @4xl:hidden">
              <Menu
                label="Your Gemini chats"
                placement="bottom-end"
                width={260}
                trigger={(trigger) => (
                  <MenuButton trigger={trigger} icon="chat" size="sm">
                    Chats
                  </MenuButton>
                )}
              >
                {gemini.chats.length === 0 ? (
                  <MenuNote>No chats yet</MenuNote>
                ) : (
                  gemini.chats.map((c) => (
                    <MenuItem key={c.id} checked={gemini.chatId === c.id} onSelect={() => gemini.openChat(c.id)}>
                      {c.title}
                    </MenuItem>
                  ))
                )}
              </Menu>
              <Button size="sm" iconOnly icon="plus" aria-label="New chat" onClick={gemini.newChat} />
            </div>
          )}
          <Button variant="ghost" size="sm" onClick={onShowPage}>
            Show Google's page
          </Button>
          <span className="shrink-0 @4xl:hidden">
            <Button size="sm" iconOnly icon="external" aria-label="Open in browser" onClick={onOpenInBrowser} />
          </span>
          <span className="hidden shrink-0 @4xl:block">
            <Button size="sm" icon="external" onClick={onOpenInBrowser}>
              Open in browser
            </Button>
          </span>
        </header>

        {inChat ? (
          <>
            <GeminiTranscript
              chatId={gemini.chatId}
              messages={gemini.messages}
              pending={gemini.pending}
              replying={gemini.replying}
              onLoadOlder={gemini.canLoadOlder ? gemini.loadOlder : null}
              loadingOlder={gemini.loadingOlder}
              onRetry={gemini.retry}
              onContinue={onContinue}
            />
            <GeminiComposer gemini={gemini} draft={draft} onDraftChange={onDraftChange} onShowPage={onShowPage} />
          </>
        ) : gemini.status === "loading" ? (
          <div className="flex flex-1 items-center justify-center p-6">
            <div role="status" className="flex items-center gap-2.5 text-[13px] text-text-secondary">
              <Spinner size={14} />
              <span>Opening Gemini</span>
            </div>
          </div>
        ) : gemini.status === "signed_out" ? (
          <div className="flex flex-1 items-center justify-center p-6">
            <Card className="flex w-full max-w-md flex-col gap-3 p-5">
              <h2 className="text-[15px] font-semibold text-text">Sign in to Gemini</h2>
              <p className="text-[12px] leading-relaxed text-text-tertiary">
                Sign in once on Google's own page. The login stays in Central's separate web view, and Central never
                reads your password or cookies.
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <Button variant="primary" size="sm" onClick={onSignIn}>
                  Sign in with Google
                </Button>
                <Button size="sm" icon="external" onClick={onOpenInBrowser}>
                  Open in browser
                </Button>
              </div>
            </Card>
          </div>
        ) : gemini.status === "changed" ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-4 p-6">
            <Card className="flex w-full max-w-md flex-col gap-3 p-5">
              <h2 className="flex items-center gap-2 text-[15px] font-semibold text-text">
                <Icon name="alert" size={16} className="shrink-0 text-warning" />
                <span>Gemini's page has changed</span>
              </h2>
              <p className="text-[12px] leading-relaxed text-text-tertiary">
                {draft
                  ? "Central couldn't find the message box, so nothing was sent. Your message is still here."
                  : "Central couldn't find the message box."}{" "}
                Use Google's page until Central is updated.
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <Button variant="primary" size="sm" onClick={onShowPage}>
                  Show Google's page
                </Button>
                <Button size="sm" onClick={gemini.reload}>
                  Try again
                </Button>
              </div>
            </Card>
            {draft.length > 0 && (
              <div className="w-full max-w-md rounded-xl border border-line bg-surface-card p-3 focus-within:border-accent focus-within:shadow-focus">
                <p className="mb-1.5 text-[11px] font-medium text-text-muted">Your unsent message</p>
                <textarea
                  readOnly
                  rows={3}
                  value={draft}
                  aria-label="Your unsent message"
                  className="max-h-40 w-full resize-none overflow-y-auto bg-transparent text-[13px] text-text-secondary outline-none"
                />
              </div>
            )}
          </div>
        ) : (
          <div className="flex flex-1 items-center justify-center p-6">
            <Callout tone="danger" className="w-full max-w-md">
              <div className="flex flex-col gap-2.5">
                <span>{gemini.error || "Couldn't open Gemini."}</span>
                <div>
                  <Button size="sm" onClick={gemini.reload}>
                    Try again
                  </Button>
                </div>
              </div>
            </Callout>
          </div>
        )}
      </div>

      {inChat && (
        <aside aria-label="Your Gemini chats" className="hidden w-66 shrink-0 flex-col border-l border-line @4xl:flex">
          <div className="flex shrink-0 items-center justify-between gap-2 px-3 pt-3.5 pb-2">
            <h2 className="truncate text-[13px] font-semibold text-text">Your Gemini chats</h2>
            <Button size="sm" icon="plus" onClick={gemini.newChat}>
              New chat
            </Button>
          </div>
          <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 pb-3">
            {gemini.chats.length === 0 ? (
              <p className="px-2 py-2 text-[12px] text-text-muted">No chats yet</p>
            ) : (
              gemini.chats.map((c) => (
                <NavItem
                  key={c.id}
                  label={c.title}
                  title={c.title}
                  current={gemini.chatId === c.id}
                  onClick={() => gemini.openChat(c.id)}
                />
              ))
            )}
          </div>
        </aside>
      )}
    </section>
  );
}
