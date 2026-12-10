import type { ReactNode } from "react";
import { IconArrowUp, IconBrain, IconChevronDown, IconPaperclip, IconSparkles } from "@tabler/icons-react";

// Main chat screen from DESIGN.md "Chat (home)": header, conversation, composer with
// model and thinking pickers. Static shell for T-001; no provider is wired up yet.
export default function ChatView() {
  return (
    <main className="flex min-h-0 flex-col bg-page">
      <header className="flex h-11 items-center border-b border-line px-3.5 font-medium">New chat</header>
      <div className="flex flex-1 flex-col items-center justify-center gap-1 px-6 text-center">
        <p className="font-[family-name:var(--font-voice)] text-[18px]">What are we building?</p>
        <p className="text-fg-muted">Ask your assistant anything, or describe an app and it'll plan the work.</p>
      </div>
      <div className="px-3.5 pb-3">
        <div className="rounded-xl border border-line-strong bg-raised px-2.5 py-2">
          <textarea
            rows={2}
            placeholder="Reply to your assistant"
            className="w-full resize-none bg-transparent px-0.5 text-[14px] outline-none placeholder:text-fg-muted"
          />
          <div className="flex items-center gap-1">
            <Picker icon={<IconSparkles size={16} aria-hidden="true" />} label="Opus 5.5" />
            <Picker icon={<IconBrain size={16} aria-hidden="true" />} label="Medium" />
            <button className="rounded-lg p-1 text-fg-2 hover:bg-hover" aria-label="Attach">
              <IconPaperclip size={16} aria-hidden="true" />
            </button>
            <div className="flex-1" />
            <button className="rounded-lg bg-primary p-1.5 text-on-primary" aria-label="Send">
              <IconArrowUp size={16} aria-hidden="true" />
            </button>
          </div>
        </div>
      </div>
    </main>
  );
}

function Picker({ icon, label }: { icon: ReactNode; label: string }) {
  return (
    <button className="flex items-center gap-1 rounded-lg px-2 py-1 text-[12px] text-fg-2 hover:bg-hover">
      {icon}
      {label}
      <IconChevronDown size={14} aria-hidden="true" />
    </button>
  );
}
