// File tree artifact (T-064): the project's files with their git status, folders holding
// changes opened first. Selecting a file previews it; Open, Show changes and Open in the
// Windows app act on it. Reloads when the agent edits files in the folder.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Badge, Button, Callout, EmptyState, Icon, ListRow, Segmented, inputClass } from "../ui";
import { api } from "./client";
import { BodyState, StatusLetter, SubHeader, TONE_TEXT, statusMark, useArtifactExport } from "./parts";
import { FILE_ICON, baseName, fileKind, isComponentFile, openArtifact, openFile, type ArtifactSpec } from "./store";
import type { BodyProps } from "./ArtifactPanel";
import type { FileContent, TreeFile, TreeListing } from "./api";
import { useOpenExternal } from "../lib/useOpenExternal";

type TreeSpec = Extract<ArtifactSpec, { kind: "tree" }>;

interface Node {
  name: string;
  path: string;
  dir: boolean;
  status: string | null;
  /** Changed files at or under this node. */
  changes: number;
  children: Node[];
}

function build(files: TreeFile[]): Node {
  const root: Node = { name: "", path: "", dir: true, status: null, changes: 0, children: [] };
  const dirs = new Map<string, Node>([["", root]]);
  for (const f of files) {
    const parts = f.path.split("/");
    let parent = root;
    for (let i = 0; i < parts.length - 1; i++) {
      const p = parts.slice(0, i + 1).join("/");
      let d = dirs.get(p);
      if (!d) {
        d = { name: parts[i], path: p, dir: true, status: null, changes: 0, children: [] };
        dirs.set(p, d);
        parent.children.push(d);
      }
      parent = d;
    }
    parent.children.push({
      name: parts[parts.length - 1],
      path: f.path,
      dir: false,
      status: f.status,
      changes: 0,
      children: [],
    });
  }
  const count = (n: Node): number => {
    if (!n.dir) return n.status ? 1 : 0;
    n.children.sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name));
    n.changes = n.children.reduce((s, c) => s + count(c), 0);
    return n.changes;
  };
  count(root);
  return root;
}

const PREVIEW_LINES = 60;

