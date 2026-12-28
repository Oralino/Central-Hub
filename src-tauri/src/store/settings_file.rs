//! Reading and writing `settings.json` without losing what this version can't read (T-203).
//!
//! One value an older Central didn't know (a new theme name) got the whole file set aside, and
//! every setting went back to its default, the cost and token limits included. Now the file is
//! recovered key by key: what can't be read keeps its default here, is kept as it is and written
//! back with each save until the owner changes that setting. Called by `StoreState`.

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value};

use super::io;
use super::model::{AppSettings, MAX_CUSTOM_THEMES, validate_settings};
use crate::orchestrator::routing::MAX_RULES;

/// Cost, token, budget and time limits: named in the log when they can't be read.
const LIMITS: [&str; 7] = [
    "costLimitUsd",
    "tokenLimit",
    "workerMaxMinutes",
    "approvalTimeoutMinutes",
    "strataIdleMinutes",
    "subagents.budgetTokens",
    "subagents.maxRunning",
];

/// The limits whose default is "no limit", with their names in Settings: one that can't be read
/// must not turn into none without the owner knowing (`Unread::lost_limits`).
const OPEN_LIMITS: [(&str, &str); 3] = [
    ("costLimitUsd", "cost limit"),
    ("tokenLimit", "token limit"),
    ("workerMaxMinutes", "worker time limit"),
];

/// A value from the file that isn't part of the settings in use.
#[derive(Clone)]
struct Kept {
    path: Vec<String>,
    /// Its place in the list at `path`; None when `path` names the value itself.
    at: Option<usize>,
    value: Value,
}

/// The parts of the file this version can't read or doesn't know.
#[derive(Default)]
pub struct Unread {
    kept: Vec<Kept>,
    /// The file was recovered: copy it aside before the first save replaces it.
    copy_first: bool,
}

impl Unread {
    /// Background files named by kept values, so `StoreState::save_settings` doesn't delete the
    /// picture of a theme this version can't show.
    pub fn background_files(&self) -> HashSet<String> {
        fn walk(value: &Value, out: &mut HashSet<String>) {
            match value {
                Value::String(s) if super::backgrounds::kind_of_background_name(s).is_some() => {
                    out.insert(s.clone());
                }
                Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
                Value::Object(o) => o.values().for_each(|v| walk(v, out)),
                _ => {}
            }
        }
        let mut out = HashSet::new();
        self.kept.iter().for_each(|k| walk(&k.value, &mut out));
        out
    }

    /// The owner's limits that can't be read, so nothing would hold them. Called by
    /// `StoreState::check_limits`; saving a new value for one drops it from here.
    pub fn lost_limits(&self) -> Vec<&'static str> {
        OPEN_LIMITS
            .into_iter()
            .filter(|(key, _)| {
                self.kept
                    .iter()
                    .any(|k| k.path.len() == 1 && k.path[0] == *key)
            })
            .map(|(_, name)| name)
            .collect()
    }

    /// Refuses a save whose lists, with the hidden entries, would be too long: the next start
    /// would hide the owner's own last entries instead. Called by `persist`.
    fn check_room(&self, settings: &AppSettings) -> Result<(), String> {
        for (path, len, max, what) in [
            (
                &["customThemes"][..],
                settings.custom_themes.len(),
                MAX_CUSTOM_THEMES,
                "custom themes",
            ),
            (
                &["routing", "rules"][..],
                settings.routing.rules.len(),
                MAX_RULES,
                "routing rules",
            ),
        ] {
            let hidden = self
                .kept
                .iter()
                .filter(|k| k.at.is_some() && k.path == path)
                .count();
            if hidden > 0 && len + hidden > max {
                return Err(format!(
                    "You can save at most {max} {what}, and {hidden} of them can't be shown by this version of Central."
                ));
            }
        }
        Ok(())
    }
}

