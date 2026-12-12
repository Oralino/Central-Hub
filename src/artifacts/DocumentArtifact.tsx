// Document artifact (T-069): Markdown and Word files as a page, with an outline, and the
// agent's changes since the previous version shown as suggestions to accept or reject.
// Markdown can be edited as source (Ctrl+S, with formatting buttons) and rejecting a
// suggestion writes the old paragraph back; Word files (.docx, converted with mammoth when
// they open) are read-only here and open in Word from the header. Comments go to the
// agent through the chat. mammoth and the Markdown editor load only when needed.
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import type { Element, ElementContent, Root, RootContent } from "hast";
import { EditorState, StateEffect } from "@codemirror/state";
import { EditorView, keymap, lineNumbers } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { Button, Icon, Menu, MenuButton, MenuItem, MenuSeparator, Segmented, textareaClass, useToast } from "../ui";
import { api } from "./client";
import { hubHighlight, hubTheme, languageFor } from "./codemirror";
import { blockHunks, diffWords, rejectHunk, slug, splitBlocks, type Hunk } from "./docDiff";
import { BodyState, SubHeader, VersionPicker, useArtifactExport, versionLabel } from "./parts";
import type { BodyProps } from "./ArtifactPanel";
import { addVersion, baseName, refreshArtifact, sendToAgent, takePendingSource, type FileSpec } from "./store";

type Mode = "read" | "edit";

const isDocx = (p: string) => /\.docx$/i.test(p);

interface Heading {
  id: string;
  text: string;
  level: number;
}

function textOf(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textOf).join("");
  if (node && typeof node === "object" && "props" in node)
    return textOf((node as { props: { children?: ReactNode } }).props.children);
  return "";
}

/** Document typography: Newsreader body, Geist headings, as in the mockup. */
const doc: Components = {
  h1: ({ children }) => (
    <h1 id={slug(textOf(children))} className="mt-8 mb-3 font-sans text-[26px] font-semibold text-text first:mt-0">
      {children}
    </h1>
  ),
  h2: ({ children }) => (
    <h2 id={slug(textOf(children))} className="mt-7 mb-3 font-sans text-[21px] font-semibold text-text first:mt-0">
      {children}
    </h2>
  ),
  h3: ({ children }) => (
    <h3 id={slug(textOf(children))} className="mt-6 mb-2 font-sans text-[17px] font-semibold text-text first:mt-0">
      {children}
    </h3>
  ),
  h4: ({ children }) => <h4 className="mt-5 mb-2 font-sans text-[15px] font-semibold text-text">{children}</h4>,
  p: ({ children }) => <p className="my-3 first:mt-0 last:mb-0">{children}</p>,
  a: ({ children, href }) => (
    <a title={href} className="text-text underline decoration-line-strong underline-offset-2">
      {children}
    </a>
  ),
  ul: ({ children }) => <ul className="my-3 list-disc space-y-1 pl-6 marker:text-text-muted">{children}</ul>,
  ol: ({ children }) => <ol className="my-3 list-decimal space-y-1 pl-6 marker:text-text-muted">{children}</ol>,
  blockquote: ({ children }) => (
    <blockquote className="my-3 border-l-2 border-line-strong pl-4 text-text-secondary">{children}</blockquote>
  ),
  pre: ({ children }) => (
    <pre className="my-3 overflow-x-auto rounded-lg border border-line bg-surface-sunk px-3.5 py-3 font-mono text-[12.5px] leading-[1.55] text-text">
      {children}
    </pre>
  ),
  code: ({ className, children }) =>
    className?.startsWith("language-") || String(children ?? "").includes("\n") ? (
      <code className="font-mono">{children}</code>
    ) : (
      <code className="rounded-sm bg-surface-raised px-1.5 py-px font-mono text-[0.85em] text-text">{children}</code>
    ),
  table: ({ children }) => (
    <div className="my-4 overflow-x-auto rounded-lg border border-line">
      <table className="w-full border-collapse font-sans text-[13px]">{children}</table>
    </div>
  ),
  th: ({ children }) => (
    <th className="border-b border-line bg-surface-raised px-3 py-2 text-left font-medium text-text">{children}</th>
  ),
  td: ({ children }) => <td className="border-b border-line px-3 py-2 align-top text-text-secondary">{children}</td>,
  hr: () => <hr className="my-6 border-line" />,
  // Images in an agent's document are not fetched from the network or disk here.
  img: ({ alt }) => (
    <span className="inline-flex items-center gap-1 rounded-sm border border-line px-1.5 text-[12px] text-text-muted">
      <Icon name="file" size={11} /> {alt || "image"}
    </span>
  ),
};

