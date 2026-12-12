// Browser artifact (T-065): a real web view in the artifacts panel that the owner and the
// chat's agent both use. The page is a native WebView2 child webview that Rust lays over
// this component's body `div`; this file draws the toolbar, reports where the body is
// (on every resize, tab switch and window move), and shows the address and loading state
// Rust sends. Agents drive the same page through the hub-browser MCP tools, so what they do
// is visible here. Closing the tab closes the webview.
import { useCallback, useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button, Spinner, inputClass, useToast } from "../ui";
import { api } from "./client";
import type { BrowserRect } from "./api";
import type { ArtifactSpec } from "./store";
import type { BodyProps } from "./ArtifactPanel";

type BrowserSpec = Extract<ArtifactSpec, { kind: "browser" }>;

/** Pending closes by artifact id; a remount within the delay cancels its close. */
const closing = new Map<string, ReturnType<typeof setTimeout>>();

/** Hub UI that draws over the panel: the native webview would hide it, so the page is
 * swapped for a still of itself while one is open. */
const OVERLAYS = '[role="dialog"],[role="menu"],[role="listbox"],[data-hub-toasts] > *';

const START_PAGE = "https://duckduckgo.com/";

export default function BrowserArtifact({ artifact, active }: BodyProps) {
  const spec = artifact.spec as BrowserSpec;
  const id = artifact.id;
  const toast = useToast();
  const host = useRef<HTMLDivElement>(null);
  const created = useRef(false);
  const lastUrl = useRef(spec.url);
  const [page, setPage] = useState({ url: spec.url ?? START_PAGE, title: "", loading: true });
  const [address, setAddress] = useState(spec.url ?? START_PAGE);
  const typing = useRef(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [covered, setCovered] = useState(false);
  const [still, setStill] = useState<string | null>(null);
  const [stillShown, setStillShown] = useState(false);

  const rect = useCallback((): BrowserRect | null => {
    const r = host.current?.getBoundingClientRect();
    return r && r.width > 2 && r.height > 2 ? { x: r.left, y: r.top, w: r.width, h: r.height } : null;
  }, []);

  // Creates the webview the first time the tab shows, then keeps it on the body's rectangle;
  // hides it while the tab or the panel is out of sight.
  const sync = useCallback(() => {
    const r = rect();
    const visible = active && !!r && !stillShown;
    if (!created.current) {
      // Created even while out of sight (agent asked, panel hidden), then hidden.
      created.current = true;
      api.browserOpen(id, lastUrl.current ?? START_PAGE, r ?? { x: 0, y: 0, w: 1, h: 1 }, visible).catch((e) => {
        created.current = false;
        setFailed(String(e));
      });
    } else if (visible) {
      void api.browserBounds(id, r, true).catch(() => {});
    } else {
      void api.browserBounds(id, { x: 0, y: 0, w: 1, h: 1 }, false).catch(() => {});
    }
  }, [active, id, rect, stillShown]);

  useEffect(() => {
    sync();
    const el = host.current;
    if (!el) return;
    const ro = new ResizeObserver(sync);
    ro.observe(el);
    window.addEventListener("resize", sync);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", sync);
    };
  }, [sync]);

  // A dialog, menu or toast over the panel: take a still of the page, then hide the webview
  // and show the still until the overlay closes.
  useEffect(() => {
    let frame = 0;
    const check = () => {
      frame = 0;
      setCovered(!!document.querySelector(OVERLAYS));
    };
    const mo = new MutationObserver(() => {
      if (!frame) frame = requestAnimationFrame(check);
    });
    mo.observe(document.body, { childList: true, subtree: true });
    return () => {
      mo.disconnect();
      cancelAnimationFrame(frame);
    };
  }, []);

  useEffect(() => {
    if (!covered || !active || !created.current) {
      setStill(null);
      setStillShown(false);
      return;
    }
    let live = true;
    api
      .browserCapture(id)
      .then((u) => live && setStill(u || null))
      .catch(() => {})
      .finally(() => live && setStillShown(true));
    return () => {
      live = false;
    };
  }, [covered, active, id]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    void api
      .onBrowserDownload((e) =>
        toast.show(
          e.success
            ? {
                tone: "success",
                message: `Downloaded ${e.path?.split(/[\\/]/).pop() ?? "the file"} to your Downloads folder`,
              }
            : { tone: "danger", message: "A download failed." },
        ),
      )
      .then((un) => (gone ? un() : (off = un)));
    return () => {
      gone = true;
      off?.();
    };
  }, [toast]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    void api
      .onBrowserState((e) => {
        if (e.id !== id) return;
        setPage({ url: e.url, title: e.title, loading: e.loading });
        if (!typing.current) setAddress(e.url);
      })
      .then((un) => (gone ? un() : (off = un)));
    return () => {
      gone = true;
      off?.();
    };
  }, [id]);

  // Closing the tab closes the webview. Deferred a moment so a remount (React strict mode,
  // the panel re-rendering) keeps it instead of racing a close against the next open.
  useEffect(() => {
    clearTimeout(closing.get(id));
    return () => {
      created.current = false;
      closing.set(
        id,
        setTimeout(() => void api.browserClose(id).catch(() => {}), 150),
      );
    };
  }, [id]);

  // The chat's "open this link" or the agent asked for another address.
  useEffect(() => {
    if (spec.url && spec.url !== lastUrl.current && created.current) {
      lastUrl.current = spec.url;
      void api.browserGo(id, "go", spec.url).catch((e) => toast.show({ tone: "danger", message: String(e) }));
    }
  }, [spec.url, id, toast]);

  const go = (action: "back" | "forward" | "reload" | "stop") =>
    void api.browserGo(id, action).catch((e) => toast.show({ tone: "danger", message: String(e) }));

  const submit = () => {
    typing.current = false;
    void api.browserGo(id, "go", address).catch((e) => toast.show({ tone: "danger", message: String(e) }));
  };

  const external = () =>
    void openUrl(page.url).catch((e) => toast.show({ tone: "danger", message: `Couldn't open it: ${String(e)}` }));

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-line bg-surface-sunk px-2">
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="arrow-left"
          aria-label="Back"
          title="Back"
          onClick={() => go("back")}
        />
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="arrow-right"
          aria-label="Forward"
          title="Forward"
          onClick={() => go("forward")}
        />
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon={page.loading ? "x" : "refresh"}
          aria-label={page.loading ? "Stop loading" : "Reload"}
          title={page.loading ? "Stop loading" : "Reload"}
          onClick={() => go(page.loading ? "stop" : "reload")}
        />
        <input
          className={`${inputClass({ size: "sm" })} min-w-0 flex-1`}
          aria-label="Address"
          placeholder="Type an address or search"
          spellCheck={false}
          value={address}
          onFocus={(e) => {
            typing.current = true;
            e.currentTarget.select();
          }}
          onBlur={() => (typing.current = false)}
          onChange={(e) => setAddress(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") submit();
            if (e.key === "Escape") {
              setAddress(page.url);
              e.currentTarget.blur();
            }
          }}
        />
        {page.loading && <Spinner />}
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="external"
          aria-label="Open in your default browser"
          title="Open in your default browser"
          onClick={external}
        />
      </div>
      <div ref={host} className="relative min-h-0 flex-1 bg-surface-sunk" aria-label={page.title || "Web page"}>
        <p className="p-4 text-[12px] text-text-muted">
          {failed ? `Couldn't start the browser: ${failed}` : "Loading the page…"}
        </p>
        {still && stillShown && <img src={still} alt="" className="absolute inset-0 h-full w-full object-fill" />}
      </div>
    </div>
  );
}
