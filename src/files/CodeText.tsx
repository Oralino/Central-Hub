// The text inside a reply's code box (T-220), drawn by CodeBox in MarkdownBlocks.tsx: coloured by
// language, or line by line for a diff. The text itself is never changed, so what is shown, selected
// and copied is what the model wrote.
import { useEffect, useRef, useState } from "react";
import { diffLines, isDiffLang, langExt, type DiffKind } from "./codeLang";
import type { Piece } from "./highlight";

/** Longer code stays plain, so one huge block can't hold up the chat. */
const MAX_CHARS = 50_000;
/** While a reply streams in, its code is coloured again at most this often. */
const STREAM_MS = 200;

// Finished blocks by language and code, so a block drawn again (the reply ended, the chat was
// reopened) has its colours at once. The oldest leaves first.
const MAX_CACHED = 100;
const cache = new Map<string, Piece[]>();
const keyOf = (ext: string, code: string) => `${ext}\n${code}`;
function remember(key: string, pieces: Piece[]) {
  cache.set(key, pieces);
  if (cache.size > MAX_CACHED) cache.delete(cache.keys().next().value!);
}

/** The code's coloured runs: null until they are ready, or when the code stays plain. Code that is still
 * growing keeps the colours it had, with the new end plain until the next pass. */
function usePieces(code: string, ext: string, streaming: boolean): readonly Piece[] | null {
  const [done, setDone] = useState<{ ext: string; code: string; pieces: Piece[] } | null>(null);
  const colourable = ext !== "" && code.length <= MAX_CHARS;
  const wanted = useRef({ code, ext, streaming });
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  /** Number of the newest pass; an older one that ends later, or after unmount, is dropped. */
  const pass = useRef(0);

  const cancel = () => {
    clearTimeout(timer.current);
    timer.current = undefined;
  };

  useEffect(
    () => () => {
      cancel();
      pass.current++;
    },
    [],
  );

  useEffect(() => {
    wanted.current = { code, ext, streaming };
    if (!colourable || cache.has(keyOf(ext, code))) return cancel();
    // While streaming, a pass already on its way takes the newest text. The finished text never waits for it.
    if (timer.current !== undefined && streaming) return;
    cancel();
    timer.current = setTimeout(
      () => {
        timer.current = undefined;
        const now = wanted.current;
        const mine = ++pass.current;
        void import("./highlight")
          .then((m) => m.highlight(now.code, now.ext))
          .then((pieces) => {
            if (!pieces) return;
            // Half-written code is not kept: it would fill the cache with every step of one block.
            if (!now.streaming) remember(keyOf(now.ext, now.code), pieces);
            if (mine === pass.current) setDone({ ext: now.ext, code: now.code, pieces });
          })
          .catch(() => undefined); // The code stays readable without colours.
      },
      streaming ? STREAM_MS : 0,
    );
  }, [code, ext, streaming, colourable]);

  if (!colourable) return null;
  const ready = cache.get(keyOf(ext, code));
  if (ready) return ready;
  if (done && done.ext === ext && code.startsWith(done.code))
    return [...done.pieces, [code.slice(done.code.length), ""]];
  return null;
}

const LINE: Record<DiffKind, string> = {
  add: "bg-success-tint",
  del: "bg-danger-tint",
  meta: "text-text-muted",
  same: "",
};
const SIGN: Partial<Record<DiffKind, string>> = { add: "text-success", del: "text-danger" };

/** A diff: added and removed lines tinted over the box's full width, keeping their + and - signs. */
function DiffText({ code }: { code: string }) {
  const lines = diffLines(code);
  return (
    <code className="block w-max min-w-full font-mono">
      {lines.map(({ kind, text }, i) => {
        const sign = SIGN[kind];
        return (
          <span key={i} className={`-mx-3.5 block px-3.5 ${LINE[kind]}`}>
            {sign ? <span className={sign}>{text[0]}</span> : null}
            {sign ? text.slice(1) : text}
            {i < lines.length - 1 && "\n"}
          </span>
        );
      })}
    </code>
  );
}

function ColouredText({ code, ext, streaming }: { code: string; ext: string; streaming: boolean }) {
  const pieces = usePieces(code, ext, streaming);
  return (
    <code className="font-mono">
      {pieces
        ? pieces.map(([text, className], i) =>
            className ? (
              <span key={i} className={className}>
                {text}
              </span>
            ) : (
              text
            ),
          )
        : code}
    </code>
  );
}

export function CodeText({ code, lang, streaming }: { code: string; lang: string; streaming: boolean }) {
  if (isDiffLang(lang)) return <DiffText code={code} />;
  return <ColouredText code={code} ext={langExt(lang)} streaming={streaming} />;
}
