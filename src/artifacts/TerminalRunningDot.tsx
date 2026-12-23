// The dot on a terminal's tab while a command runs in it (T-151), so a second terminal's work shows
// without opening it. Rendered by App's side panel tabs only while the panel is on screen. The
// terminal code is a chunk of its own, so it is loaded here rather than imported.
import { useEffect, useState } from "react";
import { StatusDot } from "../ui";

export function TerminalRunningDot({ id }: { id: string }) {
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let alive = true;
    const check = () =>
      void import("../terminal/sessions")
        .then((s) => s.terminalBusy(id))
        .then((b) => alive && setBusy(b))
        .catch(() => {});
    check();
    const timer = setInterval(check, 2000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [id]);
  if (!busy) return null;
  return (
    <>
      <StatusDot status="running" />
      <span className="sr-only">Running</span>
    </>
  );
}
