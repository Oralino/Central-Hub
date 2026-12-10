//! Reads another tool's JSON config and writes it back so a change touches only the lines
//! it must: top-level members the change doesn't touch are copied byte for byte (their
//! escaping and spacing may differ from serde's, as in Claude Code's ~/.claude.json), and
//! changed members are rendered in the file's style (indent, line endings, final newline, BOM).
//! Used by the writer; key order is kept by serde_json's `preserve_order` feature.
//! Also builds the masked, line-based preview diff of the sections a change touches.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, ser::PrettyFormatter};

use super::mask::{mask_changed, mask_value};
use super::model::{DiffKind, DiffLine};

/// A parsed JSON config file plus how it was formatted.
#[derive(Debug, Clone)]
pub struct JsonDoc {
    pub path: PathBuf,
    /// Exact bytes read, or `None` when the file did not exist.
    pub original: Option<Vec<u8>>,
    pub value: Value,
    indent: Vec<u8>,
    crlf: bool,
    trailing_newline: bool,
    bom: bool,
}

impl JsonDoc {
    /// Reads and parses `path`. A missing file is an error unless `create_with` is given,
    /// in which case the document starts as that value.
    pub fn read(path: &Path, display: &str, create_with: Option<Value>) -> Result<Self, String> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return match create_with {
                    Some(value) => Ok(Self {
                        path: path.to_path_buf(),
                        original: None,
                        value,
                        indent: b"  ".to_vec(),
                        crlf: false,
                        trailing_newline: true,
                        bom: false,
                    }),
                    None => Err(format!("{display} doesn't exist.")),
                };
            }
            Err(e) => return Err(format!("Couldn't read {display}: {e}.")),
        };
        let bom = bytes.starts_with(b"\xEF\xBB\xBF");
        let body = if bom { &bytes[3..] } else { &bytes[..] };
        let value: Value = serde_json::from_slice(body)
            .map_err(|e| format!("{display} isn't valid JSON ({e}). Fix it in the tool first."))?;
        if !value.is_object() {
            return Err(format!("{display} doesn't hold a JSON object."));
        }
        Ok(Self {
            path: path.to_path_buf(),
            indent: detect_indent(body),
            crlf: body.windows(2).any(|w| w == b"\r\n"),
            trailing_newline: body.ends_with(b"\n"),
            bom,
            original: Some(bytes),
            value,
        })
    }

    /// The bytes to write for `new`: a splice of the original when possible, else a full
    /// render in the file's style.
    pub fn render(&self, new: &Value) -> Vec<u8> {
        self.splice(new).unwrap_or_else(|| self.render_full(new))
    }

    /// True when writing `new` would also rewrite lines the change doesn't touch (the plan
    /// then warns the owner).
    pub fn rewrites_other_lines(&self, new: &Value) -> bool {
        match &self.original {
            Some(orig) => self.splice(new).is_none() && self.render_full(&self.value) != *orig,
            None => false,
        }
    }

    /// The whole document rendered in this file's style.
    fn render_full(&self, value: &Value) -> Vec<u8> {
        let mut out = self.pretty(value);
        if self.trailing_newline {
            out.push(b'\n');
        }
        self.finish(out)
    }

    fn pretty(&self, value: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        let fmt = PrettyFormatter::with_indent(&self.indent);
        let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
        value
            .serialize(&mut ser)
            .expect("serialising a Value cannot fail");
        out
    }

    /// Line endings and BOM as in the original.
    fn finish(&self, mut out: Vec<u8>) -> Vec<u8> {
        if self.crlf {
            out = to_crlf(&out);
        }
        if self.bom {
            let mut with_bom = b"\xEF\xBB\xBF".to_vec();
            with_bom.extend(out);
            out = with_bom;
        }
        out
    }

    /// Rebuilds the file from the original bytes, replacing only top-level members whose
    /// value changed and appending new ones. `None` when that isn't safe (keys reordered,
    /// empty object, unusual layout); the result is re-parsed and must equal `new`.
    fn splice(&self, new: &Value) -> Option<Vec<u8>> {
        let orig = self.original.as_ref()?;
        let body = if self.bom { &orig[3..] } else { &orig[..] };
        let (old_obj, new_obj) = (self.value.as_object()?, new.as_object()?);
        let members = top_members(body)?;
        if members.is_empty() {
            return None;
        }
        let kept_old: Vec<&str> = members
            .iter()
            .map(|m| m.key.as_str())
            .filter(|k| new_obj.contains_key(*k))
            .collect();
        let kept_new: Vec<&str> = new_obj
            .keys()
            .map(String::as_str)
            .filter(|k| old_obj.contains_key(*k))
            .collect();
        if kept_old != kept_new {
            return None;
        }
        let nl: &[u8] = if self.crlf { b"\r\n" } else { b"\n" };
        let sep: Vec<u8> = if members.len() >= 2 {
            body[members[0].value_end..members[1].start].to_vec()
        } else {
            [b",".as_slice(), nl, &self.indent].concat()
        };
        if !sep.starts_with(b",") {
            return None;
        }
        let embed = |v: &Value| -> Vec<u8> {
            let mut text = Vec::new();
            for &b in &self.pretty(v) {
                text.push(b);
                if b == b'\n' {
                    text.extend_from_slice(&self.indent);
                }
            }
            if self.crlf { to_crlf(&text) } else { text }
        };
        let mut parts: Vec<Vec<u8>> = Vec::new();
        for m in &members {
            let Some(nv) = new_obj.get(&m.key) else {
                continue;
            };
            if old_obj.get(&m.key) == Some(nv) {
                parts.push(body[m.start..m.value_end].to_vec());
            } else {
                parts.push([&body[m.start..m.value_start], embed(nv).as_slice()].concat());
            }
        }
        for (k, v) in new_obj.iter().filter(|(k, _)| !old_obj.contains_key(*k)) {
            let key = serde_json::to_vec(k).ok()?;
            parts.push([key.as_slice(), b": ", embed(v).as_slice()].concat());
        }
        if parts.is_empty() {
            return None;
        }
        let first = members.first()?.start;
        let last = members.last()?.value_end;
        let mut out = body[..first].to_vec();
        out.extend(parts.join(sep.as_slice()));
        out.extend_from_slice(&body[last..]);
        if serde_json::from_slice::<Value>(&out).ok().as_ref() != Some(new) {
            return None;
        }
        if self.bom {
            out.splice(0..0, b"\xEF\xBB\xBF".iter().copied());
        }
        Some(out)
    }
}

