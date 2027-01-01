// In-chat extension suggestion card and suggestion list hook (T-211).
// Shows open, dismissed, added (with sign-in and undo) and undone states inside a reply,
// and opens ReviewDialog on "Review and add".
import { useEffect, useState } from "react";
import type { AddedServer, CatalogueEntry, Plan, Suggestion, Tool } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import { TOOL_LABEL } from "./list";
import PreviewDialog from "./PreviewDialog";
import ReviewDialog from "./ReviewDialog";
import { entryInitial, entryMetaLine, followUpText, menuName, noServerText, trustCopy } from "./suggest";
import { getPhoneTransport } from "../phone/transport";
import { Badge, Button, Icon, Spinner } from "../ui";

function isPhoneApp(): boolean {
  return getPhoneTransport() !== null || Boolean(document.querySelector(".phone-shell"));
}

/** Subscribes to extension suggestions for a chat or new-chat run and re-lists on change. Called by
 * ChatView. `runId` is "" while a reply is being sent, which counts as no run, and an answer that
 * comes after the chat or run changed is dropped, so cards never land in another chat (T-221). */
export function useChatSuggestions(tool: Tool | null, chatId: string | null, runId: string | null): Suggestion[] {
  const [items, setItems] = useState<Suggestion[]>([]);

  const run = runId || null;

  useEffect(() => {
    if (!tool || (!chatId && !run)) {
      setItems([]);
      return;
    }
    let current = true;
    const reload = () => {
      api
        .listSuggestions(tool, chatId, run)
        .then((list) => {
          if (current) setItems(list);
        })
        .catch(() => {});
    };
    reload();
    const stop = api.onSuggestionsChanged(reload);
    return () => {
      current = false;
      stop();
    };
  }, [tool, chatId, run]);

  return items;
}

/** Merges newly added servers into a suggestion's existing list without duplicating by tool and changeId (T-212). */
function mergeAdded(existing: readonly AddedServer[], added: readonly AddedServer[]): AddedServer[] {
  const byKey = new Map<string, AddedServer>();
  for (const a of existing) byKey.set(`${a.tool}:${a.changeId}`, a);
  for (const a of added) byKey.set(`${a.tool}:${a.changeId}`, a);
  return [...byKey.values()];
}

/** One extension suggestion in a chat reply. Holds the review dialog itself, outside the card's
 * states: the card already says "added" while the dialog still waits for a sign-in. */
export function SuggestionCard({
  suggestion,
  onAdded,
}: {
  suggestion: Suggestion;
  onAdded?: (text: string, added: AddedServer[]) => void;
}) {
  const [reviewEntry, setReviewEntry] = useState<CatalogueEntry | null>(null);
  return (
    <>
      <CardBody suggestion={suggestion} onReview={setReviewEntry} onAdded={onAdded} />
      {reviewEntry && (
        <ReviewDialog
          entry={reviewEntry}
          tool={suggestion.tool}
          onClose={() => setReviewEntry(null)}
          onRecord={(added) => api.setSuggestion(suggestion.id, "added", mergeAdded(suggestion.added, added))}
          onDone={(added) =>
            onAdded?.(
              followUpText(
                reviewEntry.title,
                added.map((a) => a.tool),
              ),
              added,
            )
          }
        />
      )}
    </>
  );
}

