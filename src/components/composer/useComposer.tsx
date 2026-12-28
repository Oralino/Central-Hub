// The composer's extras (T-089), kept out of ChatView: attachments (paperclip, paste, drop),
// the `/` command menu, the `@` file picker, per-chat drafts and the mic. ChatView gives it
// the draft and a few facts about the chat; it gives back pieces to place around the text box.
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type ClipboardEvent,
  type DragEvent,
  type KeyboardEvent,
  type ReactNode,
  type SyntheticEvent,
} from "react";
import { composerApi, type ChatFile } from "../../chats/composerApi";
import { AttachChip, Button, Icon, Suggest, type SuggestGroup } from "../../ui";
import {
  MAX_ATTACHMENTS,
  MAX_FILE_BYTES,
  formatBytes,
  newAttachmentId,
  prepareAttachment,
  withAttachments,
  type Attachment,
} from "./attachments";
import { addCard } from "./cards";
import { loadDraft, saveDraft } from "./drafts";
import { fuzzyFiles, mentionAt, mentionText } from "./mention";
import { HUB_COMMANDS, likelyTypoOf, filterEntries, parseSlash, slashQuery, toEntries, type SlashEntry } from "./slash";
import { useVoice } from "./useVoice";

/** A command the Hub runs itself. `blocked` is why it can't run right now, if it can't. */
export interface HubAction {
  run: () => void;
  blocked: string | null;
}

export interface ComposerOptions {
  /** Chat key (`tool:id`), or null for a new chat. */
  chatKey: string | null;
  /** Skills and project commands only exist for Claude Code chats. */
  tool: string;
  folder: string | null;
  /** Why files can't be attached to this chat (a plain chat has no file tools), or null. */
  attachBlocked: string | null;
  draft: string;
  setDraft: (update: string | ((d: string) => string)) => void;
  /** Hub commands by name; a chat that can't run them leaves this empty. */
  hub: Record<string, HubAction>;
  /** Shows a short line near the box (used where there is no chat feed to hold a card). */
  onNote: (text: string | null) => void;
}

const FILE_TTL_MS = 30_000;
const COMMAND_TTL_MS = 60_000;
const fileCache = new Map<string, { at: number; files: ChatFile[]; truncated: boolean }>();
const commandCache = new Map<string, { at: number; entries: SlashEntry[] }>();
const EMPTY_ENTRIES: SlashEntry[] = [];

