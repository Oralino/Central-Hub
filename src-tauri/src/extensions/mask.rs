//! Masks secrets in MCP server entries before anything reaches the UI or a preview.
//! Called by the scanner (provides lines), the edit form and every diff the writer builds.
//! Env and header values are always masked; args, URLs and other fields by heuristics,
//! erring towards masking: a masked value is kept unchanged unless the owner replaces it.

use serde_json::{Map, Value};

use super::model::ArgField;

pub const MASK: &str = "•••••";

const SECRET_WORDS: &[&str] = &[
    "key",
    "token",
    "secret",
    "pass",
    "auth",
    "credential",
    "bearer",
    "cookie",
    "session",
];

/// Field names whose values are maps of secrets (all values masked).
const SECRET_MAPS: &[&str] = &["env", "headers", "http_headers", "env_vars", "environment"];
const URL_FIELDS: &[&str] = &["url", "serverUrl", "httpUrl"];

/// True when a field, flag or variable name suggests a secret.
pub fn is_secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|w| n.contains(w))
}

/// True for strings that look like a key or token: long, no spaces or path separators,
/// and a mix of letters and digits.
pub fn looks_like_token(s: &str) -> bool {
    let s = s.trim();
    if s.len() < 20 || s.starts_with('-') {
        return false;
    }
    if s.contains(['/', '\\', ' ', '@']) {
        return false;
    }
    let ok_chars = s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '=' | '+'));
    let letters = s.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let digits = s.chars().filter(|c| c.is_ascii_digit()).count();
    ok_chars && letters >= 4 && digits >= 3
}

/// Arguments shown in the clear: flags, paths and package names, small numbers (ports) and
/// short lowercase words. Anything else (mixed case, letters with digits, long strings) is
/// hidden and kept unless replaced, since it may be a key passed positionally.
fn looks_plain(a: &str) -> bool {
    if a.starts_with('-') || a.contains(['/', '\\', '@']) {
        return true;
    }
    if !a.is_empty() && a.len() <= 6 && a.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    !a.is_empty()
        && a.len() <= 40
        && a.chars()
            .all(|c| c.is_ascii_lowercase() || matches!(c, '-' | '_' | '.' | ':'))
}

/// `mask_value(after)` with hidden values that differ from `before` marked "(changed)", so a
/// preview of a secret-only edit is not empty.
pub fn mask_changed(before: Option<&Value>, after: &Value) -> Value {
    let mut masked = mask_value(after);
    mark_changed(&mut masked, before, after);
    masked
}

fn mark_changed(masked: &mut Value, before: Option<&Value>, after: &Value) {
    match masked {
        Value::Object(map) => {
            for (k, m) in map.iter_mut() {
                if let Some(a) = after.get(k) {
                    mark_changed(m, before.and_then(|b| b.get(k)), a);
                }
            }
        }
        Value::Array(items) => {
            for (i, m) in items.iter_mut().enumerate() {
                if let Some(a) = after.get(i) {
                    mark_changed(m, before.and_then(|b| b.get(i)), a);
                }
            }
        }
        Value::String(s) if s.contains(MASK) && before.is_some_and(|b| b != after) => {
            s.push_str(" (changed)");
        }
        _ => {}
    }
}

/// Masks user info, query strings and token-like path segments of a URL.
/// Returns the masked URL and whether anything was masked.
pub fn mask_url(url: &str) -> (String, bool) {
    let (scheme, rest) = match url.find("://") {
        Some(i) => (&url[..i + 3], &url[i + 3..]),
        None => ("", url),
    };
    let (before_query, query) = match rest.find(['?', '#']) {
        Some(i) => (&rest[..i], Some(&rest[i..])),
        None => (rest, None),
    };
    let (authority, path) = match before_query.find('/') {
        Some(i) => (&before_query[..i], &before_query[i..]),
        None => (before_query, ""),
    };
    let mut masked = false;
    let authority = match authority.rfind('@') {
        Some(i) => {
            masked = true;
            format!("{MASK}@{}", &authority[i + 1..])
        }
        None => authority.to_string(),
    };
    let path: Vec<String> = path
        .split('/')
        .map(|seg| {
            if looks_like_token(seg) {
                masked = true;
                MASK.to_string()
            } else {
                seg.to_string()
            }
        })
        .collect();
    let mut out = format!("{scheme}{authority}{}", path.join("/"));
    if let Some(q) = query {
        masked = true;
        out.push_str(&q[..1]);
        out.push_str(MASK);
    }
    (out, masked)
}

/// Masks command arguments: values after a secret-named flag, `--flag=value` pairs with a
/// secret name, token-like strings and URLs with secrets.
pub fn mask_args(args: &[String]) -> Vec<ArgField> {
    let mut out = Vec::with_capacity(args.len());
    let mut prev_secret_flag = false;
    for a in args {
        let mut masked = prev_secret_flag && !a.starts_with('-');
        prev_secret_flag = false;
        let mut value = a.clone();
        if !masked {
            if let Some((flag, _)) = a.split_once('=')
                && is_secret_name(flag)
                && !flag.contains(['/', '\\'])
            {
                value = format!("{flag}={MASK}");
                out.push(ArgField {
                    value,
                    masked: true,
                });
                continue;
            }
            if a.starts_with('-') && is_secret_name(a) && !a.contains('=') {
                prev_secret_flag = true;
            } else if a.contains("://") {
                let (u, m) = mask_url(a);
                if m {
                    value = u;
                    masked = true;
                }
            } else if !looks_plain(a) {
                masked = true;
            }
        }
        if masked && value == *a {
            value = MASK.to_string();
        }
        out.push(ArgField { value, masked });
    }
    out
}

