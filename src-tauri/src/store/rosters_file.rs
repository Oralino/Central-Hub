//! Reading and writing `rosters.json` without losing what this version can't read (T-202).
//!
//! An older Central met a member on a provider it didn't know (`router`), called the whole file
//! corrupt and set it aside: every roster was gone. Members and rosters that can't be read are
//! now left out of the list, kept as they are and written back with each save. A file set aside
//! by an older version is taken back at the next start. Called by `StoreState`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::io;
use super::model::{AgentSpec, MAX_AGENTS_PER_ROSTER, RosterPreset, validate_roster};

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct RostersFile {
    version: u32,
    presets: Vec<Value>,
}

/// A member this version can't read, with the roster it is in and its place there.
struct UnreadMember {
    roster: String,
    at: usize,
    member: Value,
}

/// The parts of the file this version can't read.
#[derive(Default)]
pub struct Unread {
    members: Vec<UnreadMember>,
    rosters: Vec<Value>,
}

#[derive(Default)]
pub struct Loaded {
    pub presets: Vec<RosterPreset>,
    pub unread: Unread,
}

impl Unread {
    fn is_empty(&self) -> bool {
        self.members.is_empty() && self.rosters.is_empty()
    }

    fn members_of(&self, roster: &str) -> impl Iterator<Item = &UnreadMember> {
        self.members.iter().filter(move |m| m.roster == roster)
    }

    /// Refuses a save that would make the file invalid for the version that can read all of it.
    pub fn check_room(&self, preset: &RosterPreset) -> Result<(), String> {
        if self.rosters.iter().any(|r| r["id"] == preset.id.as_str()) {
            return Err(
                "A roster with this id was made by a newer version of Central. Use another name."
                    .into(),
            );
        }
        let hidden = self.members_of(&preset.id).count();
        if hidden > 0 && preset.agents.len() + hidden > MAX_AGENTS_PER_ROSTER {
            return Err(format!(
                "This roster is full: {hidden} of its {MAX_AGENTS_PER_ROSTER} members were made by a newer version of Central and aren't shown."
            ));
        }
        Ok(())
    }
}

/// Reads the file. A missing one is first looked for among the copies set aside; a corrupt one is
/// set aside. Err when it is there but can't be read or is of a later format: it must not be
/// saved over.
pub fn load(path: &Path, built_in_ids: &HashSet<&str>) -> Result<Loaded, String> {
    // Only when it is surely missing: one that can't be looked at must not be replaced.
    if matches!(path.try_exists(), Ok(false)) {
        restore(path, built_in_ids);
    }
    let mut loaded = Loaded::default();
    let mut later = None;
    let found = io::load_json_or_recover::<Value, _>(path, |file| {
        // Looked at first, as a later format may have any shape.
        later = file["version"].as_u64().filter(|v| *v > VERSION.into());
        if later.is_none() {
            loaded = parse(file, built_in_ids)?;
        }
        Ok(())
    })?;
    if let Some(version) = later {
        return Err(format!(
            "rosters.json is from a newer version of Central (format {version}) and couldn't be read"
        ));
    }
    // A member from the removed own router (`router`, T-205) is written once in its new form, which
    // Central 0.1.15 and older can read too. A failed save only leaves it for the next start.
    if found.as_ref().is_some_and(names_the_removed_router)
        && let Err(e) = persist(path, &loaded.presets, &loaded.unread)
    {
        eprintln!("central-hub: couldn't rewrite rosters.json: {e}");
    }
    if found.is_some() && !loaded.unread.is_empty() {
        eprintln!(
            "central-hub: rosters.json has {} members and {} rosters this version can't read; they are kept",
            loaded.unread.members.len(),
            loaded.unread.rosters.len()
        );
    }
    Ok(loaded)
}

fn names_the_removed_router(file: &Value) -> bool {
    let presets = file["presets"].as_array().into_iter().flatten();
    presets
        .flat_map(|p| p["agents"].as_array().into_iter().flatten())
        .any(|a| a["provider"] == "router")
}

