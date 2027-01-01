// Code artifact (T-064): one file of the project, highlighted and editable, with change bars
// against HEAD, search, folding, word wrap, Ctrl+S to save, and a version for each load
// after the agent edits it. Saving refuses to overwrite a file that changed on disk since it
// was loaded, so the agent's and the owner's edits never silently replace each other.
import { useCallback, useEffect, useRef, useState } from "react";
import { Compartment, EditorState, RangeSet, StateEffect, StateField } from "@codemirror/state";
import {
  EditorView,
  GutterMarker,
  drawSelection,
  gutter,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { bracketMatching, foldGutter, foldKeymap, indentOnInput } from "@codemirror/language";
import { highlightSelectionMatches, openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { Badge, Button, Callout, EmptyState, useToast } from "../ui";
import { api } from "./client";
import { hubHighlight, hubTheme, languageFor } from "./codemirror";
import { parseDiff } from "./diff";
import {
  BodyState,
  StatusLetter,
  SubHeader,
  VersionPicker,
  useArtifactExport,
  useUnsaved,
  versionLabel,
} from "./parts";
import { addVersion, baseName, isComponentFile, openArtifact, takePendingSource, type ArtifactSpec } from "./store";
import type { BodyProps } from "./ArtifactPanel";
import type { FileContent } from "./api";
import { useOpenExternal } from "../lib/useOpenExternal";

type CodeSpec = Extract<ArtifactSpec, { kind: "code" }>;

class ChangeMarker extends GutterMarker {
  constructor(readonly kind: "add" | "mod" | "del") {
    super();
  }
  eq(other: ChangeMarker) {
    return other.kind === this.kind;
  }
  toDOM() {
    const el = document.createElement("div");
    el.className = `cm-change-${this.kind}`;
    return el;
  }
}

const setChanges = StateEffect.define<Map<number, "add" | "mod" | "del">>();
const changesField = StateField.define<RangeSet<GutterMarker>>({
  create: () => RangeSet.empty,
  update(value, tr) {
    for (const e of tr.effects) {
      if (e.is(setChanges)) {
        const marks = [...e.value.entries()]
          .filter(([line]) => line >= 1 && line <= tr.state.doc.lines)
          .sort((a, b) => a[0] - b[0])
          .map(([line, kind]) => new ChangeMarker(kind).range(tr.state.doc.line(line).from));
        return RangeSet.of(marks);
      }
    }
    return value.map(tr.changes);
  },
});
const changeGutter = gutter({ class: "cm-change-gutter", markers: (v) => v.state.field(changesField) });

/** Lines of the new file that the diff against HEAD adds, changes, or removes after. */
function changedLines(diffText: string): Map<number, "add" | "mod" | "del"> {
  const out = new Map<number, "add" | "mod" | "del">();
  for (const f of parseDiff(diffText))
    for (const h of f.hunks) {
      let pendingDel = 0;
      let lastNew = h.newStart - 1;
      for (const l of h.lines) {
        if (l.type === "del") pendingDel++;
        else if (l.type === "add") {
          out.set(l.newNo!, pendingDel > 0 ? "mod" : f.status === "added" ? "add" : "add");
          if (pendingDel > 0) pendingDel--;
          lastNew = l.newNo!;
        } else if (l.type === "context") {
          if (pendingDel > 0 && !out.has(lastNew)) out.set(Math.max(1, lastNew), "del");
          pendingDel = 0;
          lastNew = l.newNo!;
        }
      }
      if (pendingDel > 0 && !out.has(lastNew)) out.set(Math.max(1, lastNew), "del");
    }
  return out;
}

export default function CodeArtifact({ artifact, active }: BodyProps) {
  const openExternal = useOpenExternal();
  const spec = artifact.spec as CodeSpec;
  const toast = useToast();
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const loaded = useRef<FileContent | null>(null);
  const comps = useRef({ lang: new Compartment(), wrap: new Compartment(), readOnly: new Compartment() });
  const [file, setFile] = useState<FileContent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [wrap, setWrap] = useState(false);
  const [cursor, setCursor] = useState({ line: 1, col: 1 });
  const [lines, setLines] = useState(0);
  const [changed, setChanged] = useState(0);
  const [status, setStatus] = useState<string | null>(null);
  const [viewing, setViewing] = useState<number | null>(null);
  const [stale, setStale] = useState(false);
  const dirtyRef = useRef(false);
  dirtyRef.current = dirty;
  useUnsaved(artifact.id, dirty);
  const viewingRef = useRef<number | null>(null);
  viewingRef.current = viewing;
  /** The owner's unsaved text while an older version is shown in its place. */
  const draft = useRef<string | null>(null);
  const lang = languageFor(spec.path);

  const setDoc = useCallback((text: string) => {
    const v = view.current;
    if (!v) return;
    v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: text } });
    setDirty(false);
  }, []);

  const loadChanges = useCallback(async () => {
    try {
      const d = await api.diff(spec.root, null, spec.path);
      const marks = d.isRepo ? changedLines(d.diff) : new Map();
      setChanged(marks.size);
      view.current?.dispatch({ effects: setChanges.of(marks) });
      const t = await api.tree(spec.root).catch(() => null);
      setStatus(t?.files.find((f) => f.path === spec.path)?.status ?? null);
    } catch {
      // Change bars are a hint; the file still shows without them.
    }
  }, [spec.root, spec.path]);

  // Load (and reload on agent edits).
  const load = useCallback(
    async (source: "opened" | "agent" | "owner" | "refresh", force = false) => {
      try {
        const f = await api.readFile(spec.root, spec.path);
        setError(null);
        setFile(f);
        if (f.text === null) return;
        if (dirtyRef.current && source !== "opened" && !force) {
          setStale(true);
          return;
        }
        loaded.current = f;
        draft.current = null;
        // While an older version is shown, the new text waits for "Back to current".
        if (viewingRef.current === null) setDoc(f.text);
        else setDirty(false);
        setStale(false);
        addVersion(artifact.id, f.text, source);
        void loadChanges();
      } catch (e) {
        setError(String(e));
      }
    },
    [spec.root, spec.path, artifact.id, setDoc, loadChanges],
  );

  // Create the editor once.
  useEffect(() => {
    if (!host.current) return;
    const c = comps.current;
    const v = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: "",
        extensions: [
          changesField,
          changeGutter,
          lineNumbers(),
          foldGutter({
            markerDOM: (open) => {
              const el = document.createElement("span");
              el.textContent = open ? "▾" : "▸";
              return el;
            },
          }),
          highlightActiveLineGutter(),
          highlightSpecialChars(),
          history(),
          drawSelection(),
          indentOnInput(),
          bracketMatching(),
          highlightActiveLine(),
          highlightSelectionMatches(),
          search({ top: true }),
          // The find bar's own words are all lower case; the app uses sentence case.
          EditorState.phrases.of({
            next: "Next",
            previous: "Previous",
            all: "All",
            "match case": "Match case",
            regexp: "Regular expression",
            "by word": "Whole word",
            replace: "Replace",
            "replace all": "Replace all",
          }),
          keymap.of([
            {
              key: "Mod-s",
              preventDefault: true,
              run: () => {
                window.dispatchEvent(new CustomEvent(`artifact-save:${artifact.id}`));
                return true;
              },
            },
            indentWithTab,
            ...defaultKeymap,
            ...historyKeymap,
            ...foldKeymap,
            ...searchKeymap,
          ]),
          hubTheme,
          hubHighlight,
          c.lang.of([]),
          c.wrap.of([]),
          c.readOnly.of(EditorState.readOnly.of(false)),
          EditorView.updateListener.of((u) => {
            if (
              u.docChanged &&
              u.transactions.some(
                (tr) =>
                  tr.isUserEvent("input") ||
                  tr.isUserEvent("delete") ||
                  tr.isUserEvent("undo") ||
                  tr.isUserEvent("redo") ||
                  tr.isUserEvent("move"),
              )
            )
              setDirty(u.state.doc.toString() !== (loaded.current?.text ?? ""));
            if (u.docChanged || u.selectionSet) {
              const head = u.state.selection.main.head;
              const line = u.state.doc.lineAt(head);
              setCursor({ line: line.number, col: head - line.from + 1 });
              setLines(u.state.doc.lines);
            }
          }),
        ],
      }),
    });
    view.current = v;
    return () => {
      v.destroy();
      view.current = null;
    };
  }, [artifact.id]);

  // Language support loads on its own after the editor shows.
  useEffect(() => {
    let alive = true;
    lang
      ?.load()
      .then((ext) => alive && view.current?.dispatch({ effects: comps.current.lang.reconfigure(ext) }))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [lang?.name]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    view.current?.dispatch({ effects: comps.current.wrap.reconfigure(wrap ? EditorView.lineWrapping : []) });
  }, [wrap]);

  // First load and reloads when files under the folder change.
  const firstRev = useRef(true);
  useEffect(() => {
    if (firstRev.current) {
      firstRev.current = false;
      void load("opened");
    } else {
      void load(takePendingSource(artifact.id) as "agent" | "refresh");
    }
  }, [artifact.rev]); // eslint-disable-line react-hooks/exhaustive-deps

  // Jump to a requested line.
  useEffect(() => {
    const v = view.current;
    if (!v || !spec.line || !file?.text) return;
    const n = Math.min(Math.max(1, spec.line), v.state.doc.lines);
    const pos = v.state.doc.line(n).from;
    v.dispatch({ selection: { anchor: pos }, effects: EditorView.scrollIntoView(pos, { y: "center" }) });
  }, [spec.line, file?.text]);

  // Viewing an older version shows it read-only.
  const versions = artifact.versions;
  useEffect(() => {
    const v = view.current;
    if (!v) return;
    const old = viewing !== null ? versions.find((x) => x.n === viewing) : null;
    v.dispatch({ effects: comps.current.readOnly.reconfigure(EditorState.readOnly.of(!!old)) });
    const replace = (text: string) => v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: text } });
    if (old) {
      // Keep the owner's unsaved edits aside, so they come back with "Back to current".
      if (dirtyRef.current && draft.current === null) draft.current = v.state.doc.toString();
      replace(old.text);
    } else if (draft.current !== null) {
      replace(draft.current);
      draft.current = null;
      setDirty(true);
    } else if (loaded.current?.text != null) replace(loaded.current.text);
  }, [viewing]); // eslint-disable-line react-hooks/exhaustive-deps

  const save = useCallback(
    async (text?: string): Promise<boolean> => {
      const v = view.current;
      if (!v || saving) return false;
      const body = text ?? v.state.doc.toString();
      setSaving(true);
      try {
        const ms = await api.writeFile(spec.root, spec.path, body, loaded.current?.modifiedMs ?? null);
        loaded.current = { ...(loaded.current as FileContent), text: body, modifiedMs: ms };
        setDirty(false);
        setStale(false);
        addVersion(artifact.id, body, "owner");
        toast.show({ tone: "success", message: `Saved ${baseName(spec.path)}` });
        void loadChanges();
        return true;
      } catch (e) {
        toast.show({ tone: "danger", message: String(e) });
        return false;
      } finally {
        setSaving(false);
      }
    },
    [saving, spec.root, spec.path, artifact.id, toast, loadChanges],
  );

  useEffect(() => {
    const onSave = () => {
      if (viewing === null && dirtyRef.current) void save();
    };
    window.addEventListener(`artifact-save:${artifact.id}`, onSave);
    return () => window.removeEventListener(`artifact-save:${artifact.id}`, onSave);
  }, [artifact.id, save, viewing]);

  useEffect(() => {
    if (active) view.current?.requestMeasure();
  }, [active]);

  useArtifactExport(artifact.id, {
    text: () => view.current?.state.doc.toString() ?? "",
    fileName: baseName(spec.path),
    openPath: spec.path,
  });

  const restore = async () => {
    const old = versions.find((x) => x.n === viewing);
    if (!old) return;
    if (await save(old.text)) {
      // Restoring replaced the file, so it replaces unsaved edits too.
      draft.current = null;
      setViewing(null);
      setDoc(old.text);
    }
  };

  // Keep the owner's text, based on what is on disk now, so the next save writes over the
  // agent's version on purpose instead of being refused as a conflict.
  const keepMine = () => {
    if (file?.text != null) loaded.current = file;
    setStale(false);
    const v = view.current;
    if (v) setDirty(v.state.doc.toString() !== (loaded.current?.text ?? ""));
  };

  const unreadable = file && file.text === null;
  const viewingVersion = viewing !== null ? versions.find((x) => x.n === viewing) : null;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            <Button
              variant="ghost"
              size="sm"
              icon="search"
              iconOnly
              aria-label="Find in file"
              title="Find (Ctrl+F)"
              onClick={() => view.current && openSearchPanel(view.current)}
            />
            <Button
              variant="ghost"
              size="sm"
              icon="wrap"
              iconOnly
              aria-label={wrap ? "Turn off word wrap" : "Wrap long lines"}
              aria-pressed={wrap}
              title="Word wrap"
              onClick={() => setWrap((w) => !w)}
            />
            <Button
              variant="ghost"
              size="sm"
              icon="diff"
              iconOnly
              aria-label="Show this file's changes"
              title="Show this file's changes"
              onClick={() => openArtifact({ kind: "diff", root: spec.root, path: spec.path })}
            />
            {isComponentFile(spec.path) && (
              <Button
                variant="ghost"
                size="sm"
                icon="eye"
                iconOnly
                aria-label="Live preview of this component"
                title="Live preview"
                onClick={() => openArtifact({ kind: "component", root: spec.root, path: spec.path })}
              />
            )}
            <Button
              variant={dirty ? "primary" : "secondary"}
              size="sm"
              icon="save"
              busy={saving}
              disabled={!dirty || viewing !== null}
              onClick={() => void save()}
              shortcut="Ctrl S"
            >
              Save
            </Button>
          </>
        }
      >
        <span className="min-w-0 truncate font-mono text-text-secondary" title={spec.path}>
          {spec.path}
        </span>
        <StatusLetter code={status} />
        {dirty && (
          <Badge tone="warning" dot="idle">
            Unsaved
          </Badge>
        )}
        {versions.length > 0 && <VersionPicker versions={versions} viewing={viewing} onView={setViewing} />}
      </SubHeader>
      {stale && (
        <Callout tone="warning" className="m-3 mb-0">
          <span className="flex flex-wrap items-center gap-2">
            The agent changed this file while you were editing it.
            <Button size="sm" onClick={() => void load("agent", true)}>
              Load their version
            </Button>
            <Button size="sm" variant="ghost" onClick={keepMine}>
              Keep mine
            </Button>
          </span>
        </Callout>
      )}
      {viewingVersion && (
        <Callout tone="info" className="m-3 mb-0">
          <span className="flex flex-wrap items-center gap-2">
            Viewing {versionLabel(viewingVersion)}, read-only.
            <Button size="sm" icon="undo" onClick={() => void restore()}>
              Restore this version
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setViewing(null)}>
              Back to current
            </Button>
          </span>
        </Callout>
      )}
      {error && <BodyState error={error} onRetry={() => void load("refresh")} />}
      {unreadable && (
        <EmptyState
          icon="file"
          title={file.tooLarge ? "This file is too large to show here" : "This file isn't text"}
          action={
            <Button
              size="sm"
              icon="external"
              onClick={() => openExternal(() => api.openExternal(spec.root, spec.path))}
            >
              Open in the Windows app
            </Button>
          }
        >
          {file.tooLarge
            ? "Files over 2 MB open in their own app."
            : "Images and other binary files open in their own app."}
        </EmptyState>
      )}
      <div ref={host} className={`min-h-0 flex-1 overflow-hidden ${error || unreadable ? "hidden" : ""}`} />
      <div className="flex h-7 shrink-0 items-center gap-4 border-t border-line bg-surface-sunk px-3 font-mono text-[11px] text-text-muted">
        <span>{lang?.name ?? "Plain text"}</span>
        <span>
          Ln {cursor.line}, Col {cursor.col}
        </span>
        <span>{lines} lines</span>
        {changed > 0 && (
          <span className="text-text-tertiary">
            {changed} changed line{changed === 1 ? "" : "s"} since HEAD
          </span>
        )}
        <span className="ml-auto">UTF-8</span>
      </div>
    </div>
  );
}