/// A copy of an MCP server entry (or any config subtree) that is safe to show.
pub fn mask_value(v: &Value) -> Value {
    mask_in(v)
}

fn mask_in(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, val) in map {
                let masked = if SECRET_MAPS.contains(&k.as_str()) {
                    mask_all_strings(val)
                } else if URL_FIELDS.contains(&k.as_str()) {
                    match val {
                        Value::String(s) => Value::String(mask_url(s).0),
                        other => mask_in(other),
                    }
                } else if k == "args" {
                    match val {
                        Value::Array(items) => {
                            let strings: Vec<String> = items
                                .iter()
                                .map(|i| {
                                    i.as_str()
                                        .map(str::to_string)
                                        .unwrap_or_else(|| i.to_string())
                                })
                                .collect();
                            Value::Array(
                                mask_args(&strings)
                                    .into_iter()
                                    .map(|f| Value::String(f.value))
                                    .collect(),
                            )
                        }
                        other => mask_in(other),
                    }
                } else if is_secret_name(k) {
                    mask_all_strings(val)
                } else {
                    mask_in(val)
                };
                out.insert(k.clone(), masked);
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(mask_in).collect()),
        Value::String(s) if looks_like_token(s) => Value::String(MASK.into()),
        Value::String(s) if s.contains("://") => Value::String(mask_url(s).0),
        other => other.clone(),
    }
}

fn mask_all_strings(v: &Value) -> Value {
    match v {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, val)| (k.clone(), mask_all_strings(val)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(mask_all_strings).collect()),
        Value::String(_) | Value::Number(_) => Value::String(MASK.into()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn env_and_headers_are_always_masked() {
        let v = json!({"command": "node", "env": {"PORT": "8080", "API_KEY": "abc"}, "headers": {"Authorization": "Bearer x"}});
        let m = mask_value(&v);
        assert_eq!(m["env"]["PORT"], MASK);
        assert_eq!(m["env"]["API_KEY"], MASK);
        assert_eq!(m["headers"]["Authorization"], MASK);
        assert_eq!(m["command"], "node");
    }

    #[test]
    fn urls_lose_query_and_userinfo() {
        assert_eq!(
            mask_url("https://mcp.example.com/mcp").0,
            "https://mcp.example.com/mcp"
        );
        assert_eq!(
            mask_url("https://user:pw@h.example.com/x?api_key=1").0,
            format!("https://{MASK}@h.example.com/x?{MASK}")
        );
        let (u, m) = mask_url("https://h.example.com/mcp/sk9f8a7d6s5f4a3s2d1f0gh");
        assert!(m);
        assert_eq!(u, format!("https://h.example.com/mcp/{MASK}"));
    }

    #[test]
    fn args_after_secret_flags_and_tokens_are_masked() {
        let args: Vec<String> = [
            "-y",
            "@modelcontextprotocol/server-github",
            "--api-key",
            "hunter2",
            "--token=abc",
            "ghp_1234567890abcdefABCDEF",
            "C:\\Users\\me\\server.mjs",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let m = mask_args(&args);
        let vals: Vec<&str> = m.iter().map(|f| f.value.as_str()).collect();
        assert_eq!(vals[0], "-y");
        assert_eq!(vals[1], "@modelcontextprotocol/server-github");
        assert_eq!(vals[2], "--api-key");
        assert_eq!(vals[3], MASK);
        assert_eq!(vals[4], format!("--token={MASK}"));
        assert_eq!(vals[5], MASK);
        assert_eq!(vals[6], "C:\\Users\\me\\server.mjs");
        assert!(m[3].masked && m[4].masked && m[5].masked && !m[6].masked);
    }

    #[test]
    fn positional_secrets_are_hidden_and_plain_args_shown() {
        let args: Vec<String> = [
            "-p",
            "hunter2",
            "AbCdEfGhIjKlMnOp",
            "serve",
            "8080",
            "my-server",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let m: Vec<bool> = mask_args(&args).iter().map(|f| f.masked).collect();
        assert_eq!(m, vec![false, true, true, false, false, false]);
    }

    #[test]
    fn changed_hidden_values_are_marked() {
        let before = json!({"env": {"A": "old", "B": "same"}});
        let after = json!({"env": {"A": "new", "B": "same"}});
        let m = mask_changed(Some(&before), &after);
        assert_eq!(m["env"]["A"], format!("{MASK} (changed)"));
        assert_eq!(m["env"]["B"], MASK);
    }

    #[test]
    fn secret_named_fields_are_masked_anywhere() {
        let v =
            json!({"oauth": {"clientSecret": "s", "clientId": "id"}, "bearer_token_env_var": "GH"});
        let m = mask_value(&v);
        // "oauth" itself reads as secret, so the whole block is masked.
        assert_eq!(m["oauth"]["clientSecret"], MASK);
        assert_eq!(m["oauth"]["clientId"], MASK);
        assert_eq!(m["bearer_token_env_var"], MASK);
    }
}
