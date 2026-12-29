// Runs the real page script (src-tauri/src/gemini_web/page.js) against a small fake of Google's page.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { describe, it } from "node:test";

const source = readFileSync(new URL("../../src-tauri/src/gemini_web/page.js", import.meta.url), "utf8");

type Kid = Fake | string;
class Fake {
  nodeType = 1;
  tagName: string;
  className: string;
  disabled = false;
  clicked = 0;
  childNodes: (Fake | { nodeType: 3; nodeValue: string; textContent: string })[];
  private attrs: Record<string, string>;
  constructor(tag: string, attrs: Record<string, string>, kids: Kid[]) {
    this.tagName = tag.toUpperCase();
    this.attrs = attrs;
    this.className = attrs.class ?? "";
    this.childNodes = kids.map((k) =>
      typeof k === "string" ? { nodeType: 3 as const, nodeValue: k, textContent: k } : k,
    );
  }
  get textContent(): string {
    return this.childNodes.map((c) => c.textContent).join("");
  }
  get classList() {
    return { contains: (c: string) => this.className.split(" ").includes(c) };
  }
  getAttribute(n: string) {
    return this.attrs[n] ?? null;
  }
  closest() {
    return null;
  }
  click() {
    this.clicked++;
  }
  get every(): Fake[] {
    return this.childNodes.flatMap((c) => (c instanceof Fake ? [c, ...c.every] : []));
  }
  /** Only the plain tag, class and [attr=value] selectors the script uses, with descendants. */
  querySelectorAll(sel: string): Fake[] {
    const hits = (s: string, f: Fake) =>
      [...s.matchAll(/^[\w-]+|\.[\w-]+|\[[^\]]+\]/g)].every(([p]) => {
        if (p[0] === ".") return f.classList.contains(p.slice(1));
        if (p[0] !== "[") return f.tagName === p.toUpperCase();
        const [, name, op, value] = /^\[([\w-]+)(?:([*^]?=)"?([^"\]]*)"?)?\]$/.exec(p)!;
        const has = f.getAttribute(name);
        if (has === null || !op) return has !== null;
        return op === "=" ? has === value : op === "^=" ? has.startsWith(value) : has.includes(value);
      });
    const found = new Set(
      sel.split(/,\s*/).flatMap((one) =>
        one
          .trim()
          .split(/\s+/)
          .reduce<Fake[]>((from, part) => from.flatMap((f) => f.every.filter((e) => hits(part, e))), [this]),
      ),
    );
    return this.every.filter((e) => found.has(e));
  }
  querySelector(sel: string) {
    return this.querySelectorAll(sel)[0] ?? null;
  }
}
const h = (tag: string, attrs: Record<string, string> = {}, ...kids: Kid[]) => new Fake(tag, attrs, kids);

function run(op: string, arg: string, body: Fake[], path = "/app/0123456789abcdef", host = "gemini.google.com") {
  const doc = Object.assign(h("body", {}, ...body), { title: "Rivers - Google Gemini" });
  const call = new Function("document", "location", "window", `return (${source.trim().replace(/;$/, "")})`);
  return JSON.parse(call(doc, { hostname: host, pathname: path }, {})(op, arg));
}
const markdown = (...kids: Kid[]) =>
  run("read", "", [h("model-response", {}, h("message-content", {}, h("div", { class: "markdown" }, ...kids)))])
    .messages[0].text;