function Md({ text }: { text: string }) {
  return (
    <ReactMarkdown remarkPlugins={[remarkGfm]} components={doc}>
      {text}
    </ReactMarkdown>
  );
}

// Word-level changes are marked inside the Markdown source with private-use characters, so
// the paragraph still renders as Markdown (code, tables, links); `rehypeMarks` then turns
// the marked text into <ins>/<del>. Tokens that are only punctuation (table pipes, list
// dashes) stay unmarked so they keep their Markdown meaning.
const ADD = ["\uE000", "\uE001"];
const DEL = ["\uE002", "\uE003"];
const MARKS = /[\uE000-\uE003]/;

function markWords(before: string, after: string): string {
  let out = "";
  for (const part of diffWords(before, after)) {
    if (part.kind === "same") {
      out += part.text;
      continue;
    }
    const [open, close] = part.kind === "add" ? ADD : DEL;
    for (const tok of part.text.split(/(\s+)/)) {
      if (!tok || /^\s+$/.test(tok)) out += part.kind === "add" ? tok : tok ? " " : "";
      else if (/[\p{L}\p{N}]/u.test(tok)) out += open + tok + close;
      else if (part.kind === "add") out += tok;
    }
  }
  return out;
}

function rehypeMarks() {
  return (tree: Root) => {
    let mode: "ins" | "del" | null = null;
    const walk = (node: Root | Element) => {
      const next: (RootContent | ElementContent)[] = [];
      for (const child of node.children) {
        if (child.type === "text" && (mode || MARKS.test(child.value))) {
          for (const piece of child.value.split(/([\uE000-\uE003])/)) {
            if (piece === ADD[0]) mode = "ins";
            else if (piece === DEL[0]) mode = "del";
            else if (piece === ADD[1] || piece === DEL[1]) mode = null;
            else if (piece)
              next.push(
                mode
                  ? { type: "element", tagName: mode, properties: {}, children: [{ type: "text", value: piece }] }
                  : { type: "text", value: piece },
              );
          }
          continue;
        }
        if (child.type === "element") walk(child);
        next.push(child);
      }
      node.children = next as typeof node.children;
    };
    walk(tree);
  };
}

const marked: Components = {
  ...doc,
  ins: ({ children }) => <ins className="rounded-sm bg-success-tint text-success no-underline">{children}</ins>,
  del: ({ children }) => <del className="rounded-sm text-danger decoration-danger/70">{children}</del>,
};

/** A changed paragraph, with the words taken out struck and the words put in tinted. */
function Suggested({ h, active, onFocus }: { h: Hunk; active: boolean; onFocus: () => void }) {
  const one = h.removed.length === 1 && h.added.length === 1;
  return (
    <div
      id={`suggestion-${h.key}`}
      onClick={onFocus}
      className={`my-3 rounded-md border-l-2 py-1 pr-2 pl-3 ${active ? "border-l-text-secondary bg-surface-raised" : h.added.length ? "border-l-success" : "border-l-danger"}`}
    >
      {one ? (
        <ReactMarkdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeMarks]} components={marked}>
          {markWords(h.removed[0], h.added[0])}
        </ReactMarkdown>
      ) : (
        <>
          {h.removed.map((t, i) => (
            <div key={`r${i}`} className="text-danger line-through decoration-danger/70">
              <Md text={t} />
            </div>
          ))}
          {h.added.map((t, i) => (
            <Md key={`a${i}`} text={t} />
          ))}
        </>
      )}
    </div>
  );
}

type Mammoth = typeof import("mammoth");
type Purify = (typeof import("dompurify"))["default"];

