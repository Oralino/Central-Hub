// Finds a chat's model in a model list (T-131). Used by the model picker, the composer and the
// context reset. The exact id wins, because a list can hold both an alias ("opus", the newest)
// and an older full id ("claude-opus-5-5") that the loose match would also accept.

/** True when one id is the other's family alias: "opus" and "claude-opus-4-6". */
function looselySame(a: string, b: string): boolean {
  return a.includes(`-${b}-`) || a.endsWith(`-${b}`) || b.includes(`-${a}-`) || b.endsWith(`-${a}`);
}

export function matchModel<T extends { id: string }>(list: readonly T[], model: string): T | null {
  const want = model.toLowerCase();
  if (!want) return null;
  return (
    list.find((f) => f.id.toLowerCase() === want) ??
    list.find((f) => f.id !== "" && looselySame(f.id.toLowerCase(), want)) ??
    null
  );
}
