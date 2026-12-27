//! The paired phones and the pairing code (T-188). `phones.json` in the app data folder keeps each
//! phone's name, the SHA-256 of its cookie and its passkey's public key: nothing in it lets anyone
//! in. Used by `server` (requests) and `mod` (the owner's buttons on the PC).

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::passkey::{Passkey, encode, random, sha256};
use super::push::Subscription;
use crate::orchestrator::hub_mcp::constant_time_eq;
use crate::store::io::{load_json_or_recover, write_atomic_verified};

const FILE: &str = "phones.json";
const CODE_LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTVWXYZ23456789";
const CODE_LIFETIME: Duration = Duration::from_secs(600);
const MAX_TRIES: u8 = 5;
const MAX_PHONES: usize = 10;
/// `lastUsedMs` is only for the list on the PC, so it is saved at most this often.
const SAVE_USE_EVERY_MS: u64 = 10 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Phone {
    pub id: String,
    pub name: String,
    token_hash: String,
    pub added_ms: u64,
    pub last_used_ms: u64,
    #[serde(default)]
    pub passkey: Option<Passkey>,
    /// Set while the phone wants notifications.
    #[serde(default)]
    pub push: Option<Subscription>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    #[serde(default)]
    enabled: bool,
    #[serde(default = "yes")]
    confirm: bool,
    #[serde(default)]
    phones: Vec<Phone>,
}

fn yes() -> bool {
    true
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            enabled: false,
            confirm: true,
            phones: Vec::new(),
        }
    }
}

struct Code {
    text: String,
    until: Instant,
    tries: u8,
}

/// The saved phones plus the pairing code that is open now, if any.
pub struct Phones {
    path: PathBuf,
    saved: Saved,
    code: Option<Code>,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Phones {
    pub fn load(data_dir: &std::path::Path) -> Self {
        let path = data_dir.join(FILE);
        // An unreadable file means no phone gets in; saving is refused until a restart.
        let saved = load_json_or_recover(&path, |_: &Saved| Ok(()))
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            path,
            saved,
            code: None,
        }
    }