async function readDocx(root: string, path: string): Promise<{ html: string; text: string }> {
  const [bytes, mammoth, purify] = await Promise.all([
    api.readBytes(root, path),
    import("mammoth") as Promise<Mammoth>,
    import("dompurify").then((m) => m.default as Purify),
  ]);
  const arrayBuffer = bytes instanceof ArrayBuffer ? bytes : new Uint8Array(bytes as unknown as number[]).buffer;
  const [{ value: html }, { value: text }] = await Promise.all([
    mammoth.convertToHtml({ arrayBuffer }, { ignoreEmptyParagraphs: true }),
    mammoth.extractRawText({ arrayBuffer }),
  ]);
  // Word files can hold links and images from anywhere: keep text structure only.
  const clean = purify.sanitize(html, {
    ALLOWED_TAGS: [
      "h1",
      "h2",
      "h3",
      "h4",
      "h5",
      "h6",
      "p",
      "strong",
      "b",
      "em",
      "i",
      "u",
      "s",
      "ul",
      "ol",
      "li",
      "table",
      "thead",
      "tbody",
      "tr",
      "th",
      "td",
      "br",
      "blockquote",
      "sup",
      "sub",
      "a",
    ],
    ALLOWED_ATTR: ["colspan", "rowspan"],
  });
  // Paragraphs in mammoth's raw text are separated by blank lines, like Markdown blocks.
  return { html: clean, text: text.replace(/\n{3,}/g, "\n\n").trim() + "\n" };
}

