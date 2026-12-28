// Chat search (T-089, Ctrl+K): a palette that finds chats by title and by what was said in them,
// across every project, and opens the one picked. The search runs in the core (read-only),
// debounced here; a newer query drops an older answer.
import { useEffect, useRef, useState } from "react";
import { api } from "../chats/client";
import type { ChatHit } from "../chats/api";
import { formatAge, toTimestampMs } from "../lib/time";
import { Palette, type PaletteGroup } from "../ui";

const DEBOUNCE_MS = 200;

/** `text` with every word of `words` in a mark, case-insensitively. */
function Marked({ text, words }: { text: string; words: string[] }) {
  if (words.length === 0) return <>{text}</>;
  const pattern = new RegExp(`(${words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`, "gi");
  const lower = new Set(words.map((w) => w.toLowerCase()));
  return (
    <>
      {text.split(pattern).map((part, i) =>
        lower.has(part.toLowerCase()) ? (
          <mark key={i} className="rounded-xs bg-line-strong text-text">
            {part}
          </mark>
        ) : (
          part
        ),
      )}
    </>
  );
}

function ago(ms: number): string {
  const age = formatAge(toTimestampMs(ms));
  return age === "now" ? "now" : `${age} ago`;
}

function folderName(path: string | null): string {
  if (!path) return "No folder";
  return (
    path
      .replace(/[\\/]+$/, "")
      .split(/[\\/]/)
      .pop() || path
  );
}

export function ChatSearch({
  open,
  onClose,
  onOpenChat,
}: {
  open: boolean;
  onClose: () => void;
  onOpenChat: (chat: ChatHit["chat"]) => void;
}) {
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<ChatHit[]>([]);
  const [partial, setPartial] = useState(false);
  const [state, setState] = useState<"idle" | "searching" | "failed">("idle");
  const latest = useRef(0);

  useEffect(() => {
    if (!open) {
      setQuery("");
      setHits([]);
      setState("idle");
    }
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const q = query.trim();
    const mine = ++latest.current;
    if (q.length < 2) {
      setHits([]);
      setPartial(false);
      setState("idle");
      return;
    }
    setState("searching");
    const timer = setTimeout(() => {
      api
        .searchChats(q)
        .then((res) => {
          if (mine !== latest.current) return;
          setHits(res.hits);
          setPartial(res.partial);
          setState("idle");
        })
        .catch(() => {
          if (mine === latest.current) setState("failed");
        });
    }, DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [query, open]);

  const words = query.trim().split(/\s+/).filter(Boolean);
  const detail = (h: ChatHit) => (
    <>
      {folderName(h.chat.folder)}
      {h.snippet ? (
        <>
          : <Marked text={h.snippet} words={words} />
        </>
      ) : (
        `, ${ago(h.chat.updatedMs)}`
      )}
    </>
  );
  const item = (h: ChatHit) => ({
    id: `${h.chat.tool}:${h.chat.id}`,
    title: h.chat.title,
    detail: detail(h),
  });
  const groups: PaletteGroup[] = [
    { label: "Chats", items: hits.filter((h) => h.snippet).map(item) },
    { label: "Titles", items: hits.filter((h) => !h.snippet).map(item) },
  ];
  const q = query.trim();
  const status =
    q.length < 2
      ? "Type at least two letters to search titles and messages."
      : state === "failed"
        ? "The search didn't work. Try again."
        : state === "searching" && hits.length === 0
          ? "Searching…"
          : hits.length === 0
            ? "No chats match."
            : partial
              ? "Only the newest chats were searched. Add a word to narrow it."
              : undefined;
  return (
    <Palette
      open={open}
      onClose={onClose}
      query={query}
      onQuery={setQuery}
      placeholder="Search chats"
      label="Search chats"
      groups={groups}
      status={status}
      onPick={(id) => {
        const hit = hits.find((h) => `${h.chat.tool}:${h.chat.id}` === id);
        if (hit) {
          onClose();
          onOpenChat(hit.chat);
        }
      }}
    />
  );
}

/** Mounts the palette once and opens it on Ctrl+K from anywhere in the app. */
export function ChatSearchHost({ onOpenChat }: { onOpenChat: (chat: ChatHit["chat"]) => void }) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey || e.key.toLowerCase() !== "k") return;
      e.preventDefault();
      setOpen((o) => !o);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return <ChatSearch open={open} onClose={() => setOpen(false)} onOpenChat={onOpenChat} />;
}