/// Reads the file; a missing or corrupt one (not a JSON object; set aside) gives the defaults.
/// Err when it is there but can't be read: it must not be saved over. Nothing is written here.
/// Called by `StoreState::new`.
pub fn load(path: &Path) -> Result<(AppSettings, Unread), String> {
    let found = io::load_json_or_recover(path, |file: &Value| {
        file.is_object()
            .then_some(())
            .ok_or_else(|| "Not an object.".to_string())
    })?;
    let Some(file) = found else {
        return Ok(Default::default());
    };
    let default = serde_json::to_value(AppSettings::default()).map_err(|e| e.to_string())?;
    let mut unread = Unread::default();
    let settings = match readable(&file) {
        Some(settings) => settings,
        None => {
            let (settings, failed) = recover(&default, &file)?;
            log(&default, &failed);
            unread.kept = failed;
            unread.copy_first = true;
            settings
        }
    };
    unknown_keys(&default, &file, &mut Vec::new(), &mut unread.kept);
    Ok((settings, unread))
}

/// Writes the settings with the kept values back in their places. A kept value whose setting the
/// owner has changed is dropped for good. Called by `StoreState::save_settings`.
pub fn persist(path: &Path, settings: &AppSettings, unread: &mut Unread) -> Result<(), String> {
    let serialize_error = |e: serde_json::Error| format!("Couldn't serialize settings: {e}.");
    unread.check_room(settings)?;
    let mut still = Vec::new();
    let bytes = if unread.kept.is_empty() {
        serde_json::to_vec_pretty(settings).map_err(serialize_error)?
    } else {
        let default = serde_json::to_value(AppSettings::default()).map_err(serialize_error)?;
        let current = serde_json::to_value(settings).map_err(serialize_error)?;
        let mut out = current.clone();
        for kept in &unread.kept {
            let done = match kept.at {
                // The owner's value wins once it is no longer the default left in its place.
                None => {
                    lookup(&current, &kept.path) == lookup(&default, &kept.path)
                        && set(&mut out, &kept.path, kept.value.clone())
                }
                Some(at) => insert(&mut out, &kept.path, at, &kept.value),
            };
            if done {
                still.push(kept.clone());
            }
        }
        serde_json::to_vec_pretty(&out).map_err(serialize_error)?
    };
    if unread.copy_first {
        io::copy_aside(path)?;
        unread.copy_first = false;
    }
    io::write_atomic_verified(path, &bytes)?;
    unread.kept = still;
    Ok(())
}

/// The settings in `value`, if this version can use all of it.
fn readable(value: &Value) -> Option<AppSettings> {
    let settings = AppSettings::deserialize(value).ok()?;
    validate_settings(&settings).is_ok().then_some(settings)
}

/// Builds the settings from the defaults, one value of the file at a time, and returns what
/// couldn't be used. Failed values get a second try, as some are only valid with a later one.
/// Called by `load`.
fn recover(default: &Value, file: &Value) -> Result<(AppSettings, Vec<Kept>), String> {
    let mut built = default.clone();
    let mut failed = Vec::new();
    if let (Some(defaults), Some(values)) = (default.as_object(), file.as_object()) {
        merge(&mut built, defaults, values, &mut Vec::new(), &mut failed);
    }
    failed.retain(|kept| !try_put(&mut built, kept));
    let settings = readable(&built).ok_or("settings.json couldn't be recovered")?;
    Ok((settings, failed))
}

