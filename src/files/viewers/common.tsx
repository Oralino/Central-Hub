// Shared pieces of the file viewers (T-089): props, the never-blank info view, and the hooks that
// load a file's text or a URL for it.
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { api } from "../../artifacts/client";
import { Button, Callout, useToast } from "../../ui";
import type { ArchiveListing, FileProbe, TextSlice } from "../api";
import { files } from "../client";
import { baseName, extLabel, formatSize } from "../paths";

export interface ViewerProps {
  root: string;
  /** Path inside the folder, `/` separators. */
  rel: string;
  probe: FileProbe;
  /** Reload counter: the file changed on disk. */
  rev: number;
  /** The viewer can't show this file: the reason, then the info view takes over. */
  onFail: (reason: string) => void;
  /** Text the header's Copy and Download buttons act on. */
  onText: (text: string | null) => void;
}

/** Loads the start of a text file; reports a failure through `onFail`. */
export function useText(p: ViewerProps, max?: number) {
  const { root, rel, rev, onFail, onText } = p;
  const [slice, setSlice] = useState<TextSlice | null>(null);
  useEffect(() => {
    let live = true;
    files
      .readText(root, rel, max)
      .then((s) => {
        if (!live) return;
        if (s.binary) onFail("This file isn't text, so it can't be shown as text.");
        else {
          setSlice(s);
          onText(s.truncated ? null : s.text);
        }
      })
      .catch((e) => live && onFail(String(e)));
    return () => {
      live = false;
    };
  }, [root, rel, rev, max, onFail, onText]);
  return slice;
}

/** A URL the page can load the file from (asset protocol); reports a failure through `onFail`. */
export function useFileUrl(p: ViewerProps) {
  const { root, rel, rev, onFail } = p;
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    files
      .serveUrl(root, rel)
      .then((u) => live && setUrl(u))
      .catch((e) => live && onFail(String(e)));
    return () => {
      live = false;
    };
  }, [root, rel, rev, onFail]);
  return url;
}

/** Says when only the start of a big file is shown. */
export function PartialNote({ shown, size }: { shown: number; size: number }) {
  return (
    <Callout tone="warning" className="mx-3 mt-3">
      This file is large, so only the first {formatSize(shown)} of {formatSize(size)} is shown.
    </Callout>
  );
}

export const textBytes = (s: string) => new TextEncoder().encode(s).length;

/** The bar above a viewer: the file's facts on the left, the viewer's own switches on the right. */
export function ViewerBar({ probe, children }: { probe: FileProbe; children?: ReactNode }) {
  return (
    <div className="flex min-h-10 shrink-0 items-center gap-3 border-b border-line bg-surface-sunk px-3 py-1 text-[12px] text-text-muted">
      <span className="min-w-0 flex-1 truncate font-mono" title={probe.rel ?? ""}>
        {probe.rel} ({formatSize(probe.size)})
      </span>
      <div className="flex shrink-0 items-center gap-1.5">{children}</div>
    </div>
  );
}

/**
 * What is known about a file when it can't be shown, or when the viewer failed: always has the
 * facts and Open, Reveal in folder and Copy path. Archives list what is inside.
 */
export function InfoView({
  root,
  rel,
  probe,
  reason,
}: {
  root: string;
  rel: string;
  probe: FileProbe | null;
  reason?: string;
}) {
  const toast = useToast();
  const [listing, setListing] = useState<ArchiveListing | null>(null);
  const [listError, setListError] = useState<string | null>(null);
  const isZip = /\.(zip|jar|docx|pptx|xlsx|7z|tar|gz|tgz|rar)$/i.test(rel);
  useEffect(() => {
    if (!isZip || probe?.state !== "file") return;
    let live = true;
    files
      .archiveList(root, rel)
      .then((l) => live && setListing(l))
      .catch((e) => live && setListError(String(e)));
    return () => {
      live = false;
    };
  }, [root, rel, isZip, probe?.state]);
  const full = `${root.replace(/[\\/]+$/, "")}\\${rel.replace(/\//g, "\\")}`;
  const run = useCallback(
    async (what: () => Promise<unknown>, fail: string) => {
      try {
        await what();
      } catch (e) {
        toast.show({ tone: "danger", message: `${fail} ${String(e)}` });
      }
    },
    [toast],
  );
  const usable = probe?.state === "file";
  return (
    <div className="flex min-h-0 flex-1 flex-col items-center overflow-auto px-6 py-10">
      <div className="flex w-full max-w-md flex-col items-center gap-4 text-center">
        <span className="flex size-14 items-center justify-center rounded-lg border border-line bg-surface-card font-mono text-[13px] font-semibold text-text-secondary">
          {extLabel(rel)}
        </span>
        <div className="min-w-0">
          <p className="truncate font-sans text-[15px] font-medium text-text" title={rel}>
            {baseName(rel)}
          </p>
          <p className="mt-0.5 font-sans text-[12px] text-text-muted">
            {probe?.state === "file" ? formatSize(probe.size) : (probe?.reason ?? "")}
            {probe?.state === "file" &&
              probe.modifiedMs > 0 &&
              `, changed ${new Date(probe.modifiedMs).toLocaleString()}`}
          </p>
        </div>
        {reason && (
          <Callout tone="warning" className="w-full text-left">
            {reason}
          </Callout>
        )}
        <p className="max-w-full truncate font-mono text-[11px] text-text-muted" title={full}>
          {full}
        </p>
        <div className="flex flex-wrap justify-center gap-2">
          <Button
            size="sm"
            icon="external"
            disabled={!usable}
            onClick={() => run(() => api.openExternal(root, rel), "Couldn't open it:")}
          >
            Open
          </Button>
          <Button
            size="sm"
            icon="folder"
            disabled={!usable}
            onClick={() => run(() => files.reveal(root, rel), "Couldn't show it:")}
          >
            Reveal in folder
          </Button>
          <Button
            size="sm"
            icon="copy"
            onClick={() =>
              run(async () => {
                await navigator.clipboard.writeText(full);
                toast.show({ tone: "success", message: "Path copied" });
              }, "Couldn't copy:")
            }
          >
            Copy path
          </Button>
        </div>
        {listing && (
          <div className="w-full rounded-lg border border-line bg-surface-card text-left">
            <p className="border-b border-line px-3 py-2 text-[12px] text-text-muted">
              {listing.total} {listing.total === 1 ? "entry" : "entries"}
              {listing.truncated && `, first ${listing.entries.length} shown`}
            </p>
            <ul className="max-h-72 overflow-auto py-1 font-mono text-[12px]">
              {listing.entries.map((e) => (
                <li key={e.name} className="flex gap-3 px-3 py-0.5">
                  <span className="min-w-0 flex-1 wrap-anywhere text-text-secondary">{e.name}</span>
                  {!e.isDir && <span className="shrink-0 text-text-muted">{formatSize(e.size)}</span>}
                </li>
              ))}
            </ul>
          </div>
        )}
        {listError && isZip && <p className="text-[12px] text-text-muted">{listError}</p>}
      </div>
    </div>
  );
}

/** Plain text in a scrolling mono box (a Markdown file's raw view, a page's source, an unknown text file). */
export function PreText({ text }: { text: string }) {
  return (
    <pre className="min-h-0 flex-1 overflow-auto bg-surface-sunk px-4 py-3 font-mono text-[12.5px] leading-[1.55] text-text">
      {text}
    </pre>
  );
}
