import assert from "node:assert/strict";
import { test } from "node:test";
import {
  extLabel,
  fileKind,
  findPaths,
  formatSize,
  layoutReply,
  looksLikePath,
  pathOnlyLine,
  splitPosition,
} from "../../src/files/paths.ts";

const paths = (t: string) => findPaths(t).map((c) => c.path);

test("finds backticked, bare and linked paths in every shape", () => {
  const text = [
    "Edited `src/billing/webhooks.ts` and C:\\Projects\\invoice-api\\src\\app.ts, also docs\\shots\\after.png.",
    "See [the report](out/report.pdf) and [site](https://example.com/docs/page.html).",
    "Absolute: /home/dev/acme-shop/README.md and ./scripts/build.sh and ../shared/types.d.ts",
    "Forward slash drive: d:/Output/clips/final.mp4",
  ].join("\n");
  assert.deepEqual(paths(text), [
    "src/billing/webhooks.ts",
    "C:\\Projects\\invoice-api\\src\\app.ts",
    "docs\\shots\\after.png",
    "out/report.pdf",
    "/home/dev/acme-shop/README.md",
    "./scripts/build.sh",
    "../shared/types.d.ts",
    "d:/Output/clips/final.mp4",
  ]);
});

test("line and column numbers are split off", () => {
  assert.deepEqual(splitPosition("src/a.ts:12"), { path: "src/a.ts", line: 12 });
  assert.deepEqual(splitPosition("src/a.ts:12:5"), { path: "src/a.ts", line: 12, col: 5 });
  assert.deepEqual(splitPosition("src/a.ts#L40-L50"), { path: "src/a.ts", line: 40 });
  assert.deepEqual(splitPosition("C:\\x\\a.ts"), { path: "C:\\x\\a.ts" });
  assert.deepEqual(splitPosition("C:\\x\\a.ts:7"), { path: "C:\\x\\a.ts", line: 7 });
  const [c] = findPaths("Look at src/app.ts:88:3 now");
  assert.equal(c.path, "src/app.ts");
  assert.equal(c.line, 88);
  assert.equal(c.col, 3);
});

test("trailing punctuation is not part of a bare path", () => {
  assert.deepEqual(paths("It is in src/a/b.ts."), ["src/a/b.ts"]);
  assert.deepEqual(paths("(see src/a/b.ts), then src/c.ts!"), ["src/a/b.ts", "src/c.ts"]);
});

test("URLs, versions, code and prose are not files", () => {
  assert.deepEqual(paths("Visit https://example.com/img/logo.png or http://localhost:5173/src/main.ts"), []);
  assert.deepEqual(paths("Use Math.max and e.g. node 22.1.0 or v1.2.3 for it."), []);
  assert.deepEqual(paths('Run `npm run build` then `git commit -m "x.y"`'), []);
  assert.deepEqual(paths("```\nsrc/inside/fence.ts\n```"), []);
  assert.deepEqual(paths("It matches **/*.ts globs"), []);
  assert.deepEqual(paths("a/b and either/or and 1/2"), []);
});

test("backticked names without a folder count only with a known extension", () => {
  assert.deepEqual(paths("Open `README.md` and `foo.bar` and `config.json`."), ["README.md", "config.json"]);
  assert.deepEqual(paths("The file `my report v2.pdf` is ready"), []); // spaces and no folder
  assert.deepEqual(paths("Saved to `out/my report v2.pdf`"), ["out/my report v2.pdf"]);
});

test("a path inside a link or URL is taken once", () => {
  const all = findPaths("[a](docs/a.md) and `docs/a.md`");
  assert.equal(all.length, 2);
  assert.deepEqual(paths("file:///C:/My%20Docs/a.txt"), []); // a bare file address is not guessed at
  assert.deepEqual(paths("[doc](file:///C:/My%20Docs/a.txt)"), ["file:///C:/My Docs/a.txt"]);
});

test("path-only lines become card groups, mentions stay apart", () => {
  const text = [
    "I changed the check. Here are the files:",
    "",
    "- `src/billing/webhooks.ts`",
    "- `docs/shots/checkout-after.png`",
    "",
    "- **out/report.pdf**",
    "",
    "The check lives in `src/billing/verify.ts` now, as `src/billing/webhooks.ts` shows.",
  ].join("\n");
  const { segments, mentioned } = layoutReply(text);
  assert.equal(segments[0].type, "text");
  assert.equal(segments[1].type, "files");
  assert.deepEqual(segments[1].type === "files" && segments[1].paths.map((p) => p.path), [
    "src/billing/webhooks.ts",
    "docs/shots/checkout-after.png",
    "out/report.pdf",
  ]);
  assert.deepEqual(
    mentioned.map((m) => m.path),
    ["src/billing/verify.ts"],
  );
});

test("path-only detection", () => {
  assert.equal(pathOnlyLine("`a/b.ts:4`")?.line, 4);
  assert.equal(pathOnlyLine("a/b.ts")?.path, "a/b.ts");
  assert.equal(pathOnlyLine("Notes.md"), null);
  assert.equal(pathOnlyLine("`Notes.md`")?.path, "Notes.md");
  assert.equal(pathOnlyLine("see a/b.ts"), null);
  assert.equal(pathOnlyLine("https://x.com/a.png"), null);
  assert.equal(pathOnlyLine("[report](out/r.pdf)")?.path, "out/r.pdf");
});

test("fenced blocks keep their path-only lines as text", () => {
  const { segments } = layoutReply("```\nsrc/a.ts\n```\n");
  assert.ok(segments.every((s) => s.type === "text"));
});

test("looksLikePath", () => {
  assert.ok(looksLikePath("a/b/c.weird"));
  assert.ok(!looksLikePath("a.weirdlongext"));
  assert.ok(!looksLikePath("1.5"));
  assert.ok(!looksLikePath("foo(bar).ts"));
});

test("kinds, labels and sizes", () => {
  assert.equal(fileKind("a/b.PNG"), "image");
  assert.equal(fileKind("x.tsx"), "code");
  assert.equal(fileKind("x.csv"), "table");
  assert.equal(fileKind("Dockerfile"), "other");
  assert.equal(extLabel("a/b.webp"), "WEBP");
  assert.equal(extLabel("LICENSE"), "FILE");
  assert.equal(formatSize(512), "512 B");
  assert.equal(formatSize(18 * 1024), "18 KB");
  assert.equal(formatSize(1536), "1.5 KB");
  assert.equal(formatSize(5 * 1024 * 1024), "5.0 MB");
});

test("a plain path-looking line keeps its text; backticked ones are marked as paths", () => {
  const lay = layoutReply(["Intro", "- React/Next.js", "`src/a.ts`", "TCP/IP.v4", "Outro"].join("\n"));
  const files = lay.segments.flatMap((s) => (s.type === "files" ? s.paths : []));
  // Each path-only line keeps the line as written, so it can stay text when no file is there.
  assert.ok(files.length >= 1);
  for (const f of files) assert.equal(typeof f.raw, "string");
  const bare = files.find((f) => f.raw === "- React/Next.js");
  assert.ok(bare, "the bare list line is kept as a candidate with its raw text");
  assert.equal(bare.source, "bare");
  const code = files.find((f) => f.path === "src/a.ts");
  assert.equal(code?.source, "code");
});
