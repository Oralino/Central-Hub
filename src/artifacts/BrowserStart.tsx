// The browser tab's start page (T-066 merged into T-067): dev servers answering on this PC, and
// what the chat's agent can do with the browser. Shown until an address is opened; the webview
// itself isn't created before that. Called by BrowserArtifact.
import { useEffect, useState } from "react";
import { Button, Spinner } from "../ui";
import { api } from "./client";
import { previewHost } from "./store";

export default function BrowserStart({ onOpen }: { onOpen: (url: string) => void }) {
  const [found, setFound] = useState<string[] | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .previewPorts()
      .then((p) => alive && setFound(p))
      .catch(() => alive && setFound([]));
    return () => {
      alive = false;
    };
  }, []);

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-auto p-6">
      <div>
        <h3 className="text-[14px] font-medium text-text">Open a page</h3>
        <p className="mt-1 text-[12px] text-text-muted">
          Dev servers on this PC, any http(s) address, or the path of an HTML file in this project. The agent in this
          chat can use the same page.
        </p>
      </div>
      <section aria-label="Dev servers on this PC" className="flex flex-col">
        <h4 className="mb-2 text-[11px] font-medium tracking-wide text-text-muted uppercase">Dev servers on this PC</h4>
        {found === null ? (
          <Spinner />
        ) : found.length ? (
          found.map((u) => (
            <div key={u} className="flex items-center gap-3 border-t border-line py-2 first:border-t-0">
              <span className="font-mono text-[12px] text-text">:{u.split(":").pop()}</span>
              <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-text-muted">{previewHost(u)}</span>
              <Button size="sm" onClick={() => onOpen(u)}>
                Open
              </Button>
            </div>
          ))
        ) : (
          <p className="text-[12px] text-text-muted">
            Nothing is answering on the usual ports. Start a dev server in the terminal, or type a port number in the
            address bar.
          </p>
        )}
      </section>
      <section aria-label="What the agent can do here" className="flex flex-col gap-1 text-[12px] text-text-muted">
        <h4 className="text-[11px] font-medium tracking-wide uppercase">What the agent can do here</h4>
        <p>
          Ask in the chat, for example “check the invoices page on phone size”. The agent reads, clicks, types and takes
          screenshots on this tab, and you see every step. Downloads go to your Downloads folder.
        </p>
      </section>
    </div>
  );
}