    /// Saves `next` first and only then uses it, so a failed write never leaves a removed phone
    /// removed on screen but back after a restart.
    fn save(&mut self, next: Saved) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        write_atomic_verified(&self.path, &bytes)?;
        self.saved = next;
        Ok(())
    }

    pub fn enabled(&self) -> bool {
        self.saved.enabled
    }

    pub fn set_enabled(&mut self, on: bool) -> Result<(), String> {
        self.code = None;
        let mut next = self.saved.clone();
        next.enabled = on;
        self.save(next)
    }

    /// Whether risky commands ask for a fingerprint or face.
    pub fn confirm(&self) -> bool {
        self.saved.confirm
    }

    pub fn set_confirm(&mut self, on: bool) -> Result<(), String> {
        let mut next = self.saved.clone();
        next.confirm = on;
        self.save(next)
    }

    pub fn list(&self) -> &[Phone] {
        &self.saved.phones
    }

    pub fn get(&self, id: &str) -> Option<&Phone> {
        self.saved.phones.iter().find(|p| p.id == id)
    }

    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let mut next = self.saved.clone();
        next.phones.retain(|p| p.id != id);
        self.save(next)
    }

    /// Opens a new pairing code; an earlier one stops working.
    pub fn open_code(&mut self) -> Result<String, String> {
        if self.saved.phones.len() >= MAX_PHONES {
            return Err("Ten phones are paired already. Remove one first.".into());
        }
        let mut text = String::new();
        while text.len() < 8 {
            // Values past the last full round are skipped, so every letter is equally likely.
            let byte = random::<1>()?[0] as usize;
            if byte < 256 / CODE_LETTERS.len() * CODE_LETTERS.len() {
                text.push(CODE_LETTERS[byte % CODE_LETTERS.len()] as char);
            }
        }
        self.code = Some(Code {
            text: text.clone(),
            until: Instant::now() + CODE_LIFETIME,
            tries: 0,
        });
        Ok(text)
    }

    pub fn close_code(&mut self) {
        self.code = None;
    }

    /// The open code and how many seconds it still works.
    pub fn code(&self) -> Option<(String, u64)> {
        let code = self.code.as_ref()?;
        let left = code.until.checked_duration_since(Instant::now())?;
        Some((code.text.clone(), left.as_secs()))
    }

    /// Pairs a phone that knows the code and returns the secret for its cookie. The code then stops
    /// working, also after five wrong tries.
    pub fn pair(&mut self, code: &str, name: &str) -> Result<String, String> {
        const NO: &str = "That code doesn't work. Make a new one in Central on the PC.";
        let typed: String = code
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_uppercase();
        let open = self.code.as_mut().ok_or(NO)?;
        if open.until <= Instant::now() {
            self.code = None;
            return Err(NO.into());
        }
        if !constant_time_eq(typed.as_bytes(), open.text.as_bytes()) {
            open.tries += 1;
            if open.tries >= MAX_TRIES {
                self.code = None;
            }
            return Err(NO.into());
        }
        let name: String = name
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect::<String>()
            .trim()
            .to_string();
        let token = encode(&random::<32>()?);
        let mut next = self.saved.clone();
        next.phones.push(Phone {
            id: encode(&random::<9>()?),
            name: if name.is_empty() {
                "Phone".into()
            } else {
                name
            },
            token_hash: encode(&sha256(token.as_bytes())),
            added_ms: now_ms(),
            last_used_ms: now_ms(),
            passkey: None,
            push: None,
        });
        self.save(next)?;
        self.code = None;
        Ok(token)
    }

    /// The phone this cookie belongs to. Notes that it was used.
    pub fn find(&mut self, token: &str) -> Option<Phone> {
        let hash = encode(&sha256(token.as_bytes()));
        let at = self
            .saved
            .phones
            .iter()
            .position(|p| constant_time_eq(p.token_hash.as_bytes(), hash.as_bytes()))?;
        let now = now_ms();
        if now.saturating_sub(self.saved.phones[at].last_used_ms) > SAVE_USE_EVERY_MS {
            let mut next = self.saved.clone();
            next.phones[at].last_used_ms = now;
            let _ = self.save(next);
        }
        Some(self.saved.phones[at].clone())
    }

    pub fn set_push(&mut self, id: &str, push: Option<Subscription>) -> Result<(), String> {
        let mut next = self.saved.clone();
        let phone = next
            .phones
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("This phone was removed.")?;
        phone.push = push;
        self.save(next)
    }

    pub fn set_passkey(&mut self, id: &str, passkey: Passkey) -> Result<(), String> {
        let mut next = self.saved.clone();
        let phone = next
            .phones
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("This phone was removed.")?;
        phone.passkey = Some(passkey);
        self.save(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_pairs_one_phone_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut phones = Phones::load(dir.path());
        assert!(!phones.enabled() && phones.confirm());
        assert!(phones.pair("ABCDEFGH", "x").is_err(), "no code open");

        let code = phones.open_code().unwrap();
        assert_eq!(code.len(), 8);
        let spaced = format!("{} {}", code[..4].to_lowercase(), &code[4..]);
        let token = phones.pair(&spaced, "  My phone\n").unwrap();
        assert!(phones.pair(&code, "again").is_err(), "a code works once");

        let mut phones = Phones::load(dir.path());
        assert_eq!(phones.find(&token).unwrap().name, "My phone");
        assert!(phones.find("wrong").is_none());
        let file = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!file.contains(&token), "the cookie's secret is never saved");

        let id = phones.list()[0].id.clone();
        phones.remove(&id).unwrap();
        assert!(phones.find(&token).is_none());
        assert!(Phones::load(dir.path()).list().is_empty());
    }

    #[test]
    fn five_wrong_tries_cancel_the_code() {
        let dir = tempfile::tempdir().unwrap();
        let mut phones = Phones::load(dir.path());
        let code = phones.open_code().unwrap();
        for _ in 0..MAX_TRIES {
            assert!(phones.pair("22222222", "x").is_err());
        }
        assert!(phones.code().is_none());
        assert!(phones.pair(&code, "x").is_err());
    }

    #[test]
    fn a_broken_file_lets_nobody_in() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "{ not json").unwrap();
        let phones = Phones::load(dir.path());
        assert!(!phones.enabled() && phones.confirm() && phones.list().is_empty());
    }
}