export default function TreeArtifact({ artifact }: BodyProps) {
  const openExternal = useOpenExternal();
  const spec = artifact.spec as TreeSpec;
  const [listing, setListing] = useState<TreeListing | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [show, setShow] = useState<"all" | "changed">("all");
  const [open, setOpen] = useState<Set<string> | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [preview, setPreview] = useState<FileContent | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setListing(await api.tree(spec.root));
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, [spec.root]);

  useEffect(() => {
    void load();
  }, [load, artifact.rev]);

  const tree = useMemo(() => (listing ? build(listing.files) : null), [listing]);
  const changed = listing?.files.filter((f) => f.status).length ?? 0;

  // First load: open the top level and every folder with changes.
  useEffect(() => {
    if (!tree || open) return;
    const s = new Set<string>([""]);
    const walk = (n: Node) => {
      if (n.dir && n.changes > 0) s.add(n.path);
      n.children.forEach(walk);
    };
    walk(tree);
    setOpen(s);
  }, [tree, open]);

  const selectedFile = listing?.files.find((f) => f.path === selected) ?? null;
  const previewSeq = useRef(0);
  useEffect(() => {
    setPreview(null);
    setPreviewError(null);
    if (!selected) return;
    const seq = ++previewSeq.current;
    api
      .readFile(spec.root, selected)
      .then((f) => seq === previewSeq.current && setPreview(f))
      .catch((e) => seq === previewSeq.current && setPreviewError(String(e)));
  }, [selected, spec.root, artifact.rev]);

  useArtifactExport(artifact.id, {
    text: () => (listing ? listing.files.map((f) => `${f.status ?? "  "} ${f.path}`).join("\n") : ""),
    fileName: `${baseName(spec.root)}-files.txt`,
    openPath: selected ?? undefined,
    openFolder: true,
  });

  const q = filter.trim().toLowerCase();
  const matches = (n: Node): boolean =>
    n.dir ? n.children.some(matches) : (!q || n.path.toLowerCase().includes(q)) && (show === "all" || !!n.status);
  const toggle = (p: string) =>
    setOpen((s) => {
      const next = new Set(s ?? []);
      if (next.has(p)) next.delete(p);
      else next.add(p);
      return next;
    });

  const rows: React.ReactNode[] = [];
  const render = (n: Node, depth: number) => {
    for (const c of n.children) {
      if (!matches(c)) continue;
      const isOpen = q || show === "changed" ? true : open?.has(c.path);
      if (c.dir) {
        rows.push(
          <ListRow
            key={c.path}
            indent={depth}
            aria-expanded={!!isOpen}
            onClick={() => toggle(c.path)}
            lead={
              <span className="flex items-center gap-1">
                <Icon name={isOpen ? "chev-d" : "chev-r"} size={11} />
                <Icon name="folder" size={13} />
              </span>
            }
            trail={c.changes > 0 ? <span className="font-mono text-[11px] text-warning">{c.changes}</span> : undefined}
          >
            {c.name}
          </ListRow>,
        );
        if (isOpen) render(c, depth + 1);
      } else {
        const m = statusMark(c.status);
        rows.push(
          <ListRow
            key={c.path}
            indent={depth}
            selected={selected === c.path}
            title={c.path}
            // The phone has no room for the preview and no double click: a tap opens the file (T-189).
            onClick={() =>
              window.matchMedia("(max-width: 639px)").matches && m.tone !== "del"
                ? openFile(spec.root, c.path)
                : setSelected(c.path)
            }
            onDoubleClick={() => m.tone !== "del" && openFile(spec.root, c.path)}
            lead={
              <span className="flex items-center gap-1">
                <span className="w-[11px]" />
                <Icon name="file" size={13} />
              </span>
            }
            trail={<StatusLetter code={c.status} />}
          >
            <span className={m.tone === "none" ? "" : TONE_TEXT[m.tone]}>
              <span className={m.tone === "del" ? "line-through" : ""}>{c.name}</span>
            </span>
          </ListRow>,
        );
      }
    }
  };
  if (tree) render(tree, 0);

  const selMark = statusMark(selectedFile?.status ?? null);
  const previewText = preview?.text?.split("\n").slice(0, PREVIEW_LINES) ?? null;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <SubHeader
        right={
          <>
            <Segmented
              size="sm"
              aria-label="Files to show"
              value={show}
              onChange={setShow}
              options={[
                { value: "all", label: "All" },
                { value: "changed", label: `Changed${changed ? ` (${changed})` : ""}` },
              ]}
            />
            <Button
              variant="ghost"
              size="sm"
              icon="refresh"
              iconOnly
              aria-label="Refresh"
              title="Refresh"
              onClick={() => void load()}
            />
          </>
        }
      >
        <span className="truncate font-mono text-text-secondary" title={spec.root}>
          {spec.root}
        </span>
        {listing?.branch && (
          <Badge icon="branch" mono>
            {listing.branch}
          </Badge>
        )}
        {listing && (
          <span className="shrink-0 font-mono text-[11px]">
            {listing.files.length} files{changed ? `, ${changed} changed` : ""}
          </span>
        )}
      </SubHeader>
      {error && <BodyState error={error} onRetry={() => void load()} />}
      {!error && !listing && <BodyState loading />}
      {listing?.truncated && (
        <Callout tone="warning" className="m-3 mb-0">
          This folder has over 20,000 files, so only the first 20,000 are listed.
        </Callout>
      )}
      {listing && (
        <div className="flex min-h-0 flex-1">
          <div className="flex w-[46%] max-w-md min-w-60 shrink-0 flex-col border-r border-line bg-surface-sunk max-sm:w-full max-sm:max-w-none max-sm:border-r-0">
            <div className="p-2">
              <input
                className={inputClass({ size: "sm" })}
                placeholder="Filter files"
                aria-label="Filter files"
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
              />
            </div>
            <div role="tree" aria-label="Files" className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-2">
              {rows.length ? rows : <p className="px-2 py-3 text-[12px] text-text-muted">No files match.</p>}
            </div>
            <div className="flex shrink-0 flex-wrap gap-x-3 gap-y-1 border-t border-line px-3 py-2 text-[11px] text-text-muted">
              {[
                ["??", "New"],
                [" M", "Modified"],
                ["A ", "Added"],
                [" D", "Deleted"],
              ].map(([code, label]) => (
                <span key={code} className="flex items-center gap-1">
                  <StatusLetter code={code} /> {label}
                </span>
              ))}
            </div>
          </div>
          <div className="flex min-w-0 flex-1 flex-col max-sm:hidden">
            {!selectedFile ? (
              <EmptyState icon="file" title="Pick a file">
                Its first lines show here. Double-click a file to open it as its own tab.
              </EmptyState>
            ) : (
              <>
                <div className="flex flex-col gap-2 border-b border-line px-4 py-3">
                  <div className="flex items-center gap-2">
                    <Icon name="file" size={14} className="text-text-tertiary" />
                    <span className="truncate font-mono text-[12px] text-text">{selectedFile.path}</span>
                  </div>
                  <div className="flex flex-wrap items-center gap-2 text-[11px] text-text-muted">
                    <span className={TONE_TEXT[selMark.tone]}>{selMark.label}</span>
                    {preview && <span className="font-mono">{formatSize(preview.size)}</span>}
                  </div>
                  <div className="flex flex-wrap gap-2">
                    <Button
                      size="sm"
                      icon={FILE_ICON[fileKind(selectedFile.path)]}
                      disabled={selMark.tone === "del"}
                      onClick={() => openFile(spec.root, selectedFile.path)}
                    >
                      Open
                    </Button>
                    {fileKind(selectedFile.path) !== "code" && !preview?.binary && selMark.tone !== "del" && (
                      <Button
                        size="sm"
                        variant="ghost"
                        icon="code"
                        onClick={() => openArtifact({ kind: "code", root: spec.root, path: selectedFile.path })}
                      >
                        Open as text
                      </Button>
                    )}
                    {selectedFile.status && listing.isRepo && (
                      <Button
                        size="sm"
                        icon="diff"
                        onClick={() => openArtifact({ kind: "diff", root: spec.root, path: selectedFile.path })}
                      >
                        Show changes
                      </Button>
                    )}
                    {isComponentFile(selectedFile.path) && selMark.tone !== "del" && (
                      <Button
                        size="sm"
                        variant="ghost"
                        icon="eye"
                        onClick={() => openArtifact({ kind: "component", root: spec.root, path: selectedFile.path })}
                      >
                        Live preview
                      </Button>
                    )}
                    <Button
                      size="sm"
                      variant="ghost"
                      icon="external"
                      disabled={selMark.tone === "del"}
                      onClick={() => openExternal(() => api.openExternal(spec.root, selectedFile.path))}
                    >
                      Open in the Windows app
                    </Button>
                  </div>
                </div>
                <div className="min-h-0 flex-1 overflow-auto bg-surface-sunk py-2">
                  {previewError && <p className="px-4 text-[12px] text-text-muted">{previewError}</p>}
                  {preview && preview.text === null && (
                    <p className="px-4 text-[12px] text-text-muted">
                      {preview.tooLarge ? "Too large to preview." : "Binary file, no preview."}
                    </p>
                  )}
                  {previewText && (
                    <pre className="font-mono text-[12px] leading-[20px] text-text-secondary">
                      {previewText.map((l, i) => (
                        <div key={i} className="flex">
                          <span className="w-11 shrink-0 pr-3 text-right text-text-muted select-none">{i + 1}</span>
                          <span className="whitespace-pre">{l || " "}</span>
                        </div>
                      ))}
                    </pre>
                  )}
                  {preview?.text && preview.text.split("\n").length > PREVIEW_LINES && (
                    <p className="px-4 pt-2 text-[11px] text-text-muted">Open the file to see the rest.</p>
                  )}
                </div>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
