import assert from "node:assert/strict";
import { test } from "node:test";
import {
  columnCount,
  csvFileName,
  guessDelimiter,
  isNumeric,
  numericColumns,
  parseDelimited,
  toCsv,
  toNumber,
  toTsv,
} from "../../src/files/tables.ts";

const LONG = "customer.subscription.trial_will_end_with_a_very_long_event_name_that_never_breaks".repeat(3);
const WINPATH = "C:\\Projects\\invoice-api\\src\\billing\\handlers\\processCheckoutSessionCompleted.ts";

test("parses quoted cells, doubled quotes, embedded commas and newlines, CRLF", () => {
  const csv = 'id,note,tries\r\nevt_1,"said ""hi"", twice",5\r\nevt_2,"line1\nline2",\r\n';
  assert.deepEqual(parseDelimited(csv), [
    ["id", "note", "tries"],
    ["evt_1", 'said "hi", twice', "5"],
    ["evt_2", "line1\nline2", ""],
  ]);
});

test("empty cells, ragged rows, BOM and trailing blank lines", () => {
  assert.deepEqual(parseDelimited("\ufeffa,b,c\n,,\n1\n\n\n"), [["a", "b", "c"], ["", "", ""], ["1"]]);
  assert.deepEqual(parseDelimited(""), []);
  assert.equal(columnCount([["a"], ["a", "b", "c"], []]), 3);
});

test("guesses tab, semicolon and pipe delimiters", () => {
  assert.equal(guessDelimiter("a\tb\tc\n1\t2\t3"), "\t");
  assert.equal(guessDelimiter("a;b;c\n1;2;3"), ";");
  assert.equal(guessDelimiter("a|b\n1|2"), "|");
  assert.equal(guessDelimiter("a,b\n1,2", "x.tsv"), "\t");
  assert.equal(guessDelimiter("just one column"), ",");
});

test("very long words, Windows paths and many columns survive a CSV round trip", () => {
  const wide = Array.from({ length: 60 }, (_, i) => `col${i}`);
  const rows = [wide, wide.map((_, i) => (i === 3 ? LONG : i === 4 ? WINPATH : i % 5 === 0 ? "" : String(i)))];
  const back = parseDelimited(toCsv(rows));
  assert.deepEqual(back, rows);
  assert.equal(columnCount(back), 60);
});

test("csv escapes only when needed", () => {
  assert.equal(toCsv([["a", "b c", 'd"e', "f,g", " pad"]]), 'a,b c,"d""e","f,g"," pad"\r\n');
});

test("tsv flattens tabs and line breaks", () => {
  assert.equal(
    toTsv([
      ["a\tb", "c\nd"],
      ["", "x"],
    ]),
    "a b\tc d\n\tx",
  );
});

test("numbers: thousands, currency, percent, units are numeric; words and paths are not", () => {
  for (const v of ["1,204", "318", "-41", "3.14", "$1,000.50", "12%", "10 s", ".5", "1 204", "−7"])
    assert.ok(isNumeric(v), v);
  for (const v of ["", "abc", WINPATH, "1.2.3", "12abc", "evt_1", "2026-12-12"]) assert.ok(!isNumeric(v), v);
  assert.equal(toNumber("1,204"), 1204);
  assert.equal(toNumber("$1,000.50"), 1000.5);
  assert.equal(toNumber("−7"), -7);
  assert.ok(Number.isNaN(toNumber("abc")));
});

test("a column is numeric only when every filled cell is a number", () => {
  const body = [
    ["Bad signature", "1,204", ""],
    ["Timeout", "318", "x"],
    ["", "", ""],
  ];
  assert.deepEqual(numericColumns(body, 4), [false, true, false, false]);
});

test("download file names are safe", () => {
  assert.equal(csvFileName("Failed webhooks / day"), "failed-webhooks-day.csv");
  assert.equal(csvFileName("???"), "table.csv");
  assert.equal(csvFileName(undefined), "table.csv");
});

test("a column cap keeps millions of commas from becoming millions of cells", () => {
  const wide = parseDelimited("a" + ",b".repeat(200_000), ",", 61);
  assert.equal(wide.length, 1);
  assert.ok(wide[0].length <= 61);
  const normal = parseDelimited("a,b,c\n1,2,3\n", ",", 61);
  assert.deepEqual(normal, [
    ["a", "b", "c"],
    ["1", "2", "3"],
  ]);
  // Quoted cells with commas still count as one cell each.
  assert.deepEqual(parseDelimited('"a,b",c', ",", 61), [["a,b", "c"]]);
});
