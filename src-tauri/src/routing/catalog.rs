//! The built-in API providers (T-193): names, addresses and links from `catalog.json`, compiled
//! in. Only OpenAI-compatible chat providers; their models are asked for live (`health`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// Longest value of an extra field, such as Cloudflare's account id.
const MAX_FIELD: usize = 100;

fn default_models_path() -> String {
    "/models".into()
}

/// One provider. Sent to the UI as it is, apart from `models_path`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub key_url: String,
    #[serde(default)]
    pub docs_url: String,
    #[serde(default)]
    pub keyless: bool,
    #[serde(default)]
    pub free_tier: bool,
    /// The prefix `/chat/completions` is added to; `{field}` stands for a value of `fields`.
    pub base_url: String,
    /// Added to `base_url` for the model list; each leading `/..` drops one segment of it.
    #[serde(default = "default_models_path", skip_serializing)]
    pub models_path: String,
    #[serde(default)]
    pub fields: Vec<String>,
}

impl Provider {
    /// Takes the values this provider needs out of `given`, refusing a missing one or anything
    /// but letters, digits, `-` and `_`, so a value can't change which server is asked. Called by
    /// `commands` when a provider is connected.
    pub fn check_fields(
        &self,
        given: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, String> {
        self.fields
            .iter()
            .map(|name| {
                let value = given.get(name).map(|v| v.trim()).unwrap_or_default();
                if !valid_value(value) {
                    return Err(format!(
                        "{} needs {name}: letters, digits, - and _ only.",
                        self.name
                    ));
                }
                Ok((name.clone(), value.to_string()))
            })
            .collect()
    }

    /// `base_url` with the fields filled in. Fails when a stored value is missing or unsafe.
    pub fn base(&self, fields: &BTreeMap<String, String>) -> Result<String, String> {
        let mut url = self.base_url.trim_end_matches('/').to_string();
        for (name, value) in self.check_fields(fields)? {
            url = url.replace(&format!("{{{name}}}"), &value);
        }
        Ok(url)
    }

    /// Where the model list is read from.
    pub fn models_url(&self, fields: &BTreeMap<String, String>) -> Result<String, String> {
        let mut base = self.base(fields)?;
        let mut path = self.models_path.as_str();
        while let Some(rest) = path.strip_prefix("/..") {
            let cut = base.rfind('/').ok_or("Invalid provider address.")?;
            base.truncate(cut);
            path = rest;
        }
        Ok(format!("{base}{path}"))
    }
}

fn valid_value(value: &str) -> bool {
    (1..=MAX_FIELD).contains(&value.len())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The compiled-in catalog. `builtin_is_well_formed` keeps a bad file from shipping.
pub fn builtin() -> &'static [Provider] {
    static ALL: OnceLock<Vec<Provider>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("catalog.json")).unwrap_or_else(|e| {
            eprintln!("central-hub: the provider catalog can't be read ({e})");
            Vec::new()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_is_well_formed() {
        let all = builtin();
        assert!(!all.is_empty());
        let mut seen = std::collections::HashSet::new();
        for p in all {
            assert!(seen.insert(&p.id), "{} twice", p.id);
            // The id is the first part of a chat's model (`<id>/<model>`) and of a key's name.
            assert!(valid_value(&p.id), "{}", p.id);
            assert!(!p.name.is_empty());
            assert!(p.base_url.starts_with("https://"), "{}", p.id);
            assert!(p.models_path.starts_with('/'), "{}", p.id);
            for f in &p.fields {
                assert!(p.base_url.contains(&format!("{{{f}}}")), "{}", p.id);
            }
            let filled: BTreeMap<String, String> =
                p.fields.iter().map(|f| (f.clone(), "x1".into())).collect();
            let url = p.models_url(&filled).unwrap();
            assert!(!url.contains(['{', ' ']), "{url}");
        }
    }

    #[test]
    fn fields_fill_the_address_and_refuse_anything_unsafe() {
        let p: Provider = serde_json::from_str(
            r#"{"id":"c","name":"C","baseUrl":"https://x.test/accounts/{account_id}/ai/v1",
                "modelsPath":"/../models/search","fields":["account_id"]}"#,
        )
        .unwrap();
        let fields = |v: &str| BTreeMap::from([("account_id".to_string(), v.to_string())]);
        assert_eq!(
            p.base(&fields(" abc-1 ")).unwrap(),
            "https://x.test/accounts/abc-1/ai/v1"
        );
        assert_eq!(
            p.models_url(&fields("abc")).unwrap(),
            "https://x.test/accounts/abc/ai/models/search"
        );
        for bad in ["", "a/b", "a@b", "a?b", "a b", "..", "a#"] {
            assert!(p.base(&fields(bad)).is_err(), "{bad}");
        }
        assert!(p.base(&BTreeMap::new()).is_err());
    }
}
