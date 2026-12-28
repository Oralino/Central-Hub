//! `<app data>/api-providers.json` (T-193): which providers the owner added, their keys' names
//! and order, the models they switched, and the Auto order. No secrets: keys live in Credential
//! Manager (`key_target`).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::compress::Level;
use super::health::ModelInfo;
use super::quota::OwnLimit;
use super::score::Mode;
use crate::providers::credentials::TARGET_PREFIX;
use crate::store::io::JsonFile;

/// A list no longer than this is on in full.
const ALL_ON: usize = 40;

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// One added provider. `id` is the catalog's; `keys` are in the order they are tried.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub id: String,
    pub enabled: bool,
    pub fields: BTreeMap<String, String>,
    pub keys: Vec<Key>,
    /// Only what the owner switched; `models_on` decides the rest.
    pub models: BTreeMap<String, bool>,
    /// Daily limits the owner set; only Auto heeds them (`quota`).
    pub limits: Vec<OwnLimit>,
}

/// One step of the Auto order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoRow {
    pub entry_id: String,
    pub model: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// Prompt compression: the owner's level, and how much it left out so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Compression {
    pub level: Level,
    pub saved_chars: u64,
    /// What was sent, after compression.
    pub sent_chars: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Data {
    pub entries: Vec<Entry>,
    pub auto: Vec<AutoRow>,
    pub compression: Compression,
    /// How Central API picks its model.
    pub routing: Mode,
}

impl Data {
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn entry_mut(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }
}

/// Where Credential Manager keeps one key (`CentralHub:api:<entry>:<key>`).
pub fn key_target(entry: &str, key: &str) -> String {
    format!("{TARGET_PREFIX}api:{entry}:{key}")
}

/// Whether each model of `list` is on: what the owner switched, else every model of a list of 40
/// or fewer, else the free ones, else (none marked free) all. Never the first few of a list:
/// Google lists its oldest models first, so that left the new ones off.
pub fn models_on(switched: &BTreeMap<String, bool>, list: &[ModelInfo]) -> Vec<bool> {
    let any_free = list.iter().any(|m| m.free);
    list.iter()
        .map(|m| {
            switched
                .get(&m.id)
                .copied()
                .unwrap_or(list.len() <= ALL_ON || !any_free || m.free)
        })
        .collect()
}

/// The file and what it holds. Every change is saved before it counts.
pub struct Store {
    file: JsonFile,
    data: Mutex<Data>,
}

impl Store {
    /// Loads the file; a missing or corrupt one starts empty (see `JsonFile`).
    pub fn load(data_dir: &Path) -> Self {
        let (file, data) = JsonFile::open(data_dir.join("api-providers.json"));
        Self {
            file,
            data: Mutex::new(data),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn read(&self) -> Data {
        self.lock().clone()
    }

    /// Applies `change` to a copy and keeps it only once it is on disk, so a refused change or a
    /// failed save leaves everything as it was. Called by `commands`.
    pub fn update<T>(
        &self,
        change: impl FnOnce(&mut Data) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut data = self.lock();
        let mut next = data.clone();
        let out = change(&mut next)?;
        self.file.save(&next)?;
        *data = next;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: usize, free: bool) -> ModelInfo {
        ModelInfo {
            id: format!("m{id}"),
            context_window: None,
            tools: None,
            free,
        }
    }

    #[test]
    fn a_change_is_saved_and_a_refused_one_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::load(dir.path());
        store
            .update(|d| {
                d.entries.push(Entry {
                    id: "groq".into(),
                    enabled: true,
                    keys: vec![Key {
                        id: "k1".into(),
                        label: "Key 1".into(),
                        enabled: true,
                    }],
                    ..Entry::default()
                });
                d.auto.push(AutoRow {
                    entry_id: "groq".into(),
                    model: "a".into(),
                    enabled: true,
                });
                Ok(())
            })
            .unwrap();
        let refused: Result<(), String> = store.update(|d| {
            d.entries.clear();
            Err("no".into())
        });
        assert!(refused.is_err());
        assert_eq!(Store::load(dir.path()).read(), store.read());
        assert_eq!(store.read().entries.len(), 1);
        let text = std::fs::read_to_string(dir.path().join("api-providers.json")).unwrap();
        assert!(text.contains("\"entryId\""), "{text}");
    }

    #[test]
    fn an_older_or_partial_file_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("api-providers.json"),
            r#"{"entries":[{"id":"groq","enabled":true,"keys":[{"id":"k"}],"later":1}]}"#,
        )
        .unwrap();
        let data = Store::load(dir.path()).read();
        assert!(data.entries[0].keys[0].enabled);
        assert!(data.auto.is_empty());
    }

    #[test]
    fn which_models_are_on_by_default() {
        let none = BTreeMap::new();
        let on = |list: &[ModelInfo]| models_on(&none, list).iter().filter(|b| **b).count();
        let short: Vec<_> = (0..40).map(|i| model(i, false)).collect();
        assert_eq!(on(&short), 40);
        let long: Vec<_> = (0..41).map(|i| model(i, false)).collect();
        assert_eq!(on(&long), 41, "no prices listed: nothing to choose by");
        let priced: Vec<_> = (0..41).map(|i| model(i, i % 20 == 0)).collect();
        assert_eq!(on(&priced), 3);
        let switched = BTreeMap::from([("m0".to_string(), false), ("m40".to_string(), true)]);
        let got = models_on(&switched, &long);
        assert!(!got[0] && got[40]);
        assert!(models_on(&switched, &priced)[40]);
    }
}