/// Splits the file into what this version can use and what it only keeps. Err for a file that is
/// corrupt: values it does know, but that aren't allowed.
fn parse(file: &Value, built_in_ids: &HashSet<&str>) -> Result<Loaded, String> {
    let file = RostersFile::deserialize(file).map_err(|e| e.to_string())?;
    if file.version != VERSION {
        return Err(format!(
            "Unsupported rosters file version {}.",
            file.version
        ));
    }
    let mut out = Loaded::default();
    let mut seen = HashSet::with_capacity(file.presets.len());
    for value in &file.presets {
        let Some((preset, members)) = readable(value) else {
            out.unread.rosters.push(value.clone());
            continue;
        };
        if preset.built_in || built_in_ids.contains(preset.id.as_str()) {
            return Err(format!(
                "Custom roster '{}' collides with a built-in preset.",
                preset.id
            ));
        }
        let clean = validate_roster(&preset)?;
        if !seen.insert(clean.id.clone()) {
            return Err(format!("Duplicate roster id '{}'.", clean.id));
        }
        out.unread.members.extend(members);
        out.presets.push(clean);
    }
    Ok(out)
}

/// A roster without the members this version can't read, and those members. None when nothing of
/// it can be used.
fn readable(value: &Value) -> Option<(RosterPreset, Vec<UnreadMember>)> {
    if let Ok(preset) = serde_json::from_value::<RosterPreset>(value.clone()) {
        return Some((preset, Vec::new()));
    }
    let roster = value["id"].as_str()?;
    let (mut good, mut unread) = (Vec::new(), Vec::new());
    for (at, member) in value["agents"].as_array()?.iter().enumerate() {
        if serde_json::from_value::<AgentSpec>(member.clone()).is_ok() {
            good.push(member.clone());
        } else {
            unread.push(UnreadMember {
                roster: roster.to_string(),
                at,
                member: member.clone(),
            });
        }
    }
    if good.is_empty() {
        return None;
    }
    let mut rest = value.clone();
    rest["agents"] = Value::Array(good);
    Some((serde_json::from_value(rest).ok()?, unread))
}

/// Writes the rosters with everything this version can't read put back in its place. What belongs
/// to a deleted roster goes with it, and comes back when an Undo saves that roster again.
pub fn persist(path: &Path, presets: &[RosterPreset], unread: &Unread) -> Result<(), String> {
    let failed = |e: serde_json::Error| format!("Couldn't serialize rosters: {e}.");
    let mut out = Vec::with_capacity(presets.len() + unread.rosters.len());
    for preset in presets {
        let mut value = serde_json::to_value(preset).map_err(failed)?;
        if let Some(agents) = value["agents"].as_array_mut() {
            for m in unread.members_of(&preset.id) {
                let mut member = m.member.clone();
                // The owner can't see it, so a new member may have got its id: both stay.
                if let Some(id) = m.member["id"].as_str() {
                    let taken = |id: &str| agents.iter().any(|a| a["id"] == id);
                    let free = (2..).map(|n| format!("{id}-{n}")).find(|id| !taken(id));
                    if let Some(free) = free.filter(|_| taken(id)) {
                        member["id"] = free.into();
                    }
                }
                agents.insert(m.at.min(agents.len()), member);
            }
        }
        out.push(value);
    }
    out.extend(unread.rosters.iter().cloned());
    let file = RostersFile {
        version: VERSION,
        presets: out,
    };
    let bytes = serde_json::to_vec_pretty(&file).map_err(failed)?;
    io::write_atomic_verified(path, &bytes)
}

/// Copies the newest `rosters.json.<ms>.bad` back when this version can read it: then it wasn't
/// corrupt, only newer than the Central that set it aside. An older copy is never taken, as it
/// may hold rosters the owner has since changed. The `.bad` file stays.
fn restore(path: &Path, built_in_ids: &HashSet<&str>) {
    let Some(bytes) = newest_set_aside(path).and_then(|p| std::fs::read(p).ok()) else {
        return;
    };
    let fine = serde_json::from_slice::<Value>(&bytes)
        .is_ok_and(|file| parse(&file, built_in_ids).is_ok());
    if fine {
        match io::write_atomic_verified(path, &bytes) {
            Ok(()) => eprintln!("central-hub: took back the rosters an older version set aside"),
            Err(e) => eprintln!("central-hub: couldn't take back the rosters set aside: {e}"),
        }
    }
}

/// The copy `io::quarantine_corrupt` made last, by the time in its name.
fn newest_set_aside(path: &Path) -> Option<PathBuf> {
    let prefix = format!("{}.", path.file_name()?.to_string_lossy());
    std::fs::read_dir(path.parent()?)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let stamp = name.strip_prefix(&prefix)?.strip_suffix(".bad")?;
            // `<ms>`, or `<ms>-<n>` for a second one in the same millisecond.
            let (ms, n) = stamp.split_once('-').unwrap_or((stamp, "0"));
            Some((ms.parse::<u64>().ok()?, n.parse::<u32>().ok()?, e.path()))
        })
        .max_by_key(|(ms, n, _)| (*ms, *n))
        .map(|(_, _, p)| p)
}
