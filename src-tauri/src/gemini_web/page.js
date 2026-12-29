// Reads and drives gemini.google.com for Central's own Gemini chat (T-210). mod.rs runs it as
// `(<this file>)(op, arg)` in the gemini-web webview and gets a JSON string back; every op is one
// short synchronous step, and mod.rs waits between steps. It relies on Google's ids, roles and
// custom element names rather than on button texts, which change with the owner's language.
(function (op, arg) {
  const one = (sel, from) => (from || document).querySelector(sel);
  const all = (sel, from) => [...(from || document).querySelectorAll(sel)];
  const answer = (v) => JSON.stringify(v);
  const words = (e) => ((e && (e.innerText || e.textContent)) || "").trim();

  const BOX = "rich-textarea .ql-editor";
  const SEND = ".send-button.submit button";
  const STOP = ".send-button.stop button";
  const MODE = "[data-test-id=bard-mode-menu-button] button, button.input-area-switch";
  const CHAT = "[data-test-id=conversation][data-conversation-id]";
  const ON_PAGE = "Google's page shows it.";

  // ---- Reply HTML to Markdown ----

  /** Page furniture inside a reply: buttons, menus, footers, and the visual copy of a formula. */
  const SKIP =
    /^(button|gem-[a-z-]+|mat-[a-z-]+|style|script|svg|sources-list|source-footnote|sources-carousel[a-z-]*|message-actions|thumb-[a-z-]+)$/;
  const tag = (n) => (n.tagName || "").toLowerCase();
  const has = (n, c) => !!n.classList && n.classList.contains(c);
  const kids = (n) => [...(n.childNodes || [])];
  /** Text that would otherwise turn into Markdown marks. */
  const plain = (s) => s.replace(/\s+/g, " ").replace(/([\\`*_[\]<>|&~])/g, "\\$1");
  /** A run of backticks longer than any inside the text. */
  const ticks = (s, least) => {
    const most = Math.max(0, ...(s.match(/`+/g) || []).map((m) => m.length));
    return "`".repeat(Math.max(least, most + 1));
  };
  const codeSpan = (s) => {
    const t = ticks(s, 1);
    const pad = s.startsWith("`") || s.endsWith("`") ? " " : "";
    return t + pad + s.replace(/\s*\n\s*/g, " ") + pad + t;
  };
  const fence = (s, lang) => {
    const t = ticks(s, 3);
    return `${t}${lang}\n${s.replace(/\n+$/, "")}\n${t}`;
  };

  function inline(n) {
    if (n.nodeType === 3) return plain(n.nodeValue || "");
    if (n.nodeType !== 1) return "";
    const t = tag(n);
    const math = n.getAttribute("data-math");
    if (math) return codeSpan(math);
    if (SKIP.test(t)) return "";
    if (t === "br") return "\n";
    if (t === "code") return codeSpan(n.textContent || "");
    const inner = kids(n).map(inline).join("");
    const mark = t === "b" || t === "strong" ? "**" : t === "i" || t === "em" ? "*" : t === "del" || t === "s" ? "~~" : "";
    if (mark && inner.trim()) {
      const [, before, mid, after] = /^(\s*)([\s\S]*?)(\s*)$/.exec(inner);
      return before + mark + mid + mark + after;
    }
    if (t === "a") {
      const href = n.getAttribute("href") || "";
      return /^https?:\/\//i.test(href) && inner.trim() ? `[${inner.trim()}](<${href.replace(/[<>\s]/g, encodeURIComponent)}>)` : inner;
    }
    return inner;
  }

  const BLOCK = /^(p|h[1-6]|ul|ol|table|blockquote|pre|hr|div|section|response-element|code-block|table-block)$/;
  const isBlock = (n) =>
    n.nodeType === 1 &&
    ((BLOCK.test(tag(n)) && (tag(n) !== "response-element" || kids(n).some(isBlock))) || has(n, "math-block"));

  function cell(n) {
    // A bar inside code would end the cell; elsewhere `plain` has escaped it already.
    const text = blocks(n).join(" ").replace(/\s*\n\s*/g, " ");
    return text.replace(/(?<!\\)\|/g, "\\|").trim();
  }

  function table(n) {
    const rows = all("tr", n).map((r) => kids(r).filter((c) => /^t[hd]$/.test(tag(c))).map(cell));
    if (!rows.length) return "";
    const wide = Math.max(...rows.map((r) => r.length));
    const line = (r) => `| ${Array.from({ length: wide }, (_, i) => r[i] || "").join(" | ")} |`;
    return [line(rows[0]), `|${" --- |".repeat(wide)}`, ...rows.slice(1).map(line)].join("\n");
  }

  function list(n) {
    let at = Number(n.getAttribute("start")) || 1;
    return kids(n)
      .filter((c) => tag(c) === "li")
      .map((li) => {
        const mark = tag(n) === "ol" ? `${at++}. ` : "- ";
        const parts = blocks(li);
        const text = parts.reduce((a, b) => a + (/^(- |\d+\. )/.test(b) ? "\n" : "\n\n") + b, "").trim();
        return mark + text.replace(/\n(?=[^\n])/g, "\n" + " ".repeat(mark.length));
      })
      .join("\n");
  }

  /** The Markdown blocks inside `n`; loose text between blocks becomes its own paragraph. */
  function blocks(n) {
    const out = [];
    let run = "";
    const flush = () => {
      // A paragraph that starts like a heading, list or quote stays a paragraph.
      if (run.trim()) out.push(run.trim().replace(/^(#{1,6} |[-+] )/, "\\$1").replace(/^(\d+)([.)] )/, "$1\\$2"));
      run = "";
    };
    for (const c of kids(n)) {
      if (!isBlock(c)) {
        run += inline(c);
        continue;
      }
      flush();
      const t = tag(c);
      const math = c.getAttribute("data-math");
      if (math) out.push(fence(math, "latex"));
      else if (/^h[1-6]$/.test(t)) out.push(`${"#".repeat(Number(t[1]))} ${kids(c).map(inline).join("").trim()}`);
      else if (t === "ul" || t === "ol") out.push(list(c));
      else if (t === "table") out.push(table(c));
      else if (t === "hr") out.push("---");
      else if (t === "blockquote") out.push(blocks(c).join("\n\n").replace(/^/gm, "> "));
      else if (t === "code-block" || t === "pre") {
        const code = one("code", c) || c;
        const lang = /language-([\w+#.-]+)/.exec(code.className || "");
        out.push(fence(code.textContent || "", lang ? lang[1] : ""));
      } else out.push(...blocks(c));
    }
    flush();
    return out.filter(Boolean);
  }

  // ---- Reading ----

  /** Things a reply can hold that Central doesn't draw. */
  const RICH = "generated-image, single-image, video-player, audio-player, immersive-entry-chip, deep-research-entry-chip-content, canvas";

  function reply(el, live) {
    const bodies = all("message-content", el).filter((b) => !b.closest("model-thoughts"));
    // Finished replies are read again on every poll, so their Markdown is kept with its element.
    const kept = (window.__centralKept = window.__centralKept || new WeakMap());
    const size = (el.textContent || "").length;
    const old = kept.get(el);
    if (!live && old && old.size === size) return old.text;
    const parts = bodies.map((b) => blocks(b).join("\n\n")).filter(Boolean);
    if (one(RICH, el)) parts.push(`*This reply has a picture or another item. ${ON_PAGE}*`);
    if (!parts.length && !live) parts.push(`*Central can't show this reply. ${ON_PAGE}*`);
    const text = parts.join("\n\n");
    if (!live) kept.set(el, { size, text });
    return text;
  }

  function question(el) {
    const lines = all(".query-text-line", el).map((l) => l.textContent || "");
    const text = (lines.length ? lines.join("\n") : words(one(".query-text", el))).trim();
    const files = one("user-query-file-preview, user-query-file-carousel, .file-preview-container img", el);
    return files ? `${text}\n(sent with a file)`.trim() : text;
  }

  /** Google's chat pages. Images and others have a message box too, which Central must not use. */
  const onChats = () => /^(\/u\/\d+)?\/app(\/|$)/.test(location.pathname);
  /** Where a link of the page leads, without the account's /u/1 in front. */
  const linkPath = (a) => {
    try {
      const url = new URL(a.getAttribute("href"), "https://gemini.google.com/");
      return url.hostname === "gemini.google.com" ? url.pathname.replace(/^\/u\/\d+/, "") : "";
    } catch {
      return "";
    }
  };
  /** Notebooks and chats may come without a title: a narrow page drops them. chat.ts fills them in. */
  function notebooks() {
    const found = new Map();
    for (const a of all("a[href*=notebook]")) {
      const id = (/^\/notebook\/([\w-]{8,64})$/.exec(linkPath(a)) || [])[1];
      if (id && !(found.get(id) || {}).title) found.set(id, { id, title: words(one(".title-text", a)) || words(a) });
    }
    return [...found.values()];
  }
  const chatId = () => (/\/app\/([0-9a-f]{8,40})(?:$|[/?#])/.exec(location.pathname) || [])[1] || null;
  const dialog = () => {
    const open = all("mat-dialog-container").pop();
    return open ? words(open).replace(/\s*\n\s*/g, "\n").slice(0, 300) : null;
  };

  /** The chat's name in the tab title; null until Google has named a new chat. */
  const pageTitle = () => {
    const name = document.title.replace(/(^|\s+[-\u2013]\s+)(Google )?Gemini$/, "").trim();
    return name || null;
  };

  function read() {
    const signedIn = !!one('a[href*="accounts.google.com/SignOut"]');
    const replying = !!one(STOP);
    const turns = all("user-query, model-response");
    const chats = all(CHAT)
      .map((c) => ({
        id: (c.getAttribute("data-conversation-id") || "").replace(/^c_/, ""),
        title: words(one(".title-text", c)),
      }))
      .filter((c) => /^[0-9a-f]{8,40}$/.test(c.id));
    const id = chatId();
    const named = chats.find((c) => c.id === id);
    return {
      onGemini: true,
      signedIn,
      signedOut: !signedIn && !!one('a[href*="accounts.google.com/ServiceLogin"]'),
      ready: !!one(BOX) && onChats(),
      dialog: dialog(),
      path: location.pathname,
      notebooks: notebooks(),
      chatId: id,
      title: (named && named.title) || (id ? pageTitle() : null),
      messages: turns.map((t, i) =>
        tag(t) === "user-query"
          ? { role: "user", text: question(t) }
          : { role: "gemini", text: reply(t, replying && i === turns.length - 1) },
      ),
      replying,
      mode: words(one(MODE)).split("\n")[0].trim() || null,
      chats,
    };
  }

  // ---- Steps ----

  const click = (sel, from) => {
    const b = one(sel, from);
    if (!b || b.disabled || b.getAttribute("aria-disabled") === "true") return false;
    b.click();
    return true;
  };
  const squash = (s) => s.replace(/\s+/g, "");

  const ops = {
    read,
    /** Puts the owner's message in Google's box, in place of whatever is there. */
    type() {
      const box = onChats() && one(BOX);
      if (!box) return { ok: false };
      box.focus();
      window.getSelection().selectAllChildren(box);
      document.execCommand(arg ? "insertText" : "delete", false, arg || undefined);
      return { ok: squash(box.textContent || "") === squash(arg || "") };
    },
    press_send: () => ({ ok: onChats() && click(SEND) }),
    /** Which chat is open and how far it is: tells whether the page took a message or changed chat. */
    count: () => ({
      onGemini: true,
      chatId: chatId(),
      ready: !!one(BOX) && onChats(),
      onChats: onChats(),
      questions: all("user-query").length,
      dialog: dialog(),
    }),
    /** Google adds the exchanges before the shown ones when its chat is scrolled to the top. */
    older() {
      const box = one("infinite-scroller.chat-history");
      if (!box) return { ok: false };
      box.scrollTop = box.scrollTop > 0 ? 0 : 1;
      box.dispatchEvent(new Event("scroll"));
      return { ok: true };
    },
    stop: () => ({ ok: click(STOP) }),
    redo: () => ({ ok: click("[data-test-id=regenerate-button] button", all("model-response").pop()) }),
    redo_pick() {
      const items = all("[data-test-id=regenerate-option]");
      const again = items.find((i) => one('[data-mat-icon-name="refresh"]', i)) || items[items.length - 1];
      if (again) again.click();
      return { ok: !!again, replying: !!one(STOP) };
    },
    modes_toggle: () => ({ ok: click(MODE) }),
    modes: () => ({
      modes: all("[role=menuitemradio][data-test-id^=bard-mode-option]").map((m, i) => ({
        id: m.getAttribute("data-mode-id") || `locked-${i}`,
        label: words(one(".label", m)),
        detail: words(one(".sublabel", m)),
        current: m.getAttribute("aria-checked") === "true",
        available: m.getAttribute("aria-disabled") !== "true" && !!m.getAttribute("data-mode-id"),
      })),
    }),
    mode_pick() {
      const m = all("[role=menuitemradio][data-mode-id]").find((e) => e.getAttribute("data-mode-id") === arg);
      if (!m || m.getAttribute("aria-disabled") === "true") return { ok: false };
      m.click();
      return { ok: true };
    },
    /** The chat list exists only once Google's side menu has been open. */
    show_chats: () => ({ ok: !!one(CHAT) || click("[data-test-id=side-nav-menu-button] button") }),
    open_chat: () => ({ ok: click(`${CHAT.replace("[data-conversation-id]", "")}[data-conversation-id="c_${arg}"] a`) }),
    open_section() {
      const a = all("a[href]").find((l) => linkPath(l) === arg);
      if (a) a.click();
      return { ok: !!a };
    },
    new_chat: () => ({ ok: click('a[href="/app"]') }),
  };

  if (location.hostname !== "gemini.google.com") return answer({ onGemini: false });
  return answer(ops[op] ? ops[op]() : { ok: false });
});