describe("Gemini page script: replies as Markdown", () => {
  it("keeps headings, paragraphs, bold, code and links", () => {
    assert.equal(
      markdown(
        h("h2", {}, "How rivers work"),
        h(
          "p",
          {},
          h("span", {}, "They "),
          h("b", {}, "carry "),
          "water, see ",
          h("a", { href: "https://example.com/a b" }, "this"),
        ),
        h("p", {}, "Run ", h("code", {}, "a|b `c`")),
      ),
      "## How rivers work\n\nThey **carry** water, see [this](<https://example.com/a%20b>)\n\nRun `` a|b `c` ``",
    );
  });

  it("reads code blocks and tables without Google's buttons", () => {
    const code = h(
      "code-block",
      {},
      h("div", {}, h("span", {}, "Python"), h("gem-icon-button", {}, h("button", {}, "Copy"))),
      h("pre", {}, h("code", { class: "code-container language-python" }, "print(1)\n")),
    );
    const table = h(
      "table-block",
      {},
      h(
        "table",
        {},
        h("tr", {}, h("th", {}, "A"), h("th", {}, "B")),
        h("tr", {}, h("td", {}, "1|2"), h("td", {}, h("code", {}, "x||y"))),
      ),
      h("div", {}, h("gem-icon-button", {}, "Export")),
    );
    assert.equal(
      markdown(h("response-element", {}, code), h("div", {}, h("response-element", {}, table))),
      "```python\nprint(1)\n```\n\n| A | B |\n| --- | --- |\n| 1\\|2 | `x\\|\\|y` |",
    );
  });

  it("keeps nested lists, quotes and formulas", () => {
    assert.equal(
      markdown(
        h(
          "ol",
          { start: "3" },
          h("li", {}, h("p", {}, "Roots"), h("ul", {}, h("li", {}, h("p", {}, "Sum")))),
          h("li", {}, "Next"),
        ),
        h("blockquote", {}, h("p", {}, "Quoted")),
        h("div", {}, h("div", { class: "math-block", "data-math": "x^2" }, "x2")),
        h("p", {}, "The ", h("span", { class: "math-inline", "data-math": "\\Delta" }, "Δ"), " part"),
      ),
      "3. Roots\n   - Sum\n4. Next\n\n> Quoted\n\n```latex\nx^2\n```\n\nThe `\\Delta` part",
    );
  });

  it("does not turn Gemini's words into Markdown, HTML or unsafe links", () => {
    assert.equal(markdown(h("p", {}, "# not a *heading* <b> &lt;")), "\\# not a \\*heading\\* \\<b\\> \\&lt;");
    assert.equal(markdown(h("p", {}, "1. not a list")), "1\\. not a list");
    assert.equal(markdown(h("p", {}, h("a", { href: "javascript:alert(1)" }, "click"))), "click");
    assert.equal(markdown(h("pre", {}, h("code", {}, "```\nx\n```"))), "````\n```\nx\n```\n````");
  });

  it("says when a reply holds something Central can't draw", () => {
    assert.match(markdown(), /can't show this reply/);
  });
});

describe("Gemini page script: the page", () => {
  const box = h("rich-textarea", {}, h("div", { class: "ql-editor" }));
  const signedIn = h("a", { href: "https://accounts.google.com/SignOutOptions?x" });

  it("reads the chat, the list, the mode and a running reply", () => {
    const got = run("read", "", [
      signedIn,
      h(
        "div",
        { "data-test-id": "conversation", "data-conversation-id": "c_0123456789abcdef" },
        h("span", { class: "title-text" }, "About rivers"),
      ),
      h(
        "div",
        { "data-test-id": "conversation", "data-conversation-id": "c_bad id" },
        h("span", { class: "title-text" }, "Odd"),
      ),
      h(
        "user-query",
        {},
        h("h5", {}, "You said"),
        h("p", { class: "query-text-line" }, "One"),
        h("p", { class: "query-text-line" }, "Two"),
      ),
      h("model-response", {}, h("message-content", {}, h("p", {}, "Riv"))),
      box,
      h("button", { class: "input-area-switch" }, "Auto"),
      h("div", { class: "send-button stop" }, h("button")),
    ]);
    assert.deepEqual(got.messages, [
      { role: "user", text: "One\nTwo" },
      { role: "gemini", text: "Riv" },
    ]);
    assert.deepEqual(got.chats, [{ id: "0123456789abcdef", title: "About rivers" }]);
    assert.deepEqual(
      [got.title, got.chatId, got.replying, got.mode, got.ready, got.signedIn, got.signedOut],
      ["About rivers", "0123456789abcdef", true, "Auto", true, true, false],
    );
  });

  it("sees a signed-out page, a new chat and Google's dialog", () => {
    const got = run(
      "read",
      "",
      [
        h("a", { href: "https://accounts.google.com/ServiceLogin?x" }),
        box,
        h("mat-dialog-container", {}, "Sign in to keep chatting"),
      ],
      "/app",
    );
    assert.deepEqual(
      [got.signedOut, got.chatId, got.title, got.dialog],
      [true, null, null, "Sign in to keep chatting"],
    );
  });

  it("does nothing on another site and refuses unknown steps", () => {
    assert.deepEqual(run("read", "", [], "/", "accounts.google.com"), { onGemini: false });
    assert.deepEqual(run("nope", "", []), { ok: false });
  });

  it("presses only buttons that can be pressed", () => {
    const off = h("button", { "aria-disabled": "true" });
    const on = h("button");
    assert.deepEqual(run("press_send", "", [h("div", { class: "send-button submit" }, off)]), { ok: false });
    assert.deepEqual(run("press_send", "", [h("div", { class: "send-button submit" }, on)]), { ok: true });
    assert.deepEqual([off.clicked, on.clicked], [0, 1]);
  });

  it("never types or sends outside Google's chat pages", () => {
    const on = h("button");
    const send = h("div", { class: "send-button submit" }, on);
    assert.deepEqual(run("press_send", "", [send], "/image"), { ok: false });
    assert.deepEqual(run("type", "hi", [box], "/image"), { ok: false });
    assert.equal(run("count", "", [box], "/image").ready, false);
    assert.equal(run("count", "", [box], "/u/1/app").ready, true);
    assert.equal(on.clicked, 0);
  });

  it("lists notebooks once and opens a menu entry by its link", () => {
    const id = "00000000-1111-4222-8333-0123456789ab";
    const library = h("a", { href: "library" }, "Library");
    const links = [
      h("a", { href: `/notebook/${id}` }),
      h("a", { href: `/notebook/${id}` }, "Biology"),
      h("a", { href: "/notebooks/create" }, "New notebook"),
      library,
    ];
    assert.deepEqual(run("read", "", links).notebooks, [{ id, title: "Biology" }]);
    assert.deepEqual(run("open_section", "/library", links), { ok: true });
    assert.equal(library.clicked, 1);
    assert.deepEqual(run("open_section", "/labs", links), { ok: false });
  });
});
