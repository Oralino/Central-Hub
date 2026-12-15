// Sections of a reply's fold (T-119): the steps before the first text, then one section per progress
// text or thought with the steps that follow it, up to the next text. Kept free of React so it can be
// unit-tested.

type StepLike = { kind: "step"; noun: [string, string] };

export type FoldSection<T extends { kind: string }> = {
  head: Exclude<T, { kind: "step" }> | null;
  steps: Extract<T, { kind: "step" }>[];
};

export function foldSections<T extends { kind: string }>(items: T[]): FoldSection<T>[] {
  const out: FoldSection<T>[] = [{ head: null, steps: [] }];
  for (const it of items) {
    if (it.kind === "step") out[out.length - 1].steps.push(it as Extract<T, { kind: "step" }>);
    else out.push({ head: it as Exclude<T, { kind: "step" }>, steps: [] });
  }
  return out;
}

/** "2 commands · 1 file", in the order the kinds first appear. */
export function stepCount(steps: Pick<StepLike, "noun">[]): string {
  const counts = new Map<string, { n: number; noun: [string, string] }>();
  for (const s of steps) {
    const c = counts.get(s.noun[0]);
    if (c) c.n++;
    else counts.set(s.noun[0], { n: 1, noun: s.noun });
  }
  return [...counts.values()].map(({ n, noun }) => `${n} ${n === 1 ? noun[0] : noun[1]}`).join(" · ");
}
