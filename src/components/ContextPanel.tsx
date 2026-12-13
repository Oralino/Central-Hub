import type { ReactNode } from "react";

// Right-hand context panel (DESIGN.md "Layout"), hidden below 1200px window width. With no
// chat open it holds Home's quota, live job and team (src/home/HomeSidePanel.tsx); with one, the
// Context row and the chat's live rows (ChatContextCard, ChatLivePanel).
export default function ContextPanel({ children }: { children: ReactNode }) {
  return (
    <aside
      data-area="panel"
      className="hidden min-h-0 flex-col gap-6 overflow-y-auto border-l border-line bg-bg px-4 py-5 min-[1200px]:flex"
      aria-label="Context"
    >
      {children}
    </aside>
  );
}
