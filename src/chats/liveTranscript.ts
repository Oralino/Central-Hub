import type { Transcript } from "./api";
import type { LiveItem } from "./liveRuns";

/** Text without its spacing: a history joins two texts in a row with its own line breaks (T-208). */
const bare = (text: string) => text.replace(/\s+/g, "");

/** Cuts from a loaded transcript the turns the live items still show (T-128), so a prompt and its
 * reply never appear twice. Called by ChatView whenever it keeps the live items next to a freshly
 * loaded transcript: mid-run, after a stopped or failed reply, and when the reply isn't in the
 * session file yet (Antigravity writes it late). The cut is at the user message matching the
 * first live prompt, and only when what follows it is what the live items show: the following
 * live prompts, in order, and no answer text the live items lack. That keeps an earlier identical
 * prompt (a repeated "continue" whose new copy isn't in the file yet) from being cut. Unread
 * steers aren't in the file, so they never anchor the cut. */
export function trimShownByLive(t: Transcript, liveItems: readonly LiveItem[]): Transcript {
  const liveUsers = liveItems.flatMap((it) => (it.kind === "user" && !it.steer ? [it.text.trim()] : []));
  if (liveUsers.length === 0) return t;
  const liveText = bare(liveItems.flatMap((it) => (it.kind === "text" ? [it.text] : [])).join(""));
  const msgs = t.messages;
  for (let i = msgs.length - 1; i >= 0; i--) {
    const m = msgs[i];
    if (m.role !== "user" || m.text.trim() !== liveUsers[0]) continue;
    const after = msgs.slice(i + 1);
    const later = after.flatMap((x) => (x.role === "user" ? [x.text.trim()] : []));
    const promptsMatch = later.length < liveUsers.length && later.every((text, k) => text === liveUsers[k + 1]);
    const answersShown = after.every((x) => x.role !== "assistant" || liveText.includes(bare(x.text)));
    // Otherwise the match is an earlier turn: nothing to cut.
    return promptsMatch && answersShown ? { ...t, messages: msgs.slice(0, i) } : t;
  }
  return t;
}
