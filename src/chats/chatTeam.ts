// A conversation's team as the core knows it (T-144): which one, its tokens, and the handoffs
// waiting for the owner. Read by the Activity panel's Team row and the budget card in the chat.
import { useCallback, useEffect, useState } from "react";
import { chatKey, type ChatRef, type ChatTeamStatus, type TeamBudgetChoice } from "./api";
import { api } from "./client";
import { useLiveChat } from "./liveRuns";

// Both places show the same reading, so a choice made in one refreshes the other.
const listeners = new Set<() => void>();

/** The chat's team, read again as its members work and when a reply ends. Null until read. */
export function useChatTeam(chat: ChatRef): ChatTeamStatus | null {
  const live = useLiveChat(chat);
  const key = chatKey(chat);
  const [status, setStatus] = useState<{ key: string; value: ChatTeamStatus } | null>(null);
  const { tool, id } = chat;
  const read = useCallback(() => {
    let alive = true;
    api
      .getChatTeam(tool, id)
      .then((value) => alive && setStatus({ key, value }))
      .catch(() => {});
    return () => void (alive = false);
  }, [key, tool, id]);
  // Tokens change with every step: about every 2k is often enough for a meter.
  const pulse = [
    live.run?.id ?? "",
    ...(live.subagents ?? []).map((s) => `${s.id}:${s.status}:${Math.round((s.hub?.tokens ?? 0) / 2_000)}`),
  ].join();
  useEffect(() => read(), [read, pulse]);
  useEffect(() => {
    listeners.add(read);
    return () => void listeners.delete(read);
  }, [read]);
  return status?.key === key ? status.value : null;
}

/** Settles the waiting handoffs the owner's way; returns the message to send in the chat. */
export async function chooseTeamBudget(chat: ChatRef, choice: TeamBudgetChoice): Promise<string> {
  try {
    return await api.chooseTeamBudget(chat.tool, chat.id, choice);
  } finally {
    listeners.forEach((l) => l());
  }
}