/// A top-level member's byte span: `start` is the key's opening quote, the value runs
/// from `value_start` to `value_end` (exclusive).
struct Member {
    key: String,
    start: usize,
    value_start: usize,
    value_end: usize,
}

/// Finds the members of the top-level object, or `None` if the text is not one object.
fn top_members(b: &[u8]) -> Option<Vec<Member>> {
    let mut i = skip_ws(b, 0);
    if b.get(i) != Some(&b'{') {
        return None;
    }
    i = skip_ws(b, i + 1);
    let mut out = Vec::new();
    if b.get(i) == Some(&b'}') {
        return Some(out);
    }
    loop {
        let start = i;
        let key_end = scan_string(b, i)?;
        let key: String = serde_json::from_slice(&b[start..key_end]).ok()?;
        i = skip_ws(b, key_end);
        if b.get(i) != Some(&b':') {
            return None;
        }
        let value_start = skip_ws(b, i + 1);
        let value_end = scan_value(b, value_start)?;
        out.push(Member {
            key,
            start,
            value_start,
            value_end,
        });
        i = skip_ws(b, value_end);
        match b.get(i)? {
            b',' => i = skip_ws(b, i + 1),
            b'}' => return Some(out),
            _ => return None,
        }
    }
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
        i += 1;
    }
    i
}

