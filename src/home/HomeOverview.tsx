// Home (mockups/01-home.png): what a new chat shows above its composer. A greeting, today's
// numbers, and the chats to pick up again. Every number comes from the core; a card whose
// source can't be read says so instead of showing zero.
import { api as chatsApi } from "../chats/client";
import { useWorktrees, worktreeFor } from "../chats/worktrees";
import { TOOL_NAME } from "../chats/ProjectsTree";
import type { ChatIndex, ChatSummary } from "../chats/api";
import type { Job } from "../jobs/api";
import { isJobActive } from "../jobs/display";
import { formatTokens, formatUsd } from "../lib/format";
import { formatAge } from "../lib/time";
import { useLoaded, type Loaded } from "../lib/useLoaded";
import { api as usageApi } from "../usage/client";
import type { UsageSummary } from "../usage/api";
import { ProviderMark, SectionHeader, StatCard } from "../ui";

const RECENT_CHATS = 6;

export function HomeOverview({ jobs, onOpenChat }: { jobs: Job[]; onOpenChat: (chat: ChatSummary) => void }) {
  const [today] = useLoaded(() => usageApi.getUsageSummary("today"));
  const [week] = useLoaded(() => usageApi.getUsageSummary("week"));
  const [chats] = useLoaded(() => chatsApi.listChats().then(recentChats));

  const running = jobs.filter(isJobActive).length;
  const mergedTasks = jobs.reduce((n, job) => n + job.tasks.filter((t) => t.mergedCommit).length, 0);

  return (
    <div className="mx-auto flex w-full max-w-[880px] flex-col gap-6">
      <div>
        <h2 className="text-[20px] font-semibold tracking-tight text-text">{greeting(new Date())}</h2>
        <p className="mt-0.5 text-[13px] text-text-tertiary">
          {new Date().toLocaleDateString(undefined, { weekday: "long" })} ·{" "}
          {running === 0 ? "no jobs running" : `${running} ${running === 1 ? "job" : "jobs"} running`}
        </p>
      </div>

      <section className="grid grid-cols-3 gap-3" aria-label="Today">
        <StatCard label="Tokens today" {...tokensCard(today)} />
        <StatCard label="API spend · 7 days" {...spendCard(week)} />
        <StatCard
          label="Tasks merged · this session"
          value={String(mergedTasks)}
          sub={`across ${jobs.length} ${jobs.length === 1 ? "job" : "jobs"}`}
        />
      </section>

      <section className="flex flex-col gap-2.5">
        <SectionHeader title="Pick up where you left off" meta="all projects" />
        <RecentChats chats={chats} onOpenChat={onOpenChat} />
      </section>
    </div>
  );
}

function RecentChats({ chats, onOpenChat }: { chats: Loaded<ChatSummary[]>; onOpenChat: (chat: ChatSummary) => void }) {
  const worktrees = useWorktrees();
  if (chats.status !== "ready") {
    return (
      <p className="py-2 text-[13px] text-text-muted">
        {chats.status === "loading" ? "Reading your chats…" : "Couldn't read your chats."}
      </p>
    );
  }
  if (chats.value.length === 0) {
    return <p className="py-2 text-[13px] text-text-muted">No chats yet. Ask your assistant below to start one.</p>;
  }
  const columns = "grid grid-cols-[24px_minmax(0,2fr)_minmax(0,1fr)_minmax(0,1fr)_48px] items-center gap-3";
  // A chat in its own worktree (T-101) belongs to its repo's project.
  const project = (folder: string | null) => folderName(worktreeFor(worktrees, folder)?.repo ?? folder);
  return (
    <div className="flex flex-col">
      <div className={`${columns} border-b border-line px-2 pb-2 text-[11px] text-text-muted`} aria-hidden="true">
        <span />
        <span>chat</span>
        <span>project</span>
        <span>tool</span>
        <span className="text-right">when</span>
      </div>
      <ul>
        {chats.value.map((chat) => (
          <li key={`${chat.tool}:${chat.id}`} className="border-b border-line">
            <button
              type="button"
              onClick={() => onOpenChat(chat)}
              className={`${columns} h-10 w-full rounded-sm px-2 text-left text-[13px] transition-colors hover:bg-surface-raised`}
            >
              <ProviderMark provider={chat.tool} size="sm" />
              <span className="truncate text-text">{chat.title}</span>
              <span className="truncate text-text-secondary">{project(chat.folder)}</span>
              <span className="truncate text-text-secondary">{TOOL_NAME[chat.tool]}</span>
              <span className="text-right font-mono text-[11px] text-text-muted">{formatAge(chat.updatedMs)}</span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function tokensCard(today: Loaded<UsageSummary>) {
  if (today.status !== "ready")
    return { value: "—", sub: today.status === "loading" ? "Loading" : "Usage unavailable" };
  const { totalTokens, inputTokens, cacheReadTokens } = today.value.tokens;
  const read = inputTokens + cacheReadTokens;
  return {
    value: formatTokens(totalTokens),
    sub: read > 0 ? `${Math.round((cacheReadTokens / read) * 100)}% served from cache` : "No tokens yet today",
  };
}

function spendCard(week: Loaded<UsageSummary>) {
  if (week.status !== "ready") return { value: "—", sub: week.status === "loading" ? "Loading" : "Usage unavailable" };
  return { value: formatUsd(week.value.apiCostUsd), sub: "API keys only · plans excluded" };
}

/** The newest chats across every folder and the loose ones. */
function recentChats(index: ChatIndex): ChatSummary[] {
  return [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose]
    .sort((a, b) => b.updatedMs - a.updatedMs)
    .slice(0, RECENT_CHATS);
}

function folderName(folder: string | null): string {
  return folder?.split("\\").filter(Boolean).pop() ?? "No folder";
}

function greeting(now: Date): string {
  const hour = now.getHours();
  return hour < 12 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening";
}