/// Puts each value of `values` into `built`, going into objects and lists when the whole value
/// can't be used. Keys are taken in sorted order. Called by `recover`.
fn merge(
    built: &mut Value,
    defaults: &Map<String, Value>,
    values: &Map<String, Value>,
    path: &mut Vec<String>,
    failed: &mut Vec<Kept>,
) {
    let mut keys: Vec<&String> = values.keys().collect();
    keys.sort();
    for key in keys {
        // An unknown key of a struct is `unknown_keys`' business; an empty object is a map.
        if !defaults.is_empty() && !defaults.contains_key(key) {
            continue;
        }
        path.push(key.clone());
        let mut kept = Kept {
            path: path.clone(),
            at: None,
            value: values[key].clone(),
        };
        if !try_put(built, &kept) {
            match (defaults.get(key), &values[key]) {
                (Some(Value::Object(d)), Value::Object(v)) => merge(built, d, v, path, failed),
                (Some(Value::Array(_)), Value::Array(list))
                    if set(built, path, Value::Array(Vec::new())) =>
                {
                    for (at, entry) in list.iter().enumerate() {
                        kept.at = Some(at);
                        kept.value = entry.clone();
                        if !try_put(built, &kept) {
                            failed.push(kept.clone());
                        }
                    }
                }
                _ => failed.push(kept),
            }
        }
        path.pop();
    }
}

/// Puts one value (or list entry) into `built` if the settings stay usable with it.
fn try_put(built: &mut Value, kept: &Kept) -> bool {
    let mut next = built.clone();
    let put = match kept.at {
        None => set(&mut next, &kept.path, kept.value.clone()),
        Some(at) => insert(&mut next, &kept.path, at, &kept.value),
    };
    let ok = put && readable(&next).is_some();
    if ok {
        *built = next;
    }
    ok
}

/// Collects the keys this version has no setting for, which serde skips and a save would drop.
/// Maps (empty by default) are left alone: their keys are data. Called by `load`.
fn unknown_keys(default: &Value, file: &Value, path: &mut Vec<String>, out: &mut Vec<Kept>) {
    let (Some(defaults), Some(values)) = (default.as_object(), file.as_object()) else {
        return;
    };
    if defaults.is_empty() {
        return;
    }
    for (key, value) in values {
        path.push(key.clone());
        match defaults.get(key) {
            Some(default) => unknown_keys(default, value, path, out),
            None => out.push(Kept {
                path: path.clone(),
                at: None,
                value: value.clone(),
            }),
        }
        path.pop();
    }
}

/// Logs the names of the settings that couldn't be read: never values or map keys, which can
/// hold private paths.
fn log(default: &Value, failed: &[Kept]) {
    let mut names: Vec<String> = failed
        .iter()
        .map(|kept| {
            let mut at = default;
            let known = kept.path.iter().map_while(|key| {
                at = at.get(key)?;
                Some(key.as_str())
            });
            known.collect::<Vec<_>>().join(".")
        })
        .collect();
    names.sort();
    names.dedup();
    let limits: Vec<&str> = LIMITS
        .into_iter()
        .filter(|l| {
            names
                .iter()
                .any(|n| l == n || l.starts_with(&format!("{n}.")))
        })
        .collect();
    eprintln!(
        "central-hub: settings.json has values this version can't read; they are kept: {}. Limits now at their default: {}",
        names.join(", "),
        if limits.is_empty() {
            "none".to_string()
        } else {
            limits.join(", ")
        }
    );
}

fn lookup<'a>(value: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(value, |v, key| v.get(key))
}

/// Sets the value at `path`; false when an object on the way is missing.
fn set(root: &mut Value, path: &[String], value: Value) -> bool {
    let Some((last, parents)) = path.split_last() else {
        return false;
    };
    let parent = parents.iter().try_fold(root, |v, key| v.get_mut(key));
    let Some(object) = parent.and_then(Value::as_object_mut) else {
        return false;
    };
    object.insert(last.clone(), value);
    true
}

/// Inserts a list entry at its old place; false when there is no list, or the list already has
/// that entry or one with its id (the owner's wins).
fn insert(root: &mut Value, path: &[String], at: usize, entry: &Value) -> bool {
    let list = path.iter().try_fold(root, |v, key| v.get_mut(key));
    let Some(list) = list.and_then(Value::as_array_mut) else {
        return false;
    };
    let id = &entry["id"];
    let same = |other: &Value| other == entry || (id.is_string() && other["id"] == *id);
    if list.iter().any(same) {
        return false;
    }
    list.insert(at.min(list.len()), entry.clone());
    true
}
