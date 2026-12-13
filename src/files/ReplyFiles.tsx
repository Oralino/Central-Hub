// A reply with file cards (T-089): lines that are only a file path become cards in place, other
// paths the text mentions are listed as cards after it. Works on any model's text: it only
// reads the reply, then asks the back end whether each path is a file inside the chat's folder.
import { useEffect, useMemo, useState } from "react";
import { FileCard } from "../ui/FileCard";
import { Markdown } from "../ui/Markdown";
import type { FileProbe } from "./api";
import { files } from "./client";
import { openFile, openFolderTree } from "./open";
import {
  extLabel,
  fileKind,
  formatSize,
  baseName,
  dirName,
  layoutReply,
  normalKey,
  type FileKind,
  type PathCandidate,
} from "./paths";

/** Most mentioned-in-text cards listed after a reply. */
const MAX_MENTIONED = 8;
/** Wait for the text to settle (a reply streaming in changes every moment) before asking. */
const SETTLE_MS = 500;

interface Cached {
  probe: FileProbe;
  at: number;
}
const cache = new Map<string, Cached>();
const FRESH_MS = 4000;

const keyOf = (root: string, path: string) => `${root.toLowerCase()}|${normalKey(path)}`;

function useProbes(root: string, candidates: PathCandidate[]): Map<string, FileProbe> {
  const [, setTick] = useState(0);
  const paths = useMemo(() => [...new Set(candidates.map((c) => c.path))], [candidates]);
  const signature = paths.join("\n");
  useEffect(() => {
    const need = paths.filter((p) => {
      const hit = cache.get(keyOf(root, p));
      return !hit || Date.now() - hit.at > FRESH_MS;
    });
    if (!need.length) return;
    let live = true;
    const t = setTimeout(() => {
      files
        .probe(root, need)
        .then((res) => {
          const at = Date.now();
          res.forEach((r, i) => cache.set(keyOf(root, need[i]), { probe: r, at }));
          if (live) setTick((n) => n + 1);
        })
        .catch(() => undefined);
    }, SETTLE_MS);
    return () => {
      live = false;
      clearTimeout(t);
    };
    // `signature` stands for `paths`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [root, signature]);
  const out = new Map<string, FileProbe>();
  for (const p of paths) {
    const hit = cache.get(keyOf(root, p));
    if (hit) out.set(normalKey(p), hit.probe);
  }
  return out;
}

/** Kinds of file a name used in passing becomes a card for: the ones people open to look at. A source or
 * config file named in an explanation ("the fix is in ChatView.tsx") stays plain text; the same file on a
 * line of its own, as in a list of what changed, still becomes a card. */
const CARD_KINDS = new Set<FileKind>(["pdf", "image", "table", "doc", "audio", "video", "html", "archive", "markdown"]);

function Card({ root, c, probe, strict }: { root: string; c: PathCandidate; probe: FileProbe; strict: boolean }) {
  const name = baseName(probe.rel ?? c.path);
  const folder = dirName(probe.rel ?? c.path);
  if (probe.state === "file" && probe.rel) {
    const kind = fileKind(probe.rel);
    const editable = kind === "code" || kind === "text";
    const where = [folder || null, formatSize(probe.size), c.line ? `line ${c.line}` : null]
      .filter(Boolean)
      .join(" · ");
    return (
      <FileCard
        name={name}
        detail={where}
        tile={extLabel(probe.rel)}
        action={editable ? "Open" : "View"}
        title={probe.rel}
        onClick={() => openFile(root, probe.rel!, c.line, probe.size)}
      />
    );
  }
  if (probe.state === "dir" && probe.rel) {
    return (
      <FileCard
        name={name}
        detail={folder ? `Folder · ${folder}` : "Folder"}
        tile="DIR"
        action="Show"
        onClick={() => openFolderTree(root)}
      />
    );
  }
  if (!strict) return null;
  return (
    <FileCard
      name={name}
      detail={probe.reason ?? "This file can't be opened."}
      tile="?"
      missing
      action={probe.state === "missing" ? "Find" : undefined}
      onClick={probe.state === "missing" ? () => openFolderTree(root) : undefined}
    />
  );
}

function CardList({ root, items, strict }: { root: string; items: PathCandidate[]; strict: boolean }) {
  const probes = useProbes(root, items);
  const rows = items.map((c) => ({ c, p: probes.get(normalKey(c.path)) }));
  if (!strict) {
    // A mentioned path becomes a card only when the file is really there. One that is missing (moved,
    // deleted, or just a name the reply used in passing) stays the text it was: no card for nothing.
    const cards = rows
      .filter((x): x is { c: PathCandidate; p: FileProbe } => !!x.p)
      .filter(({ c, p }) => p.state === "file" && CARD_KINDS.has(fileKind(p.rel ?? c.path)));
    if (!cards.length) return null;
    return (
      <div className="my-3 flex flex-col gap-1.5" role="list" aria-label="Files">
        {cards.map(({ c, p }, i) => (
          <div role="listitem" key={`${c.path}-${i}`}>
            <Card root={root} c={c} probe={p} strict={false} />
          </div>
        ))}
      </div>
    );
  }
  // A line that was only a path becomes a card in place, but only once a file or folder is confirmed
  // (or a backticked or linked name the hub refuses, so the owner sees why). Until then, and for a
  // missing file or a plain line that is no file such as "React/Next.js", the line stays as the text it
  // was: nothing the model wrote disappears.
  return (
    <>
      {rows.map(({ c, p }, i) => {
        const card =
          p &&
          (p.state === "file" ||
            p.state === "dir" ||
            (c.source !== "bare" && (p.state === "blocked" || p.state === "unreadable")));
        if (!card || !p) return c.raw ? <Markdown key={`${c.path}-${i}`} text={c.raw} /> : null;
        return (
          <div className="my-1.5" role="listitem" key={`${c.path}-${i}`}>
            <Card root={root} c={c} probe={p} strict />
          </div>
        );
      })}
    </>
  );
}

/** Markdown with the reply's file paths as cards. Without a folder it is plain Markdown. */
export function ReplyWithFiles({ text, root, className }: { text: string; root: string | null; className?: string }) {
  const layout = useMemo(() => (root ? layoutReply(text) : null), [text, root]);
  if (!root || !layout) return <Markdown text={text} className={className} />;
  const { segments, mentioned } = layout;
  if (segments.every((s) => s.type === "text") && !mentioned.length)
    return <Markdown text={text} className={className} />;
  return (
    <div className={`min-w-0 ${className ?? ""}`}>
      {segments.map((s, i) =>
        s.type === "text" ? (
          s.text.trim() ? (
            <Markdown key={i} text={s.text} />
          ) : null
        ) : (
          <CardList key={i} root={root} items={s.paths} strict />
        ),
      )}
      {mentioned.length > 0 && <CardList root={root} items={mentioned.slice(0, MAX_MENTIONED)} strict={false} />}
    </div>
  );
}
