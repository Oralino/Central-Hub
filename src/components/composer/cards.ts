// Result cards the composer leaves in a chat (T-089): what a Hub command did, which command a
// skill was sent as, or why a command was not sent. They live for this session only and are
// kept apart from the transcript, which Claude Code owns.
import { useSyncExternalStore } from "react";

export interface CommandCard {
  id: number;
  tone: "info" | "success" | "warning" | "danger";
  /** The command, such as "/compact". */
  command: string;
  text: string;
  /** A command still working: shown with a spinner. */
  running?: boolean;
}

const cards = new Map<string, CommandCard[]>();
const listeners = new Set<() => void>();
const EMPTY: CommandCard[] = [];
let nextId = 1;

const emit = () => listeners.forEach((l) => l());

export function addCard(chatKey: string, card: Omit<CommandCard, "id">): number {
  const id = nextId++;
  cards.set(chatKey, [...(cards.get(chatKey) ?? []), { ...card, id }].slice(-20));
  emit();
  return id;
}

export function updateCard(chatKey: string, id: number, patch: Partial<Omit<CommandCard, "id">>) {
  const list = cards.get(chatKey);
  if (!list) return;
  cards.set(
    chatKey,
    list.map((c) => (c.id === id ? { ...c, ...patch } : c)),
  );
  emit();
}

export function dismissCard(chatKey: string, id: number) {
  cards.set(
    chatKey,
    (cards.get(chatKey) ?? []).filter((c) => c.id !== id),
  );
  emit();
}

/** Moves cards from one key to another (a new chat that was just given its id). */
export function moveCards(from: string, to: string) {
  const list = cards.get(from);
  if (!list?.length) return;
  cards.delete(from);
  cards.set(to, [...(cards.get(to) ?? []), ...list]);
  emit();
}

export function useCards(chatKey: string): CommandCard[] {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => void listeners.delete(l);
    },
    () => cards.get(chatKey) ?? EMPTY,
  );
}