/** The card in its open, dismissed, added and undone states. */
function CardBody({
  suggestion,
  onReview,
  onAdded,
}: {
  suggestion: Suggestion;
  onReview: (entry: CatalogueEntry) => void;
  onAdded?: (text: string, added: AddedServer[]) => void;
}) {
  const [showAll, setShowAll] = useState(false);
  const [undoTarget, setUndoTarget] = useState<{ server: AddedServer; plan: Plan } | null>(null);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [signingKey, setSigningKey] = useState<string | null>(null);
  const [rowErrors, setRowErrors] = useState<Record<string, string>>({});
  const phone = isPhoneApp();

  const firstTitle = suggestion.entries[0]?.title ?? "Extension";

  async function setStatus(status: Suggestion["status"], added: AddedServer[] = suggestion.added) {
    try {
      await api.setSuggestion(suggestion.id, status, added);
    } catch {
      // Event refresh keeps state aligned with the backend.
    }
  }

  async function startUndo(server: AddedServer) {
    const key = `${server.tool}:${server.changeId}`;
    setBusyKey(key);
    setRowErrors((prev) => {
      const copy = { ...prev };
      delete copy[key];
      return copy;
    });
    try {
      // Claude Code rewrites its config on every run, and Undo won't overwrite what changed since.
      // Then only this server is taken out; the preview shows it either way.
      const plan = await api
        .planChange({ op: "undo", changeId: server.changeId })
        .catch(() => api.planChange({ op: "removeMcp", id: `${server.tool}:mcp:${server.name}` }));
      setUndoTarget({ server, plan });
    } catch (e) {
      setRowErrors((prev) => ({ ...prev, [key]: errorText(e) }));
    } finally {
      setBusyKey(null);
    }
  }

  async function handleUndoApplied() {
    if (!undoTarget) return;
    const removed = undoTarget.server;
    setUndoTarget(null);
    const remaining = suggestion.added.filter((a) => !(a.tool === removed.tool && a.changeId === removed.changeId));
    await setStatus(remaining.length === 0 ? "undone" : "added", remaining);
  }

  /** Records that a server is signed in; the chat then carries on, as after an add. */
  async function signedIn(server: AddedServer, signIn: AddedServer["signIn"]) {
    const now = { ...server, signIn };
    const same = (a: AddedServer) => a.tool === server.tool && a.changeId === server.changeId;
    await setStatus(
      "added",
      suggestion.added.map((a) => (same(a) ? now : a)),
    );
    onAdded?.(followUpText(server.title || firstTitle, [server.tool]), [now]);
  }

  async function handleSignIn(server: AddedServer) {
    const key = `${server.tool}:${server.changeId}`;
    setSigningKey(key);
    setRowErrors((prev) => {
      const copy = { ...prev };
      delete copy[key];
      return copy;
    });
    try {
      const result = await api.signInExtension(server.tool, server.name);
      await signedIn(server, result);
    } catch (e) {
      setRowErrors((prev) => ({ ...prev, [key]: errorText(e) }));
    } finally {
      setSigningKey(null);
    }
  }

  if (suggestion.status === "dismissed") {
    return (
      <div className="flex flex-wrap items-center justify-between gap-2 text-[12px] text-text-muted">
        <span>Extension suggestion dismissed: {firstTitle}</span>
        <Button variant="ghost" size="sm" className="-mx-2.75" onClick={() => void setStatus("open")}>
          Show again
        </Button>
      </div>
    );
  }

  if (suggestion.status === "undone") {
    return <p className="text-[12px] text-text-muted">{firstTitle} was removed</p>;
  }

  if (suggestion.status === "added") {
    return (
      <div className="flex flex-col gap-2">
        {suggestion.added.map((server) => {
          const key = `${server.tool}:${server.changeId}`;
          const title = server.title || firstTitle;
          const err = rowErrors[key];
          const isSigning = signingKey === key;

          const inTool = server.signIn === "inTool";
          if (server.signIn === "needed" || inTool) {
            return (
              <div key={key} className="flex flex-col gap-1">
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line bg-surface-card px-3 py-2 text-[12px]">
                  <div className="flex min-w-0 items-center gap-2 text-text">
                    <Icon name="key" size={14} className="shrink-0 text-warning" />
                    <span className="min-w-0 break-words">
                      {title} needs you to sign in
                      {suggestion.added.length > 1 ? ` (${TOOL_LABEL[server.tool]})` : ""}
                    </span>
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5">
                    {inTool ? (
                      <Button size="sm" onClick={() => void signedIn(server, "done")}>
                        I've signed in
                      </Button>
                    ) : phone ? (
                      <span className="text-[11px] text-text-muted">Finish signing in on your PC.</span>
                    ) : isSigning ? (
                      <>
                        <Spinner size={13} />
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => {
                            api.cancelSignIn().catch(() => {});
                          }}
                        >
                          Skip for now
                        </Button>
                      </>
                    ) : (
                      <Button variant="primary" size="sm" onClick={() => void handleSignIn(server)}>
                        Sign in
                      </Button>
                    )}
                    {server.undoable && (
                      <Button
                        variant="ghost"
                        size="sm"
                        busy={busyKey === key}
                        disabled={isSigning}
                        onClick={() => void startUndo(server)}
                      >
                        Undo
                      </Button>
                    )}
                  </div>
                </div>
                {inTool && (
                  <p className="px-1 text-[11px] text-text-muted">
                    Central can't start this sign-in. Run agy in a terminal, type /mcp, pick {menuName(server.name)} and
                    choose Authenticate.
                  </p>
                )}
                {err && (
                  <p role="alert" className="px-1 text-[12px] wrap-anywhere text-danger">
                    {err}
                  </p>
                )}
              </div>
            );
          }

          return (
            <div key={key} className="flex flex-col gap-1">
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line bg-surface-card px-3 py-2 text-[12px]">
                <div className="flex min-w-0 items-center gap-2 text-text">
                  <Icon name="check" size={14} className="shrink-0 text-success" />
                  <span className="min-w-0 break-words">
                    {title} added to {TOOL_LABEL[server.tool]}
                  </span>
                </div>
                {server.undoable && (
                  <Button variant="ghost" size="sm" busy={busyKey === key} onClick={() => void startUndo(server)}>
                    Undo
                  </Button>
                )}
              </div>
              {server.signIn === "noServer" && (
                <p className="px-1 text-[11px] text-text-muted">{noServerText(title, server.tool)}</p>
              )}
              {err && (
                <p role="alert" className="px-1 text-[12px] wrap-anywhere text-danger">
                  {err}
                </p>
              )}
            </div>
          );
        })}

        {undoTarget && (
          <PreviewDialog
            plan={undoTarget.plan}
            onCancel={() => setUndoTarget(null)}
            onApplied={() => void handleUndoApplied()}
          />
        )}
      </div>
    );
  }

  // Open state
  const visible = showAll ? suggestion.entries : suggestion.entries.slice(0, 1);
  const hiddenCount = suggestion.entries.length - 1;

  return (
    <div className="flex flex-col gap-1.5">
      <div className="@container rounded-xl border border-line bg-surface-card p-3.5">
        <div className="flex items-center gap-2 text-[13px] font-medium text-text">
          <Icon name="extensions" size={14} className="shrink-0 text-text-secondary" />
          <span>Add an extension?</span>
        </div>

        {suggestion.reason.trim() && (
          <p className="mt-2 text-[12px] whitespace-pre-wrap text-text-secondary">{suggestion.reason}</p>
        )}

        <div className="mt-3 flex flex-col divide-y divide-line">
          {visible.map((entry, idx) => {
            const trust = trustCopy(entry.trust);
            return (
              <div
                key={entry.id}
                className={`flex flex-col gap-2.5 @lg:flex-row @lg:items-center @lg:justify-between ${
                  idx > 0 ? "pt-3" : ""
                } ${idx < visible.length - 1 ? "pb-3" : ""}`}
              >
                <div className="flex min-w-0 items-start gap-2.5">
                  <div
                    aria-hidden="true"
                    className="flex size-8 shrink-0 items-center justify-center rounded-lg border border-line bg-surface-raised text-[13px] font-medium text-text"
                  >
                    {entryInitial(entry.title)}
                  </div>
                  <div className="flex min-w-0 flex-col gap-0.5">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-[13px] font-medium text-text">{entry.title}</span>
                      <Badge
                        tone={entry.trust === "publisherChecked" ? "success" : "neutral"}
                        icon={entry.trust === "publisherChecked" ? "check" : "shield"}
                      >
                        {trust.badge}
                      </Badge>
                    </div>
                    <p className="text-[12px] text-text-secondary">{entry.description}</p>
                    <p className="text-[11px] text-text-muted">{entryMetaLine(entry, suggestion.tool)}</p>
                  </div>
                </div>
                <div className="shrink-0 self-start pl-10.5 @lg:self-center @lg:pl-0">
                  <Button variant={idx === 0 ? "primary" : "secondary"} size="sm" onClick={() => onReview(entry)}>
                    Review and add
                  </Button>
                </div>
              </div>
            );
          })}
        </div>

        <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-line pt-2.5">
          <div>
            {hiddenCount > 0 && (
              <Button variant="ghost" size="sm" className="-ml-2.75" onClick={() => setShowAll((s) => !s)}>
                {showAll ? "Show fewer" : `Show ${hiddenCount} ${hiddenCount === 1 ? "other" : "others"}`}
              </Button>
            )}
          </div>
          <Button variant="ghost" size="sm" className="-mr-2.75" onClick={() => void setStatus("dismissed")}>
            Not now
          </Button>
        </div>
      </div>

      <p className="text-[11px] text-text-muted">Nothing is installed until you approve the next screen.</p>
    </div>
  );
}
