// Quote and image viewer (T-089) for a chat's replies. Selecting text inside a reply shows a
// small bar with Quote (puts the text in the message box as a "> " quote) and Copy; clicking a
// picture in a reply opens it large. It listens on the messages element and draws only the bar
// and the viewer, so the replies themselves are left alone.
import { useEffect, useState, type RefObject } from "react";
import { asQuote, insertIntoComposer } from "../chats/composerEvents";
import { ImageViewer, SelectionAction, SelectionBar } from "../ui";

/** Marks the element Markdown renders a reply into (src/ui/Markdown.tsx). */
const REPLY = "[data-markdown]";
/** Height of the bar plus a gap, so it sits above the selection. */
const BAR_LIFT = 40;

interface Selected {
  text: string;
  top: number;
  left: number;
}

function replyOf(node: Node | null, root: HTMLElement): Element | null {
  const el = node instanceof Element ? node : (node?.parentElement ?? null);
  const reply = el?.closest(REPLY) ?? null;
  return reply && root.contains(reply) ? reply : null;
}

export function ReadingLayer({
  rootRef,
  resetKey,
}: {
  rootRef: RefObject<HTMLElement | null>;
  resetKey: string | null;
}) {
  const [selected, setSelected] = useState<Selected | null>(null);
  const [copied, setCopied] = useState(false);
  const [image, setImage] = useState<{ src: string; alt: string } | null>(null);

  useEffect(() => {
    setSelected(null);
    setImage(null);
  }, [resetKey]);

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    const read = () => {
      const sel = window.getSelection();
      if (!sel || sel.isCollapsed || sel.rangeCount === 0) return setSelected(null);
      const text = sel.toString().trim();
      const reply = replyOf(sel.anchorNode, root);
      if (!text || !reply || reply !== replyOf(sel.focusNode, root)) return setSelected(null);
      const rect = sel.getRangeAt(0).getBoundingClientRect();
      const top = rect.top - BAR_LIFT < 8 ? rect.bottom + 8 : rect.top - BAR_LIFT;
      setCopied(false);
      setSelected({ text, top, left: Math.max(8, Math.min(rect.left, window.innerWidth - 160)) });
    };
    const onClick = (e: MouseEvent) => {
      const t = e.target;
      // A picture inside a link follows the link instead (T-219).
      if (t instanceof HTMLImageElement && t.closest(REPLY) && !t.closest("a"))
        setImage({ src: t.currentSrc || t.src, alt: t.alt });
    };
    const hide = () => setSelected(null);
    const onSelectionChange = () => {
      const sel = window.getSelection();
      if (!sel || sel.isCollapsed) hide();
    };
    root.addEventListener("mouseup", read);
    root.addEventListener("keyup", read);
    root.addEventListener("click", onClick);
    document.addEventListener("selectionchange", onSelectionChange);
    // The chat scrolls inside its own box; the bar is placed in the viewport, so it goes.
    root.parentElement?.addEventListener("scroll", hide);
    return () => {
      root.removeEventListener("mouseup", read);
      root.removeEventListener("keyup", read);
      root.removeEventListener("click", onClick);
      document.removeEventListener("selectionchange", onSelectionChange);
      root.parentElement?.removeEventListener("scroll", hide);
    };
  }, [rootRef, resetKey]);

  return (
    <>
      {selected && (
        <SelectionBar top={selected.top} left={selected.left}>
          <SelectionAction
            onClick={() => {
              insertIntoComposer(asQuote(selected.text));
              window.getSelection()?.removeAllRanges();
              setSelected(null);
            }}
          >
            Quote
          </SelectionAction>
          <SelectionAction
            onClick={() => {
              void navigator.clipboard
                .writeText(selected.text)
                .then(() => setCopied(true))
                .catch(() => undefined);
            }}
          >
            {copied ? "Copied" : "Copy"}
          </SelectionAction>
        </SelectionBar>
      )}
      <ImageViewer src={image?.src ?? null} alt={image?.alt ?? ""} onClose={() => setImage(null)} />
    </>
  );
}
