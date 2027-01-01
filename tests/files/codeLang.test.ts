import assert from "node:assert/strict";
import { test } from "node:test";
import { diffLines, isDiffLang, langExt } from "../../src/files/codeLang.ts";
import { highlight } from "../../src/files/highlight.ts";

test("a fence's language becomes a file extension", () => {
  assert.equal(langExt("typescript"), "ts");
  assert.equal(langExt("Rust,ignore"), "rs");
  assert.equal(langExt("ts:src/app.ts"), "ts");
  assert.equal(langExt("c++"), "cpp");
  assert.equal(langExt("toml"), "toml");
  assert.equal(langExt(""), "");
  assert.equal(langExt("constructor"), "constructor");
});

test("diff lines keep their text and know what they are", () => {
  const code = "--- a/x.sql\n+++ b/x.sql\n@@ -1,2 +1,2 @@\n same\n--- old comment\n+new\n";
  const lines = diffLines(code);
  assert.deepEqual(
    lines.map((l) => l.kind),
    ["meta", "meta", "meta", "same", "del", "add", "same"],
  );
  assert.equal(lines.map((l) => l.text).join("\n"), code);
  assert.ok(isDiffLang("diff") && isDiffLang("patch") && !isDiffLang("ts"));
});

test("colouring never changes the code", async () => {
  const samples: [string, string][] = [
    ["ts", 'const a: Chat = await f(`x${1}`); // "note"\n\n  return null;'],
    ["sh", '# check\nnpm run lint && git commit -m "x"\r\n\techo $HOME'],
    ["py", "def f(:\n  '''unfinished"],
    ["rs", 'fn main() { println!("{}", 1); }'],
    ["ts", ""],
  ];
  for (const [ext, code] of samples) {
    const pieces = await highlight(code, ext);
    assert.equal(pieces?.map(([text]) => text).join(""), code);
  }
});

test("the parts of code get their colours; an unknown language gets none", async () => {
  const pieces = (await highlight('const n = 1; // "x"', "ts"))!;
  const colour = (text: string) => pieces.find((p) => p[0] === text)?.[1];
  assert.equal(colour("const"), "text-syntax-keyword");
  assert.equal(colour("1"), "text-syntax-number");
  assert.equal(colour('// "x"'), "text-syntax-comment italic");
  const shell = (await highlight("git status", "sh"))!;
  assert.deepEqual(shell[0], ["git", "text-syntax-function"]);
  assert.equal(await highlight("anything", "text"), null);
});