export default function DocumentArtifact({ artifact, active }: BodyProps) {
  const spec = artifact.spec as FileSpec;
  const toast = useToast();
  const docx = isDocx(spec.path);
  const [text, setText] = useState<string | null>(null);
  const [html, setHtml] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>("read");
  const [viewing, setViewing] = useState<number | null>(null);
  const [accepted, setAccepted] = useState<Set<string>>(new Set());
  const [reviewedN, setReviewedN] = useState<number | null>(null);
  const [focus, setFocus] = useState<string | null>(null);
  const [comment, setComment] = useState("");
  const [draft, setDraft] = useState<string | null>(null);
  const modified = useRef<number | null>(null);
  const page = useRef<HTMLDivElement>(null);
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);

  const firstRev = useRef(artifact.rev);
  useEffect(() => {
    let alive = true;
    // By revision, not a flag, so a second run of this effect (React's dev double-run)
    // still records the first load as "opened".
    const source = artifact.rev === firstRev.current ? "opened" : takePendingSource(artifact.id);
    (async () => {
      try {
        if (docx) {
          const d = await readDocx(spec.root, spec.path);
          if (!alive) return;
          setHtml(d.html);
          setText(d.text);
          addVersion(artifact.id, d.text, source);
        } else {
          const f = await api.readFile(spec.root, spec.path);
          if (!alive) return;
          if (f.text === null)
            throw new Error(f.tooLarge ? "This file is too large to show here." : "This file isn't text.");
          modified.current = f.modifiedMs;
          setText(f.text);
          addVersion(artifact.id, f.text, source);
        }
        setLoadError(null);
      } catch (e) {
        if (alive) setLoadError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      alive = false;
    };
  }, [artifact.rev, artifact.id, spec.root, spec.path, docx]);

  const versions = artifact.versions;
  const latestN = versions[versions.length - 1]?.n ?? 0;
  const shownN = viewing ?? latestN;
  const shown = viewing !== null ? (versions.find((v) => v.n === viewing)?.text ?? "") : (text ?? "");
  // Suggestions compare with the text before the agent's latest edit, so rejecting one (which
  // saves a new owner version) leaves the others open. A save from Edit mode reviews them all.
  const lastAgent = [...versions].reverse().find((v) => v.source === "agent" || v.source === "refresh");
  const baseN = viewing !== null ? shownN - 1 : Math.max((lastAgent?.n ?? 1) - 1, reviewedN ?? 0);
  const previous = baseN >= 1 && baseN < shownN ? versions.find((v) => v.n === baseN)?.text : undefined;
  const changeVersion = (viewing === null ? lastAgent : undefined) ?? versions.find((v) => v.n === shownN);
  const changeLabel = changeVersion ? versionLabel(changeVersion) : "";
  const blocks = useMemo(() => splitBlocks(shown), [shown]);
  const hunks = useMemo(
    () => (previous === undefined ? [] : blockHunks(splitBlocks(previous), blocks, baseN)),
    [previous, blocks, baseN],
  );
  const open = hunks.filter((h) => !accepted.has(h.key));
  const byStart = new Map(open.map((h) => [h.bi, h]));
  // Removed-only hunks sit before the block that now follows them.
  const headings: Heading[] = useMemo(() => {
    if (docx && html) {
      const d = new DOMParser().parseFromString(html, "text/html");
      return [...d.querySelectorAll("h1, h2, h3")].map((h) => ({
        id: slug(h.textContent ?? ""),
        text: h.textContent ?? "",
        level: Number(h.tagName[1]),
      }));
    }
    return blocks
      .map((b) => /^(#{1,3})\s+(.+)$/.exec(b.text.split("\n")[0]))
      .filter((m): m is RegExpExecArray => !!m)
      .map((m) => ({ id: slug(m[2]), text: m[2].replace(/[*_`]/g, ""), level: m[1].length }));
  }, [blocks, docx, html]);

  const words = shown.split(/\s+/).filter(Boolean).length;
  const tables = docx
    ? (html?.match(/<table/g)?.length ?? 0)
    : blocks.filter((b) => /^\|.*\|\s*\n\|[\s:|-]+\|/.test(b.text)).length;

  // Word headings get anchors after mammoth's HTML is on the page.
  useEffect(() => {
    if (!docx || !page.current) return;
    page.current.querySelectorAll("h1, h2, h3").forEach((h) => (h.id = slug(h.textContent ?? "")));
  }, [docx, html, mode]);

  const save = useCallback(
    async (body: string, what: string) => {
      try {
        const ms = await api.writeFile(spec.root, spec.path, body, modified.current);
        modified.current = ms;
        setText(body);
        setDraft(null);
        addVersion(artifact.id, body, "owner");
        toast.show({ tone: "success", message: what });
        return true;
      } catch (e) {
        toast.show({ tone: "danger", message: String(e) });
        return false;
      }
    },
    [spec.root, spec.path, artifact.id, toast],
  );
  const saveDraft = useCallback(() => {
    const body = view.current?.state.doc.toString();
    if (body === undefined || body === text) return;
    void save(body, `Saved ${baseName(spec.path)}`).then((ok) => ok && setReviewedN(latestN + 1));
  }, [save, text, spec.path, latestN]);
  const saveRef = useRef(saveDraft);
  saveRef.current = saveDraft;

  // Markdown source editor (Edit mode only).
  useEffect(() => {
    if (mode !== "edit" || !host.current || docx) return;
    const v = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: draft ?? text ?? "",
        extensions: [
          lineNumbers(),
          history(),
          EditorView.lineWrapping,
          keymap.of([
            {
              key: "Mod-s",
              preventDefault: true,
              run: () => {
                saveRef.current();
                return true;
              },
            },
            { key: "Mod-b", run: (ev) => wrap(ev, "**", "**") },
            { key: "Mod-i", run: (ev) => wrap(ev, "_", "_") },
            indentWithTab,
            ...defaultKeymap,
            ...historyKeymap,
          ]),
          hubTheme,
          hubHighlight,
          EditorView.updateListener.of((u) => u.docChanged && setDraft(u.state.doc.toString())),
        ],
      }),
    });
    view.current = v;
    void languageFor("doc.md")
      ?.load()
      .then((ext) => v.dispatch({ effects: StateEffect.appendConfig.of(ext) }));
    v.focus();
    return () => {
      v.destroy();
      view.current = null;
    };
  }, [mode, docx]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (active) view.current?.requestMeasure();
  }, [active]);

  const reject = async (h: Hunk) => {
    if (docx) return;
    await save(rejectHunk(blocks, h), "Change rejected: the earlier text is back");
  };

  const ask = () => {
    const quote = window.getSelection()?.toString().trim();
    const body = [`About ${spec.path}:`, quote ? `> ${quote.replace(/\n/g, "\n> ")}` : "", comment.trim()]
      .filter(Boolean)
      .join("\n\n");
    if (sendToAgent(body)) toast.show({ tone: "success", message: "Added to the chat's message box" });
    else
      void navigator.clipboard
        .writeText(body)
        .then(() =>
          toast.show({ tone: "info", message: "No chat is open here, so the comment was copied to the clipboard." }),
        );
    setComment("");
  };

  const exportHtml = () => {
    const inner = page.current?.innerHTML ?? "";
    return `<!DOCTYPE html><html><head><meta charset="utf-8"><title>${baseName(spec.path)}</title><style>body{font:16px/1.7 Georgia,serif;max-width:46rem;margin:3rem auto;padding:0 1.5rem;color:#1b1b1f}h1,h2,h3,h4{font-family:system-ui,sans-serif;line-height:1.3}table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:.4rem .6rem}pre{background:#f4f4f5;padding:.8rem;overflow:auto}</style></head><body>${inner}</body></html>`;
  };
  const printPdf = () => {
    const f = document.createElement("iframe");
    f.style.position = "fixed";
    f.style.width = "0";
    f.style.height = "0";
    f.style.border = "0";
    f.srcdoc = exportHtml();
    f.onload = () => {
      f.contentWindow?.print();
      setTimeout(() => f.remove(), 1000);
    };
    document.body.appendChild(f);
  };
  const download = (name: string, body: string) =>
    void api.download(name, body).then(
      (ok) => ok && toast.show({ tone: "success", message: `Saved ${name}` }),
      (e) => toast.show({ tone: "danger", message: String(e) }),
    );

  useArtifactExport(artifact.id, {
    text: () => (docx ? (text ?? "") : (draft ?? text ?? "")),
    fileName: docx ? baseName(spec.path).replace(/\.docx$/i, ".txt") : baseName(spec.path),
    openPath: spec.path,
  });

  if (loadError && text === null) return <BodyState error={loadError} onRetry={() => refreshArtifact(artifact.id)} />;
  if (text === null) return <BodyState loading />;

  const stem = baseName(spec.path).replace(/\.[^.]+$/, "");
  const dirty = draft !== null && draft !== text;
  const fmt =
    (pre: string, post = pre) =>
    () => {
      const v = view.current;
      if (v) wrap(v, pre, post);
    };
  const line = (prefix: string) => () => {
    const v = view.current;
    if (!v) return;
    const l = v.state.doc.lineAt(v.state.selection.main.head);
    v.dispatch({ changes: { from: l.from, insert: prefix } });
    v.focus();
  };

  return (
    <div className="@container flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            {!docx && (
              <Segmented
                size="sm"
                aria-label="Mode"
                value={mode}
                onChange={(m) => {
                  setMode(m);
                  setViewing(null);
                }}
                options={[
                  { value: "read", label: "Read" },
                  { value: "edit", label: "Edit" },
                ]}
              />
            )}
            {mode === "edit" && dirty && (
              <Button size="sm" variant="primary" icon="save" onClick={saveDraft}>
                Save
              </Button>
            )}
            {open.length > 0 && mode === "read" && (
              <Button
                size="sm"
                variant="ghost"
                icon="comment"
                onClick={() =>
                  document
                    .getElementById(`suggestion-${open[0].key}`)
                    ?.scrollIntoView({ block: "center", behavior: "smooth" })
                }
              >
                {open.length} suggestion{open.length === 1 ? "" : "s"}
              </Button>
            )}
            {mode === "read" && <VersionPicker versions={versions} viewing={viewing} onView={setViewing} />}
            <Menu
              label="Export"
              width={220}
              trigger={(t) => (
                <MenuButton trigger={t} icon="download">
                  Export
                </MenuButton>
              )}
            >
              {!docx && (
                <MenuItem onSelect={() => download(baseName(spec.path), draft ?? text)}>Markdown (.md)</MenuItem>
              )}
              <MenuItem onSelect={() => download(`${stem}.html`, exportHtml())}>Web page (.html)</MenuItem>
              <MenuSeparator />
              <MenuItem onSelect={printPdf}>Print or save as PDF…</MenuItem>
            </Menu>
          </>
        }
      >
        <span className="truncate text-text">{headings[0]?.text || stem}</span>
        <span className="shrink-0 font-mono">
          {docx ? "Word" : "Markdown"} · v{shownN}
          {docx ? " · read-only" : ""}
        </span>
      </SubHeader>
      {mode === "edit" && !docx && (
        <div className="flex h-9 shrink-0 items-center gap-0.5 border-b border-line px-2">
          <Button size="sm" variant="ghost" onClick={line("## ")}>
            Heading
          </Button>
          <Button size="sm" variant="ghost" aria-label="Bold" title="Bold (Ctrl+B)" onClick={fmt("**")}>
            <span className="font-semibold">B</span>
          </Button>
          <Button size="sm" variant="ghost" aria-label="Italic" title="Italic (Ctrl+I)" onClick={fmt("_")}>
            <span className="italic">I</span>
          </Button>
          <Button
            size="sm"
            variant="ghost"
            iconOnly
            icon="external"
            aria-label="Link"
            title="Link"
            onClick={fmt("[", "](https://)")}
          />
          <Button size="sm" variant="ghost" title="Bulleted list" onClick={line("- ")}>
            List
          </Button>
          <Button
            size="sm"
            variant="ghost"
            iconOnly
            icon="table"
            aria-label="Table"
            title="Table"
            onClick={() => {
              const v = view.current;
              if (!v) return;
              v.dispatch(v.state.replaceSelection("\n| Column | Column |\n| --- | --- |\n|  |  |\n"));
              v.focus();
            }}
          />
          <span className="flex-1" />
          <span className="pr-2 text-[11px] text-text-muted">{dirty ? "Unsaved · Ctrl+S" : "Saved"}</span>
        </div>
      )}
      <div className="flex min-h-0 flex-1">
        <nav
          aria-label="Outline"
          className="hidden w-48 shrink-0 flex-col overflow-y-auto border-r border-line bg-surface-sunk px-3 py-3 text-[12.5px] @min-[1000px]:flex"
        >
          <h3 className="pb-2 text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Outline</h3>
          {headings.length === 0 && <p className="text-text-muted">No headings.</p>}
          {headings.map((h, i) => (
            <Button
              key={i}
              size="sm"
              variant="ghost"
              className="w-full justify-start truncate"
              style={{ paddingLeft: `${8 + (h.level - 1) * 12}px` }}
              onClick={() =>
                page.current
                  ?.querySelector(`#${CSS.escape(h.id)}`)
                  ?.scrollIntoView({ block: "start", behavior: "smooth" })
              }
            >
              <span className="truncate">{h.text}</span>
            </Button>
          ))}
          <h3 className="pt-5 pb-1.5 text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Document</h3>
          <p className="text-text-muted">
            {words.toLocaleString()} words · {Math.max(1, Math.round(words / 230))} min read
            {tables ? ` · ${tables} table${tables === 1 ? "" : "s"}` : ""}
          </p>
        </nav>
        <div className="min-w-0 flex-1 overflow-auto bg-surface-sunk">
          {mode === "edit" && !docx ? (
            <div ref={host} className="h-full" />
          ) : (
            <article className="mx-auto my-5 max-w-[46rem] rounded-lg border border-line bg-surface-card px-8 py-8 font-voice text-[16px] leading-[1.7] text-text-secondary @min-[1000px]:px-12 @min-[1000px]:py-10">
              <div ref={page}>
                {docx && html !== null && open.length === 0 ? (
                  // Sanitised with DOMPurify to text structure only (see readDocx).
                  <div className="doc-html" dangerouslySetInnerHTML={{ __html: html }} />
                ) : (
                  blocks.map((b, i) => {
                    const h = byStart.get(i);
                    const removedHere = open.filter((x) => x.added.length === 0 && x.bi === i);
                    const extra = removedHere.map((r) => (
                      <Suggested key={r.key} h={r} active={focus === r.key} onFocus={() => setFocus(r.key)} />
                    ));
                    const inHunk = open.find((x) => x.added.length && i > x.bi && i < x.bi + x.added.length);
                    if (inHunk) return null;
                    if (h && h.added.length)
                      return (
                        <div key={i}>
                          {extra}
                          <Suggested h={h} active={focus === h.key} onFocus={() => setFocus(h.key)} />
                        </div>
                      );
                    return (
                      <div key={i}>
                        {extra}
                        {docx ? <p className="my-3">{b.text}</p> : <Md text={b.text} />}
                      </div>
                    );
                  })
                )}
                {open
                  .filter((x) => x.added.length === 0 && x.bi >= blocks.length)
                  .map((r) => (
                    <Suggested key={r.key} h={r} active={focus === r.key} onFocus={() => setFocus(r.key)} />
                  ))}
              </div>
            </article>
          )}
        </div>
        <aside className="flex w-60 shrink-0 flex-col gap-3 overflow-y-auto border-l border-line bg-surface-sunk p-3 text-[12px]">
          <div className="flex items-center justify-between">
            <h3 className="text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase">Suggestions</h3>
            {open.length > 1 && viewing === null && (
              <Button size="sm" variant="ghost" onClick={() => setAccepted(new Set(hunks.map((h) => h.key)))}>
                Accept all
              </Button>
            )}
          </div>
          {open.length === 0 && (
            <p className="text-text-muted">
              {previous === undefined
                ? "Changes the agent makes from now on show here, to accept or reject one by one."
                : `No open changes in ${changeLabel}.`}
            </p>
          )}
          {open.map((h) => (
            <div
              key={h.key}
              className={`flex flex-col gap-1.5 rounded-lg border p-3 ${focus === h.key ? "border-line-strong bg-surface-raised" : "border-line bg-surface-card"}`}
            >
              <Button
                size="sm"
                variant="ghost"
                className="-mx-2 justify-start font-medium text-text"
                onClick={() => {
                  setFocus(h.key);
                  document
                    .getElementById(`suggestion-${h.key}`)
                    ?.scrollIntoView({ block: "center", behavior: "smooth" });
                }}
              >
                <span className="truncate">{h.title}</span>
              </Button>
              <p className="line-clamp-2 text-text-muted">{h.detail}</p>
              <p className="text-[11px] text-text-tertiary">{changeLabel}</p>
              {viewing === null && (
                <div className="flex gap-2">
                  <Button
                    size="sm"
                    variant="danger"
                    disabled={docx}
                    title={
                      docx
                        ? "Word files are read-only here; open it in Word to undo this."
                        : "Put the earlier text back in the file"
                    }
                    onClick={() => void reject(h)}
                  >
                    Reject
                  </Button>
                  <Button size="sm" icon="check" onClick={() => setAccepted((a) => new Set(a).add(h.key))}>
                    Accept
                  </Button>
                </div>
              )}
            </div>
          ))}
          <div className="mt-auto flex flex-col gap-2 border-t border-line pt-3">
            <label
              htmlFor={`doc-comment-${artifact.id}`}
              className="text-[11px] font-medium tracking-[0.08em] text-text-muted uppercase"
            >
              Comment for the agent
            </label>
            <textarea
              id={`doc-comment-${artifact.id}`}
              rows={3}
              className={textareaClass}
              placeholder="Select text in the page to quote it."
              value={comment}
              onChange={(e) => setComment(e.target.value)}
            />
            <Button size="sm" icon="comment" disabled={!comment.trim()} onClick={ask}>
              Send to the chat
            </Button>
          </div>
        </aside>
      </div>
    </div>
  );
}

/** Wraps the selection in `pre`/`post` (bold, italic, link). */
function wrap(v: EditorView, pre: string, post: string) {
  const r = v.state.selection.main;
  const sel = v.state.sliceDoc(r.from, r.to);
  v.dispatch({
    changes: { from: r.from, to: r.to, insert: pre + sel + post },
    selection: { anchor: r.from + pre.length, head: r.from + pre.length + sel.length },
  });
  v.focus();
  return true;
}
