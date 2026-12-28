// Added to every page of the hub's browser (T-067 + T-066) as a webview initialization script.
// Collects console messages, errors, requests, the element picker's result and the owner's own
// clicks and keys into a queue that the hub drains by evaluating `__hubDev.drain()`; it does
// nothing in nested frames. The page can read this queue, but it only holds the page's own
// output, and nothing here reaches outside the page.
(function () {
  if (window.__hubDev || window.parent !== window) return;
  var queue = [];
  function send(msg) {
    queue.push(msg);
    if (queue.length > 400) queue.splice(0, queue.length - 400);
  }
  function show(v) {
    if (typeof v === "string") return v;
    if (v instanceof Error) return v.stack || v.name + ": " + v.message;
    try {
      var s = JSON.stringify(v, null, 0);
      return s === undefined ? String(v) : s;
    } catch (e) {
      return String(v);
    }
  }
  function where(stack) {
    var lines = String(stack || "").split("\n");
    for (var i = 0; i < lines.length; i++) {
      var m = lines[i].match(/\/([^/\s?#)]+)(?:\?[^:\s)]*)?:(\d+):\d+\)?\s*$/);
      if (m && m[1].indexOf("__hub") < 0) return m[1] + ":" + m[2];
    }
    return "";
  }

  ["log", "info", "warn", "error", "debug"].forEach(function (level) {
    var orig = console[level];
    console[level] = function () {
      var args = Array.prototype.slice.call(arguments);
      var src = where(new Error().stack.split("\n").slice(2).join("\n"));
      send({ type: "console", level: level, text: args.map(show).join(" ").slice(0, 4000), source: src });
      return orig.apply(console, arguments);
    };
  });
  addEventListener("error", function (e) {
    if (e.target && e.target !== window && e.target.tagName) {
      var url = e.target.src || e.target.href || "";
      send({ type: "console", level: "error", text: "Couldn't load " + e.target.tagName.toLowerCase() + " " + url, source: "" });
      return;
    }
    var src = e.filename ? (e.filename.split("/").pop().split("?")[0] || "page") + ":" + e.lineno : where(e.error && e.error.stack);
    send({ type: "console", level: "error", text: e.error ? show(e.error) : String(e.message), source: src });
  }, true);
  addEventListener("unhandledrejection", function (e) {
    var r = e.reason;
    send({ type: "console", level: "error", text: "Unhandled rejection: " + show(r), source: where(r && r.stack) });
  });

  function request(method, url, status, start, failed) {
    send({
      type: "request",
      method: String(method || "GET").toUpperCase(),
      url: String(url),
      status: status,
      ms: Math.round(performance.now() - start),
      failed: !!failed,
    });
  }
  if (window.fetch) {
    var origFetch = window.fetch;
    window.fetch = function (input, init) {
      var start = performance.now();
      var method = (init && init.method) || (input && input.method) || "GET";
      var url = typeof input === "string" ? input : (input && input.url) || String(input);
      return origFetch.apply(this, arguments).then(
        function (res) {
          request(method, url, res.status, start, !res.ok);
          return res;
        },
        function (err) {
          request(method, url, 0, start, true);
          throw err;
        },
      );
    };
  }
  var XHR = window.XMLHttpRequest && window.XMLHttpRequest.prototype;
  if (XHR) {
    var open = XHR.open;
    var sendXhr = XHR.send;
    XHR.open = function (method, url) {
      this.__hub = { method: method, url: url };
      return open.apply(this, arguments);
    };
    XHR.send = function () {
      var info = this.__hub;
      if (info) {
        var start = performance.now();
        var xhr = this;
        this.addEventListener("loadend", function () {
          request(info.method, info.url, xhr.status, start, xhr.status === 0 || xhr.status >= 400);
        });
      }
      return sendXhr.apply(this, arguments);
    };
  }

  // Element picker.
  var box = null;
  var picking = false;
  function describe(el) {
    var tag = el.tagName.toLowerCase();
    var cls = (typeof el.className === "string" ? el.className : "").trim().split(/\s+/).filter(Boolean);
    return tag + (el.id ? "#" + el.id : "") + (cls.length ? "." + cls.slice(0, 2).join(".") : "");
  }
  function selector(el) {
    var parts = [];
    while (el && el.nodeType === 1 && parts.length < 5) {
      if (el.id) {
        parts.unshift("#" + el.id);
        break;
      }
      var tag = el.tagName.toLowerCase();
      var p = el.parentElement;
      if (p) {
        var same = Array.prototype.filter.call(p.children, function (c) {
          return c.tagName === el.tagName;
        });
        if (same.length > 1) tag += ":nth-of-type(" + (same.indexOf(el) + 1) + ")";
      }
      parts.unshift(tag);
      el = p;
    }
    return parts.join(" > ");
  }
  function place(el) {
    if (!box) {
      box = document.createElement("div");
      box.setAttribute("data-hub-picker", "");
      box.style.cssText =
        "position:fixed;z-index:2147483647;pointer-events:none;border:2px solid #3B9EFF;background:rgba(59,158,255,.08);box-sizing:border-box";
      var tag = document.createElement("span");
      tag.style.cssText =
        "position:absolute;right:-2px;top:-22px;font:11px/18px ui-monospace,Consolas,monospace;padding:0 6px;border-radius:4px;background:#3B9EFF;color:#000;white-space:nowrap";
      box.appendChild(tag);
      document.documentElement.appendChild(box);
    }
    var r = el.getBoundingClientRect();
    box.style.left = r.left + "px";
    box.style.top = r.top + "px";
    box.style.width = r.width + "px";
    box.style.height = r.height + "px";
    box.firstChild.textContent = describe(el) + " (" + Math.round(r.width) + " × " + Math.round(r.height) + ")";
    box.firstChild.style.top = r.top < 24 ? "auto" : "-22px";
    box.firstChild.style.bottom = r.top < 24 ? "-22px" : "auto";
    box.style.display = "block";
  }
  function onMove(e) {
    if (e.target && e.target.nodeType === 1) place(e.target);
  }
  function onClick(e) {
    e.preventDefault();
    e.stopPropagation();
    var el = e.target;
    var r = el.getBoundingClientRect();
    var cs = getComputedStyle(el);
    send({
      type: "picked",
      label: describe(el),
      selector: selector(el),
      width: Math.round(r.width),
      height: Math.round(r.height),
      text: (el.innerText || "").trim().slice(0, 300),
      html: el.outerHTML.slice(0, 3000),
      styles: {
        display: cs.display,
        position: cs.position,
        margin: cs.margin,
        padding: cs.padding,
        font: cs.fontSize + " " + cs.fontWeight + " " + cs.fontFamily.split(",")[0],
        color: cs.color,
        background: cs.backgroundColor,
      },
    });
    stopPick();
  }
  function startPick() {
    if (picking) return;
    picking = true;
    addEventListener("mousemove", onMove, true);
    addEventListener("click", onClick, true);
  }
  function stopPick() {
    picking = false;
    removeEventListener("mousemove", onMove, true);
    removeEventListener("click", onClick, true);
    if (box) box.style.display = "none";
    send({ type: "pick-ended" });
  }

  // The owner's own input (not the agent's scripted clicks) tells the hub to pause the agent.
  ["click", "keydown"].forEach(function (t) {
    addEventListener(t, function (e) {
      if (e.isTrusted && !picking) send({ type: "user-input" });
    }, true);
  });

  // The outline on the element the agent last touched.
  var mark = null;
  var markTimer = 0;
  function markEl(el, label) {
    if (!mark) {
      mark = document.createElement("div");
      mark.setAttribute("data-hub-picker", "");
      mark.style.cssText =
        "position:fixed;z-index:2147483646;pointer-events:none;border:2px solid #3B9EFF;border-radius:4px;box-sizing:border-box";
      var tag = document.createElement("span");
      tag.style.cssText =
        "position:absolute;right:-2px;top:-22px;font:11px/18px ui-monospace,Consolas,monospace;padding:0 6px;border-radius:4px;background:#3B9EFF;color:#000;white-space:nowrap";
      mark.appendChild(tag);
      document.documentElement.appendChild(mark);
    }
    var r = el.getBoundingClientRect();
    mark.style.left = r.left + "px";
    mark.style.top = r.top + "px";
    mark.style.width = r.width + "px";
    mark.style.height = r.height + "px";
    mark.firstChild.textContent = label;
    mark.firstChild.style.top = r.top < 24 ? "auto" : "-22px";
    mark.firstChild.style.bottom = r.top < 24 ? "-22px" : "auto";
    mark.style.display = "block";
    clearTimeout(markTimer);
    markTimer = setTimeout(function () {
      mark.style.display = "none";
    }, 8000);
  }

  var api = {
    drain: function () {
      var out = queue;
      queue = [];
      return JSON.stringify(out);
    },
    cmd: function (name) {
      if (name === "pick") startPick();
      else if (name === "unpick" && picking) stopPick();
      else if (name === "unmark" && mark) mark.style.display = "none";
    },
    mark: markEl,
    describe: describe,
  };
  // Not replaceable by the page (a casual guard; the hub validates what it reads anyway).
  Object.defineProperty(window, "__hubDev", { value: api, writable: false, configurable: false });
  send({ type: "ready" });
})();