/// `i` at an opening quote; returns the index after the closing quote.
fn scan_string(b: &[u8], mut i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// Returns the index just after the JSON value starting at `i`.
fn scan_value(b: &[u8], i: usize) -> Option<usize> {
    match b.get(i)? {
        b'"' => scan_string(b, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = scan_string(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r')
            {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

fn detect_indent(body: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(body);
    for line in text.lines().skip(1) {
        let ws: String = line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        if !ws.is_empty() {
            return ws.into_bytes();
        }
    }
    b"  ".to_vec()
}

fn to_crlf(lf: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(lf.len() + lf.len() / 20);
    for &b in lf {
        if b == b'\n' {
            out.push(b'\r');
        }
        out.push(b);
    }
    out
}

/// Gets the value at a key path, if present.
pub fn get_path<'a>(root: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(root, |v, k| v.get(k))
}

/// Masked text of the sections at `paths`, each shown as `"<last key>": <value>`.
/// Missing sections are left out, so an added or removed section shows as added or removed lines.
pub fn section_text(root: &Value, paths: &[Vec<String>]) -> String {
    let mut parts = Vec::new();
    for p in paths {
        if let Some(v) = get_path(root, p) {
            let key = p.last().map(String::as_str).unwrap_or("");
            let body = serde_json::to_string_pretty(&mask_value(v)).unwrap_or_default();
            parts.push(format!(
                "{}: {body}",
                serde_json::to_string(key).unwrap_or_default()
            ));
        }
    }
    parts.join("\n")
}

/// Masked line diff between the same sections before and after a change.
/// Hidden values that changed show as "••••• (changed)" on the after side.
pub fn section_diff(before: &Value, after: &Value, paths: &[Vec<String>]) -> Vec<DiffLine> {
    let mut parts = Vec::new();
    for p in paths {
        if let Some(v) = get_path(after, p) {
            let key = p.last().map(String::as_str).unwrap_or("");
            let masked = mask_changed(get_path(before, p), v);
            let body = serde_json::to_string_pretty(&masked).unwrap_or_default();
            parts.push(format!(
                "{}: {body}",
                serde_json::to_string(key).unwrap_or_default()
            ));
        }
    }
    line_diff(&section_text(before, paths), &parts.join("\n"), 3)
}

/// Line diff (longest common subsequence) with `context` unchanged lines kept around each
/// change; longer unchanged runs collapse to a single "…" line.
pub fn line_diff(a: &str, b: &str, context: usize) -> Vec<DiffLine> {
    let a: Vec<&str> = a.lines().collect();
    let b: Vec<&str> = b.lines().collect();
    let (n, m) = (a.len(), b.len());
    // The LCS table is n*m; for very large sections show a plain before/after instead.
    if n.saturating_mul(m) > 4_000_000 {
        let mut out: Vec<DiffLine> = a
            .iter()
            .take(200)
            .map(|l| DiffLine {
                kind: DiffKind::Del,
                text: l.to_string(),
            })
            .collect();
        out.extend(b.iter().take(200).map(|l| DiffLine {
            kind: DiffKind::Add,
            text: l.to_string(),
        }));
        out.push(DiffLine {
            kind: DiffKind::Ctx,
            text: "… (too long to compare line by line)".into(),
        });
        return out;
    }
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if a[i] == b[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut full = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            full.push(DiffLine {
                kind: DiffKind::Ctx,
                text: a[i].to_string(),
            });
            i += 1;
            j += 1;
        } else if j < m && (i == n || lcs[i][j + 1] >= lcs[i + 1][j]) {
            full.push(DiffLine {
                kind: DiffKind::Add,
                text: b[j].to_string(),
            });
            j += 1;
        } else {
            full.push(DiffLine {
                kind: DiffKind::Del,
                text: a[i].to_string(),
            });
            i += 1;
        }
    }
    let changed: Vec<usize> = full
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind != DiffKind::Ctx)
        .map(|(i, _)| i)
        .collect();
    let keep = |idx: usize| changed.iter().any(|&c| idx.abs_diff(c) <= context);
    let mut out = Vec::new();
    let mut skipped = false;
    for (idx, line) in full.into_iter().enumerate() {
        if line.kind != DiffKind::Ctx || keep(idx) {
            out.push(line);
            skipped = false;
        } else if !skipped {
            out.push(DiffLine {
                kind: DiffKind::Ctx,
                text: "…".into(),
            });
            skipped = true;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tmp_file(name: &str, content: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join(name);
        std::fs::write(&p, content).unwrap();
        (dir, p)
    }

    #[test]
    fn keeps_style_and_key_order() {
        let src = b"{\r\n    \"z\": 1,\r\n    \"a\": {\r\n        \"b\": [\r\n            1.5\r\n        ]\r\n    }\r\n}";
        let (_d, p) = tmp_file("c.json", src);
        let doc = JsonDoc::read(&p, "c.json", None).unwrap();
        assert!(!doc.rewrites_other_lines(&doc.value));
        let mut v = doc.value.clone();
        v["a"]["c"] = json!(true);
        let out = String::from_utf8(doc.render(&v)).unwrap();
        assert!(out.starts_with("{\r\n    \"z\": 1,"));
        assert!(out.contains("        \"c\": true\r\n"));
        assert!(!out.ends_with('\n'));
    }

    #[test]
    fn two_space_with_final_newline_round_trips() {
        let src = b"{\n  \"mcpServers\": {\n    \"x\": {\n      \"command\": \"node\",\n      \"args\": []\n    }\n  },\n  \"n\": 12345678901234\n}\n";
        let (_d, p) = tmp_file("m.json", src);
        let doc = JsonDoc::read(&p, "m.json", None).unwrap();
        assert_eq!(doc.render(&doc.value), src.to_vec());
    }

    #[test]
    fn splice_keeps_untouched_members_byte_for_byte() {
        // Mixed escaping like Claude Code's ~/.claude.json: serde alone would rewrite it.
        let src = "{\n  \"tip\": \"caf\\u00e9 and café\",\n  \"n\": 1.50,\n  \"mcpServers\": {\n    \"a\": {\n      \"command\": \"x\"\n    }\n  }\n}";
        let (_d, p) = tmp_file("cj.json", src.as_bytes());
        let doc = JsonDoc::read(&p, "cj.json", None).unwrap();
        let mut v = doc.value.clone();
        v["mcpServers"]["b"] = json!({"command": "y"});
        let out = String::from_utf8(doc.render(&v)).unwrap();
        assert!(out.starts_with("{\n  \"tip\": \"caf\\u00e9 and café\",\n  \"n\": 1.50,\n"));
        assert!(out.contains("    \"b\": {\n      \"command\": \"y\"\n    }\n  }\n}"));
        assert!(!out.ends_with('\n'));
        // Add and remove whole top-level keys.
        let mut v2 = doc.value.clone();
        v2.as_object_mut().unwrap().shift_remove("n");
        v2["parked"] = json!({});
        let out2 = String::from_utf8(doc.render(&v2)).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&out2).unwrap(), v2);
        assert!(out2.contains("caf\\u00e9") && out2.ends_with("\"parked\": {}\n}"));
        assert!(!doc.rewrites_other_lines(&v2));
    }

    #[test]
    fn missing_file_is_an_error_unless_created() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("none.json");
        assert!(JsonDoc::read(&p, "none.json", None).is_err());
        let doc = JsonDoc::read(&p, "none.json", Some(json!({"mcpServers": {}}))).unwrap();
        assert!(doc.original.is_none());
    }

    #[test]
    fn invalid_json_is_reported_without_contents() {
        let (_d, p) = tmp_file("bad.json", b"{\"key\": \"sk-secret\",,}");
        let err = JsonDoc::read(&p, "bad.json", None).unwrap_err();
        assert!(err.contains("isn't valid JSON"));
        assert!(!err.contains("sk-secret"));
    }

    #[test]
    fn diff_marks_added_line_and_masks() {
        let before = json!({"mcpServers": {"g": {"command": "node", "env": {"K": "v1"}}}});
        let mut after = before.clone();
        after["mcpServers"]["g"]["disabled"] = json!(true);
        let d = section_diff(&before, &after, &[vec!["mcpServers".into(), "g".into()]]);
        assert!(
            d.iter()
                .any(|l| l.kind == DiffKind::Add && l.text.contains("\"disabled\": true"))
        );
        assert!(d.iter().all(|l| !l.text.contains("v1")));
    }

    #[test]
    fn long_unchanged_runs_collapse() {
        let a = (0..20)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let b = a.replace("l10", "changed");
        let d = line_diff(&a, &b, 2);
        assert_eq!(d.iter().filter(|l| l.text == "…").count(), 2);
        assert_eq!(d.iter().filter(|l| l.kind != DiffKind::Ctx).count(), 2);
    }
}
