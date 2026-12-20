// Question blocks (T-121): the fenced ```question format every chat uses for a question card, so a
// question looks and answers the same whatever model asked it. Plain models write it themselves;
// Codex's and Antigravity's own question tools reach the chat in the same shape (the back end's
// providers/chat_guide.rs). Pure, no imports, so `npm test` covers it with plain Node.
//
//   ```question
//   {"question":"Which chart type?","options":["Bar","Line","Pie"],"multiSelect":false}
//   ```
// or several at once: {"questions":[{...},{...}]}. An option is a string or {label, description}.

/** Same shape as the QuestionCard's `QuestionItem`. */
export interface AskedQuestion {
  question: string;
  header?: string;
  multiSelect?: boolean;
  options: { label: string; description?: string }[];
}

/** Most questions and options one block shows; more are dropped. */
export const MAX_QUESTIONS = 4;
export const MAX_OPTIONS = 8;

const text = (v: unknown) => (typeof v === "string" ? v.trim() : "");

function one(raw: unknown): AskedQuestion | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const o = raw as Record<string, unknown>;
  const question = text(o.question) || text(o.title);
  if (!question) return null;
  const options = (Array.isArray(o.options) ? o.options : [])
    .map((x): AskedQuestion["options"][number] | null => {
      if (typeof x === "string") return x.trim() ? { label: x.trim() } : null;
      if (!x || typeof x !== "object") return null;
      const r = x as Record<string, unknown>;
      const label = text(r.label);
      if (!label) return null;
      const description = text(r.description);
      return description ? { label, description } : { label };
    })
    .filter((x): x is AskedQuestion["options"][number] => x !== null)
    .slice(0, MAX_OPTIONS);
  const header = text(o.header);
  return {
    question,
    ...(header ? { header } : {}),
    multiSelect: o.multiSelect === true || o.multi_select === true || o.is_multi_select === true,
    options,
  };
}

/** The questions in a ```question block, or null when it isn't one the card can show. */
export function parseQuestions(source: string): AskedQuestion[] | null {
  let raw: unknown;
  try {
    raw = JSON.parse(source);
  } catch {
    return null;
  }
  const list =
    raw && typeof raw === "object" && !Array.isArray(raw) && Array.isArray((raw as { questions?: unknown }).questions)
      ? (raw as { questions: unknown[] }).questions
      : Array.isArray(raw)
        ? raw
        : [raw];
  const out = list
    .map(one)
    .filter((q): q is AskedQuestion => q !== null)
    .slice(0, MAX_QUESTIONS);
  return out.length > 0 ? out : null;
}

/** True when a bare JSON line represents a choice question with at least one option on every item.
 * Called by `ChatView`'s `replyText` via `fenceBareQuestions` so sample JSON without options stays text. */
export function isBareQuestion(source: string): boolean {
  const qs = parseQuestions(source);
  return qs !== null && qs.every((q) => q.options.length > 0);
}

/** The message sent back for the card's answers: the answer alone for one question, one line
 * each for several. Uses positional `answers` when passed so duplicate question texts stay distinct. */
export function answerMessage(questions: AskedQuestion[], answers: readonly string[] | Record<string, string>): string {
  const isList = Array.isArray(answers);
  const byText = isList ? undefined : (answers as Record<string, string>);
  const valueAt = (q: AskedQuestion, i: number) => (isList ? answers[i] : byText?.[q.question]) ?? "";
  if (questions.length === 1) return valueAt(questions[0], 0);
  return questions
    .map((q, i) => {
      const label = q.header ? `${q.header} — ${q.question}` : q.question;
      return `${label} ${valueAt(q, i)}`.trim();
    })
    .join("\n");
}

/** What Skip sends: the agent carries on rather than waiting for an answer. */
export const SKIP_MESSAGE = "I'd rather not choose. Carry on with your best judgement.";

const QUESTION_FENCE_RE =
  /^[ \t]*(?:>[ \t]*)*(?:(?:[-*+]|\d+[.)])[ \t]+)?(```|~~~)question[^\n]*\n([\s\S]*?)\n[ \t]*(?:>[ \t]*)*\1[ \t]*$/gm;

/** Canonical JSON key for comparing a fence body against the parsed last question block. */
function questionKey(source: string): string | null {
  const qs = parseQuestions(source);
  return qs ? JSON.stringify(qs) : null;
}

/** Compares two question fence bodies by parsed shape when valid (ignoring indentation differences),
 * falling back to trimmed text equality. Called by `QuestionFence`. */
export function isSameQuestionBlock(a: string, b: string): boolean {
  const ka = questionKey(a);
  const kb = questionKey(b);
  if (ka !== null && kb !== null) return ka === kb;
  return a.trim() === b.trim();
}

/** The body of the last ```question (or ~~~question) block in a reply's text, including blocks
 * indented inside lists or blockquotes: the one the owner's next message answers. */
export function lastQuestionSource(text: string): string | null {
  const normalized = text.replace(/\r\n?/g, "\n");
  let last: string | null = null;
  for (const m of normalized.matchAll(QUESTION_FENCE_RE)) {
    const body = m[2]
      .split("\n")
      .map((line) => line.replace(/^[ \t]*(?:>[ \t]*)+/, ""))
      .join("\n")
      .trim();
    if (parseQuestions(body) !== null) last = body;
  }
  return last;
}
