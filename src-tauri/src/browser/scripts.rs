//! JavaScript the agent tools run inside the page (T-067). Each is an expression that gives a
//! JSON string, which `eval_json` parses. Elements are numbered with a `data-hub-i`
//! attribute by SNAPSHOT, so later clicks and typing find them again.

/// Address, title, the visible clickable elements (numbered) and the page text.
pub const SNAPSHOT: &str = r#"(() => {
  document.querySelectorAll('[data-hub-i]').forEach(e => e.removeAttribute('data-hub-i'));
  const sel = 'a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=tab],[role=menuitem],[onclick]';
  const out = [];
  for (const el of document.querySelectorAll(sel)) {
    if (out.length >= 80) break;
    const r = el.getBoundingClientRect();
    const st = getComputedStyle(el);
    if (r.width < 2 || r.height < 2 || st.visibility === 'hidden' || st.display === 'none' || el.disabled) continue;
    const n = out.length + 1;
    el.setAttribute('data-hub-i', String(n));
    const tag = el.tagName.toLowerCase() + (el.type && el.tagName === 'INPUT' ? '[' + el.type + ']' : '');
    const text = (el.innerText || (el.type === 'password' ? '' : el.value) || el.getAttribute('aria-label') || el.placeholder || el.title || '').trim().replace(/\s+/g, ' ').slice(0, 80);
    out.push({ i: n, tag, text, href: el.tagName === 'A' ? String(el.href).slice(0, 160) : '' });
  }
  const text = (document.body ? document.body.innerText : '').replace(/\n{3,}/g, '\n\n').trim().slice(0, 6000);
  return JSON.stringify({ url: location.href, title: document.title, scrollY: Math.round(scrollY), height: document.documentElement.scrollHeight, elements: out, text });
})()"#;

pub const HISTORY_BACK: &str = "(() => { history.back(); return JSON.stringify({ ok: true }); })()";

const MISSING: &str = "No element with that number. Call browser_read for the current numbers.";

/// Clicks the element numbered `i`.
pub fn click(i: u64) -> String {
    format!(
        r#"(() => {{
  const el = document.querySelector('[data-hub-i="{i}"]');
  if (!el) return JSON.stringify({{ error: {miss} }});
  el.scrollIntoView({{ block: 'center' }});
  const label = (window.__hubDev ? window.__hubDev.describe(el) : el.tagName.toLowerCase());
  if (window.__hubDev) window.__hubDev.mark(el, 'clicked · ' + label);
  el.click();
  return JSON.stringify({{ ok: true, label }});
}})()"#,
        miss = serde_json::to_string(MISSING).unwrap_or_default()
    )
}

/// Replaces the content of the input numbered `i` with `text`, firing the events pages
/// listen for; `submit` then presses Enter (and submits the form if there is one).
pub fn type_text(i: u64, text: &str, submit: bool) -> String {
    format!(
        r#"(() => {{
  const el = document.querySelector('[data-hub-i="{i}"]');
  if (!el) return JSON.stringify({{ error: {miss} }});
  el.scrollIntoView({{ block: 'center' }});
  const label = (window.__hubDev ? window.__hubDev.describe(el) : el.tagName.toLowerCase());
  if (window.__hubDev) window.__hubDev.mark(el, 'typed in · ' + label);
  el.focus();
  const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  const setter = Object.getOwnPropertyDescriptor(proto, 'value');
  if (el.isContentEditable) el.textContent = {text};
  else if (setter && setter.set) setter.set.call(el, {text});
  else return JSON.stringify({{ error: 'That element is not a text field.' }});
  el.dispatchEvent(new Event('input', {{ bubbles: true }}));
  el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  if ({submit}) {{
    for (const t of ['keydown', 'keypress', 'keyup'])
      el.dispatchEvent(new KeyboardEvent(t, {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }}));
    if (el.form) {{ if (el.form.requestSubmit) el.form.requestSubmit(); else el.form.submit(); }}
  }}
  return JSON.stringify({{ ok: true, label }});
}})()"#,
        miss = serde_json::to_string(MISSING).unwrap_or_default(),
        text = serde_json::to_string(text).unwrap_or_default(),
    )
}

/// Scrolls by most of a screen, or to the top or bottom.
pub fn scroll(direction: &str) -> String {
    let call = match direction {
        "up" => "window.scrollBy(0, -innerHeight * 0.8)",
        "top" => "window.scrollTo(0, 0)",
        "bottom" => "window.scrollTo(0, document.documentElement.scrollHeight)",
        _ => "window.scrollBy(0, innerHeight * 0.8)",
    };
    format!("(() => {{ {call}; return JSON.stringify({{ ok: true }}); }})()")
}
