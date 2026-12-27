import { useEffect } from "react";

/** A file dropped anywhere but the message box must not load in place of the app: with the window's own
 * drop handling off (the message box takes drops itself), the webview would open it. */
export function useFileDropGuard() {
  useEffect(() => {
    const root = document.documentElement;
    const hasFiles = (e: DragEvent) => !!e.dataTransfer && Array.from(e.dataTransfer.types).includes("Files");
    // While a file is dragged, frames (the PDF viewer, the HTML preview) let the drag through to the
    // page: a window listener never sees an event that happens over a frame.
    const enter = (e: DragEvent) => hasFiles(e) && root.classList.add("hub-file-drag");
    const over = (e: DragEvent) => hasFiles(e) && e.preventDefault();
    const end = () => root.classList.remove("hub-file-drag");
    const drop = (e: DragEvent) => {
      if (hasFiles(e)) e.preventDefault();
      end();
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragover", over);
    window.addEventListener("drop", drop);
    window.addEventListener("dragend", end);
    const leave = (e: DragEvent) => !e.relatedTarget && end();
    window.addEventListener("dragleave", leave);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragover", over);
      window.removeEventListener("drop", drop);
      window.removeEventListener("dragend", end);
      window.removeEventListener("dragleave", leave);
      end();
    };
  }, []);
}
