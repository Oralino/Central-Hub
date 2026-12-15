import assert from "node:assert/strict";
import { test } from "node:test";
import { answerMessage, lastQuestionSource, parseQuestions, MAX_OPTIONS } from "../../src/files/questions.ts";
import { mermaidChart } from "../../src/files/charts.ts";
import { cleanEmbeds, fenceBareQuestions } from "../../src/files/directives.ts";

test("a single question and the questions form parse to the same shape", () => {
  const one = parseQuestions('{"question":"Which chart?","options":["Bar","Line"]}');
  const many = parseQuestions('{"questions":[{"question":"Which chart?","options":["Bar","Line"]}]}');
  assert.deepEqual(one, many);
  assert.deepEqual(one?.[0].options, [{ label: "Bar" }, { label: "Line" }]);
  assert.equal(one?.[0].multiSelect, false);
});

test("options can carry descriptions, and multi-select has every spelling the providers use", () => {
  const q = parseQuestions(
    '{"question":"Pick","options":[{"label":"A","description":"first"},"B",""],"is_multi_select":true}',
  );
  assert.deepEqual(q?.[0].options, [{ label: "A", description: "first" }, { label: "B" }]);
  assert.equal(q?.[0].multiSelect, true);
  assert.equal(parseQuestions('{"title":"Codex style","options":["x"],"multiSelect":true}')?.[0].multiSelect, true);
});

test("not a question block: bad JSON, no question text, an empty list", () => {
  assert.equal(parseQuestions("{oops"), null);
  assert.equal(parseQuestions('{"options":["a"]}'), null);
  assert.equal(parseQuestions('{"questions":[]}'), null);
  assert.equal(parseQuestions('"text"'), null);
});

test("long option lists are cut to the most a card shows", () => {
  const opts = Array.from({ length: 20 }, (_, i) => `o${i}`);
  assert.equal(parseQuestions(JSON.stringify({ question: "q", options: opts }))?.[0].options.length, MAX_OPTIONS);
});

test("the answer message is the answer alone for one question, one line each for several", () => {
  const one = parseQuestions('{"question":"Which?","options":["A"]}')!;
  assert.equal(answerMessage(one, { "Which?": "A" }), "A");
  const two = parseQuestions('{"questions":[{"question":"First?"},{"question":"Second?"}]}')!;
  assert.equal(answerMessage(two, { "First?": "x", "Second?": "y, z" }), "First? x\nSecond? y, z");
});

test("a Mermaid xychart becomes a chart", () => {
  const bar = mermaidChart(
    'xychart-beta\n  title "Monthly Sales"\n  x-axis [Jan, Feb, "Mar, Q1"]\n  y-axis "Sales" 0 --> 250\n  bar [120, 180, 150]',
  );
  assert.ok(bar?.ok);
  assert.deepEqual(bar.ok && bar.spec, {
    type: "bar",
    title: "Monthly Sales",
    labels: ["Jan", "Feb", "Mar, Q1"],
    series: [{ name: "Value", values: [120, 180, 150] }],
  });
  const line = mermaidChart('xychart-beta\n x-axis [a, b]\n line "Up" [1, 2]\n line "Down" [2, 1]');
  assert.ok(line?.ok && line.spec.type === "line" && line.spec.series.length === 2);
});

test("other Mermaid diagrams and broken charts are not charts", () => {
  assert.equal(mermaidChart("graph TD\n A-->B"), null);
  assert.equal(mermaidChart("xychart-beta\n bar [1, 2]"), null);
  const bad = mermaidChart("xychart-beta\n x-axis [a, b]\n bar [1, x]");
  assert.ok(bad && !bad.ok);
});

test("Codex embed lines become file paths or go away", () => {
  const text = 'Here.\n\n\uE200visualize\uE202{"path":"D:/w/work/chart.html"}\uE201\n\nDone.';
  assert.equal(cleanEmbeds(text), "Here.\n\n`D:/w/work/chart.html`\n\nDone.");
  assert.equal(cleanEmbeds("a \uE200thing\uE202{}\uE201 b"), "a  b");
  assert.equal(cleanEmbeds("plain text"), "plain text");
});

test("a bare question line is fenced, but not inside a code block or when it isn't a question", () => {
  const isQ = (j: string) => parseQuestions(j) !== null;
  const bare = 'Pick one:\n\n{"question":"Which?","options":["A","B"]}';
  assert.equal(
    fenceBareQuestions(bare, isQ),
    'Pick one:\n\n```question\n{"question":"Which?","options":["A","B"]}\n```',
  );
  const fenced = '```json\n{"question":"Which?","options":["A"]}\n```';
  assert.equal(fenceBareQuestions(fenced, isQ), fenced);
  const notQ = '{"question":""}';
  assert.equal(fenceBareQuestions(notQ, isQ), notQ);
  assert.equal(fenceBareQuestions('Say {"question":"x"} inline', isQ), 'Say {"question":"x"} inline');
});

test("the last question block of a reply is the one its next message answers", () => {
  const a = '{"question":"First?","options":["x"]}';
  const b = '{"question":"Second?","options":["y"]}';
  assert.equal(lastQuestionSource(`Intro\n\n\`\`\`question\n${a}\n\`\`\`\n\nMore\n\n\`\`\`question\n${b}\n\`\`\``), b);
  assert.equal(lastQuestionSource("no questions here"), null);
});