function age(ms: number): string {
  const min = Math.round((Date.now() - ms) / 60_000);
  if (min < 60) return min < 2 ? "just now" : `${min} min ago`;
  const h = Math.round(min / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  return d < 14 ? `${d} days ago` : "";
}

export function useComposer(o: ComposerOptions) {
  const { chatKey, tool, folder, attachBlocked, draft, setDraft, hub, onNote } = o;
  const key = chatKey ?? "new";
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  // ---- drafts -------------------------------------------------------------------------
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const [savedAs, setSavedAs] = useState<string | null>(null);
  // Restores the saved draft when the chat changes. Keeps what is typed when a new chat was
  // just given its id (the draft was cleared by the send, so nothing is lost either way).
  useEffect(() => {
    const stored = loadDraft(key);
    setDraft((d) => d || stored);
    setSavedAs(stored || null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  useEffect(() => {
    const k = key;
    const text = draft;
    const t = window.setTimeout(() => {
      saveDraft(k, text);
      setSavedAs(text.trim() ? text : null);
    }, 500);
    return () => window.clearTimeout(t);
  }, [draft, key]);
  // Saves at once when the chat changes or the view closes, so a quick switch loses nothing.
  useEffect(() => () => saveDraft(key, draftRef.current), [key]);
  const draftSaved = savedAs !== null && savedAs === draft && draft.trim() !== "";

  // ---- attachments --------------------------------------------------------------------
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [dragging, setDragging] = useState(false);
  // Attachments belong to the chat they were added in, and, for a new chat, to the folder they
  // were saved in: picking another folder leaves them behind (they live in the old one).
  const attachScope = key === "new" ? `new|${folder ?? ""}` : key;
  const attachScopeRef = useRef(attachScope);
  useEffect(() => {
    if (attachScopeRef.current !== attachScope) {
      attachScopeRef.current = attachScope;
      sentRef.current = null;
      setAttachments([]);
      // A note about attachments ("Pick a folder first") is stale once the folder or chat changed.
      onNote(null);
    }
  }, [attachScope, onNote]);
  // What the last send took, so a failed model switch right after it can give the chips back. It
  // belongs to one chat and one moment: another chat, or a failure long after, never gets them.
  const sentRef = useRef<{ scope: string; at: number; list: Attachment[] } | null>(null);
  const restoreAttachments = useCallback(() => {
    const sent = sentRef.current;
    sentRef.current = null;
    if (!sent || sent.list.length === 0) return;
    if (sent.scope !== attachScopeRef.current || Date.now() - sent.at > 30_000) return;
    setAttachments((now) => (now.length === 0 ? sent.list : now));
  }, []);

  const addFiles = useCallback(
    (files: File[]) => {
      if (files.length === 0) return;
      if (attachBlocked) {
        onNote(attachBlocked);
        return;
      }
      if (!folder) {
        onNote("Attachments need a project folder. Pick one first.");
        return;
      }
      // A chip that failed (empty file, too large) is not an attachment, so it takes no slot.
      let room = MAX_ATTACHMENTS - attachments.filter((a) => a.state !== "error").length;
      if (room <= 0) {
        onNote(`You can attach up to ${MAX_ATTACHMENTS} files to one message.`);
        return;
      }
      onNote(null);
      let failedRoom = MAX_ATTACHMENTS - attachments.filter((a) => a.state === "error").length;
      for (const file of files) {
        const id = newAttachmentId();
        const pasted = /^image\.(png|jpe?g|webp|gif)$/i.test(file.name);
        const named = pasted
          ? new File([file], `pasted-image-${Date.now() % 100000}.${file.type.split("/")[1] ?? "png"}`, {
              type: file.type,
            })
          : file;
        const isImg = file.type.startsWith("image/");
        // A file that cannot be taken is shown with its reason at once and uses up no slot.
        const refused = file.size > MAX_FILE_BYTES ? "Larger than 25 MB" : file.size === 0 ? "Empty file" : null;
        if (refused) {
          // Failed files get a chip with the reason, but not without end.
          if (failedRoom-- <= 0) continue;
          const kind = isImg ? "image" : "file";
          setAttachments((list) => [...list, { id, name: named.name, kind, state: "error", error: refused }]);
          continue;
        }
        if (room-- <= 0) {
          onNote(`Only the first ${MAX_ATTACHMENTS} files were attached.`);
          break;
        }
        setAttachments((list) => [...list, { id, name: named.name, kind: isImg ? "image" : "file", state: "busy" }]);
        prepareAttachment(named, folder)
          .then((patch) => {
            if (removedWhileBusy.current.delete(id)) {
              if (patch.path) void composerApi.deleteAttachment(folder, patch.path).catch(() => {});
              return;
            }
            setAttachments((list) => list.map((a) => (a.id === id ? { ...a, ...patch } : a)));
          })
          .catch((e: unknown) =>
            setAttachments((list) =>
              list.map((a) =>
                a.id === id ? { ...a, state: "error", error: typeof e === "string" ? e : "Couldn't save the file" } : a,
              ),
            ),
          );
      }
    },
    [attachments, folder, attachBlocked, onNote],
  );

  /** The chip's remove button: drops the chip and deletes the copy saved in the chat's folder, so
   * unsent files do not pile up there. A file that was sent is never removed this way. */
  const removeAttachment = (a: Attachment) => {
    setAttachments((list) => list.filter((x) => x.id !== a.id));
    if (a.path && folder) void composerApi.deleteAttachment(folder, a.path).catch(() => {});
    // Still being saved: there is no path yet, so the copy is deleted when the save finishes.
    else if (a.state === "busy") removedWhileBusy.current.add(a.id);
  };
  const removedWhileBusy = useRef(new Set<string>());

  const onPaste = (e: ClipboardEvent<HTMLTextAreaElement>) => {
    const files = Array.from(e.clipboardData.files);
    if (files.length === 0) return;
    e.preventDefault();
    addFiles(files);
  };
  const hasFiles = (e: DragEvent) => Array.from(e.dataTransfer.types).includes("Files");
  const dropProps = {
    onDragOver: (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      setDragging(true);
    },
    onDragLeave: (e: DragEvent) => {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDragging(false);
    },
    onDrop: (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      setDragging(false);
      addFiles(Array.from(e.dataTransfer.files));
    },
  };

  // ---- voice ---------------------------------------------------------------------------
  const voice = useVoice(
    (text) => text && setDraft((d) => (d && !/\s$/.test(d) ? `${d} ${text}` : `${d}${text}`)),
    onNote,
  );

  // ---- the / menu ---------------------------------------------------------------------
  // The list belongs to a folder: a chat in another folder never uses this one's commands.
  const [loaded, setLoaded] = useState<{ folder: string; entries: SlashEntry[] } | null>(null);
  const skillsHere = tool === "claudeCode";
  const folderKey = folder ?? "";
  const entries = loaded && loaded.folder === folderKey ? loaded.entries : EMPTY_ENTRIES;
  const entriesReady = loaded?.folder === folderKey;
  const loadEntries = useCallback(() => {
    if (!skillsHere) return;
    const cached = commandCache.get(folderKey);
    if (cached && Date.now() - cached.at < COMMAND_TTL_MS) {
      setLoaded({ folder: folderKey, entries: cached.entries });
      return;
    }
    composerApi
      .listCommands(folder)
      .then((list) => {
        const e = toEntries(list);
        commandCache.set(folderKey, { at: Date.now(), entries: e });
        setLoaded({ folder: folderKey, entries: e });
      })
      .catch(() => setLoaded({ folder: folderKey, entries: [] }));
  }, [folder, folderKey, skillsHere]);

  const allEntries = [...HUB_COMMANDS.filter((c) => c.name in hub), ...entries];

  // ---- caret, the @ picker -------------------------------------------------------------
  const [caret, setCaret] = useState(0);
  const [files, setFiles] = useState<{ files: ChatFile[]; truncated: boolean } | null>(null);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [active, setActive] = useState(0);

  const slash = slashQuery(draft);
  const mention = slash === null && folder ? mentionAt(draft, caret) : null;
  const suggestKind: "slash" | "mention" | null = slash !== null ? "slash" : mention ? "mention" : null;

  // Loads the list as soon as the draft starts with `/` (also a pasted `/review the diff`), so it is
  // there before Send is pressed.
  const startsWithSlash = draft.startsWith("/");
  useEffect(() => {
    if (startsWithSlash) loadEntries();
  }, [startsWithSlash, loadEntries]);
  const wantFiles = mention !== null;
  useEffect(() => {
    if (!wantFiles || !folder) return;
    const cached = fileCache.get(folder);
    if (cached && Date.now() - cached.at < FILE_TTL_MS) {
      setFiles(cached);
      return;
    }
    let alive = true;
    composerApi
      .listFiles(folder)
      .then((r) => {
        fileCache.set(folder, { at: Date.now(), ...r });
        if (alive) setFiles(r);
      })
      .catch(() => alive && setFiles({ files: [], truncated: false }));
    return () => {
      alive = false;
    };
  }, [wantFiles, folder]);

  const slashMatches = slash !== null ? filterEntries(allEntries, slash) : [];
  const fileMatches = mention && files ? fuzzyFiles(files.files, mention.query) : [];
  const dismissKey = `${suggestKind}:${slash ?? mention?.query ?? ""}`;
  const open =
    dismissed !== dismissKey &&
    ((suggestKind === "slash" && slashMatches.length > 0) || (suggestKind === "mention" && fileMatches.length > 0));
  useEffect(() => setActive(0), [dismissKey]);

  const slashIdOf = (e: SlashEntry) => `${e.group}:${e.name}`;
  const groups: SuggestGroup[] = !open
    ? []
    : suggestKind === "slash"
      ? [
          {
            label: "Hub",
            items: slashMatches
              .filter((e) => e.group === "hub")
              .map((e) => ({ id: slashIdOf(e), label: `/${e.name}`, hint: e.description })),
          },
          {
            label: "Your skills and commands",
            items: slashMatches
              .filter((e) => e.group !== "hub")
              .map((e) => {
                const meta = [e.group, e.scope === "project" ? "project" : ""].filter(Boolean).join(", ");
                return {
                  id: slashIdOf(e),
                  label: `/${e.name}`,
                  hint: [meta, e.description].filter(Boolean).join(": "),
                };
              }),
          },
        ].filter((g) => g.items.length > 0)
      : [
          {
            label: "Files in this project",
            items: fileMatches.map((f) => ({
              id: f.path,
              label: f.path,
              mono: true,
              icon: "file" as const,
              hint: age(f.modifiedMs),
            })),
          },
        ];
  const flat = groups.flatMap((g) => g.items.map((i) => i.id));
  const activeId = flat[Math.min(active, flat.length - 1)] ?? null;

  const pick = (id: string) => {
    if (suggestKind === "slash") {
      const entry = allEntries.find((e) => slashIdOf(e) === id);
      if (entry) setDraft(`/${entry.name} `);
    } else if (mention) {
      const end = mention.start + 1 + mention.query.length;
      const insert = `${mentionText(id)} `;
      setDraft((d) => d.slice(0, mention.start) + insert + d.slice(end));
      const next = mention.start + insert.length;
      setCaret(next);
      requestAnimationFrame(() => {
        const ta = textareaRef.current;
        if (ta) {
          ta.focus();
          ta.setSelectionRange(next, next);
        }
      });
      return;
    }
    requestAnimationFrame(() => {
      const ta = textareaRef.current;
      if (ta) {
        ta.focus();
        ta.setSelectionRange(ta.value.length, ta.value.length);
      }
    });
  };

  /** Called first from the text box's keydown. True when the key was used here. */
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>): boolean => {
    if (e.nativeEvent.isComposing) return false;
    if (open) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const step = e.key === "ArrowDown" ? 1 : -1;
        setActive((a) => (Math.min(a, flat.length - 1) + step + flat.length) % flat.length);
        return true;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setDismissed(dismissKey);
        return true;
      }
      if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
        // A command typed in full runs on Enter instead of being completed again.
        const exact = suggestKind === "slash" && allEntries.some((c) => c.name === slash);
        if (!(e.key === "Enter" && exact) && activeId) {
          e.preventDefault();
          pick(activeId);
          return true;
        }
      }
    }
    return false;
  };

  const onCaret = (e: SyntheticEvent<HTMLTextAreaElement>) => setCaret(e.currentTarget.selectionStart);
  const onChange = (e: ChangeEvent<HTMLTextAreaElement>) => {
    setCaret(e.target.selectionStart);
    setDismissed(null);
  };

  // ---- sending ------------------------------------------------------------------------
  /** The draft the owner was last warned about, so the same draft goes out on the second Enter. */
  const unknownWarned = useRef<string | null>(null);
  /** Handles a `/command` draft before it is sent. True when the draft was dealt with here
   * (a Hub command ran, or an unknown command was refused) and nothing should be sent. */
  const interceptSend = (): boolean => {
    if (attachments.some((a) => a.state === "busy")) {
      onNote("Wait a moment: an attachment is still being prepared.");
      return true;
    }
    const cmd = parseSlash(draft);
    if (!cmd) return false;
    const named = `/${cmd.name}`;
    const act = hub[cmd.name];
    const skill = skillsHere ? entries.find((e) => e.name === cmd.name) : undefined;
    if (act) {
      if (act.blocked) {
        addCard(key, { tone: "warning", command: named, text: act.blocked });
        return true;
      }
      setDraft("");
      act.run();
      return true;
    }
    if (skill) return false;
    if (HUB_COMMANDS.some((c) => c.name === cmd.name)) {
      onNote(`${named} works inside an open chat. Start one first.`);
      return true;
    }
    // Only Claude Code chats have commands. In another chat a leading `/word` is just text.
    if (!skillsHere) return false;
    // Commands from plugins and Claude Code's own (/code-review, /init, plugin:skill) are not in the
    // list, and the list may not be loaded yet. So a name is refused only when the list is loaded and
    // it is clearly a typo of a known command; anything else goes to Claude Code, which decides.
    const near = entriesReady ? likelyTypoOf(cmd.name, allEntries) : null;
    if (near) {
      const text = `No command called ${named}. Did you mean /${near}? Nothing was sent.`;
      if (chatKey) addCard(key, { tone: "warning", command: named, text });
      else onNote(text);
      return true;
    }
    // A name the hub cannot see may still be Claude Code's own command, so it is not refused, but a
    // typo such as `/sec` should not go out unnoticed either: the first Enter warns, the second sends.
    if (entriesReady && !allEntries.some((e) => e.name === cmd.name)) {
      if (unknownWarned.current !== draft) {
        unknownWarned.current = draft;
        onNote(`${named} isn't a command the hub can see. Press Enter again to send it to Claude Code as it is.`);
        return true;
      }
    }
    return false;
  };

  /** Called when a message really goes out: clears the attachments and notes which command
   * a skill was sent as. Returns the text to send, with the saved files listed under it. */
  const outgoing = (text: string): string => {
    const cmd = parseSlash(text);
    const skill = cmd && skillsHere ? entries.find((e) => e.name === cmd.name) : undefined;
    if (cmd && skill && chatKey) {
      addCard(key, {
        tone: "info",
        command: `/${cmd.name}`,
        text: `Sent to Claude Code as the ${skill.scope === "project" ? "project " : ""}${skill.group} /${cmd.name}.`,
      });
    }
    unknownWarned.current = null;
    const out = withAttachments(text, attachments);
    // A message that waited for its model can go out while another chat is open: that chat's files
    // and microphone are not part of it (T-180).
    if (attachScopeRef.current !== attachScope) return out;
    sentRef.current = attachments.length > 0 ? { scope: attachScope, at: Date.now(), list: attachments } : null;
    setAttachments([]);
    voice.cancel();
    return out;
  };

  // ---- voice --------------------------------------------------------------------------
  // The mic stops when the chat changes: words spoken for one chat must not land in another's draft.
  useEffect(() => voice.cancel, [key]); // eslint-disable-line react-hooks/exhaustive-deps

  // ---- pieces for the view ---------------------------------------------------------------
  const chips: ReactNode =
    attachments.length > 0 || dragging ? (
      <div className="mb-2 flex max-h-[7.5rem] flex-wrap gap-2 overflow-y-auto">
        {attachments.map((a) => (
          <AttachChip
            key={a.id}
            name={a.name}
            kind={a.kind}
            state={a.state}
            error={a.error}
            meta={
              a.bytes !== undefined
                ? a.originalBytes
                  ? `${formatBytes(a.bytes)} (shrunk from ${formatBytes(a.originalBytes)})`
                  : formatBytes(a.bytes)
                : undefined
            }
            onRemove={() => removeAttachment(a)}
          />
        ))}
        {dragging && (
          <span className="flex h-9 items-center gap-2 rounded-lg border border-dashed border-line-strong px-3 text-[12px] text-text-tertiary">
            <Icon name="plus" size={13} />
            Drop to attach
          </span>
        )}
      </div>
    ) : null;

  const popup: ReactNode = open ? (
    <Suggest
      label={suggestKind === "slash" ? "Commands" : "Files"}
      groups={groups}
      activeId={activeId}
      onPick={pick}
      onActive={(id) => setActive(Math.max(0, flat.indexOf(id)))}
      note={suggestKind === "mention" && files?.truncated ? "Showing the first files of a large folder." : undefined}
    />
  ) : null;

  const attachButtons: ReactNode = (
    <>
      <input
        ref={fileInputRef}
        type="file"
        multiple
        hidden
        onChange={(e) => {
          addFiles(Array.from(e.target.files ?? []));
          e.target.value = "";
        }}
      />
      <Button
        variant="ghost"
        size="lg"
        iconOnly
        icon="paperclip"
        aria-label="Attach files"
        tooltip={
          attachBlocked ??
          (folder ? "Attach files or images (or paste or drop them)" : "Attachments need a project folder")
        }
        disabled={!folder || attachBlocked !== null}
        onClick={() => fileInputRef.current?.click()}
      />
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
    </>
  );

  const listening: ReactNode = voice.listening ? (
    <p className="flex items-center gap-2 px-1 pt-1 text-[12px] text-text-muted" role="status">
      <span className="text-accent">Listening</span>
      <span className="min-w-0 truncate">{voice.interim || "Speak now. Press the mic to stop."}</span>
    </p>
  ) : null;

  const draftNote: ReactNode = draftSaved ? (
    <span className="flex items-center gap-1.5 text-[12px] text-text-muted">
      <Icon name="check" size={13} />
      Draft saved
    </span>
  ) : null;

  return {
    textareaRef,
    onChange,
    onCaret,
    onKeyDown,
    onPaste,
    dropProps,
    dragging,
    chips,
    popup,
    attachButtons,
    listening,
    draftNote,
    interceptSend,
    outgoing,
    restoreAttachments,
    /** Whether files are attached to the draft (a running reply can't take them, T-110). */
    hasAttachments: attachments.length > 0,
  };
}
