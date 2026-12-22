import type { RuleSource } from "../chats/api";

/**
 * "2 given, 1 skipped" for a Rules row, or how many files could not be sent. Skipped are repeats of another
 * file (T-136); a file with nothing in it for this agent counts as neither. Used by ChatRulesRow and the subagent tab.
 */
export function countRules(rules: RuleSource[]): string {
  const problems = rules.filter((r) => r.state === "missing" || r.state === "unreadable").length;
  if (problems > 0) return `${problems} not sent`;
  const skipped = rules.filter((r) => r.state === "same" || r.state === "near").length;
  const given = rules.filter((r) => r.state === "native" || (r.state === "sent" && r.tokens > 0)).length;
  return skipped > 0 ? `${given} given, ${skipped} skipped` : `${given} given`;
}
