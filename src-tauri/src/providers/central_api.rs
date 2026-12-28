//! Central API: the FreeLLMAPI the owner runs and connected in Settings (OmniRoute may follow),
//! used by chats, jobs and rosters as one provider (T-205). The router picks the model; Central
//! only passes requests on, with the model name `auto`.
//!
//! The router and its address are kept in `<app data>/central-api.json`, apart from
//! `settings.json` so that saving other settings can't undo a connection. The key is only in
//! Windows Credential Manager (`CentralHub:freellm`, the name it had before).

use std::path::Path;
use std::sync::{RwLock, RwLockReadGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::credentials::{
    CredentialStore, SecretString, WindowsCredentialStore, delete_provider_key_with,
    load_provider_key, provider_key_status, save_provider_key,
};
use super::freellm::{self, FreeLlmStatus};
use crate::store::io::JsonFile;

/// The name the app shows for it everywhere.
pub const LABEL: &str = "Central API";
/// The model name that lets the router choose.
pub const AUTO: &str = "auto";
pub const NOT_CONNECTED: &str = "Not connected. Connect FreeLLMAPI in Settings > Providers.";
/// The provider id, also the key's name; from when only FreeLLMAPI could be connected.
const KEY: &str = "freellm";
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RouterKind {
    FreeLlmApi,
}

impl RouterKind {
    pub fn name(self) -> &'static str {
        match self {
            RouterKind::FreeLlmApi => "FreeLLMAPI",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    pub router: RouterKind,
    pub address: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    connection: Option<Connection>,
}

struct State {
    file: Option<JsonFile>,
    connection: Option<Connection>,
}

static STATE: RwLock<State> = RwLock::new(State {
    file: None,
    connection: None,
});

fn state() -> RwLockReadGuard<'static, State> {
    STATE.read().unwrap_or_else(|e| e.into_inner())
}

/// Reads the connection. Called once when the app starts.
pub fn init(data_dir: &Path) {
    let (file, saved) = JsonFile::open::<Saved>(data_dir.join("central-api.json"));
    let mut state = STATE.write().unwrap_or_else(|e| e.into_inner());
    state.file = Some(file);
    state.connection = saved.connection;
}

pub fn current() -> Option<Connection> {
    state().connection.clone()
}

/// The connected router's address, empty when there is none. For the status probe and the
/// adapters, which turn an empty one into `NOT_CONNECTED`.
pub fn base_url() -> String {
    current().map(|c| c.address).unwrap_or_default()
}

/// Changes the key (`Some(None)` deletes it) and the connection together. The lock is held for
/// both, so `access` never pairs the new key with the old address; when one can't be saved, the other
/// stays as it was.
fn change(
    store: &dyn CredentialStore,
    key: Option<Option<&str>>,
    connection: Option<Connection>,
) -> Result<(), String> {
    let mut state = STATE.write().unwrap_or_else(|e| e.into_inner());
    let put = |key: Option<&str>| match key {
        Some(k) => save_provider_key(store, KEY, k).map(|_| ()),
        None => delete_provider_key_with(store, KEY).map(|_| ()),
    };
    let before = load_provider_key(store, KEY)?;
    if let Some(key) = key {
        put(key)?;
    }
    let saved = state.file.as_ref().map_or(Ok(()), |f| {
        f.save(&Saved {
            connection: connection.clone(),
        })
    });
    if let Err(e) = saved {
        if key.is_some() {
            let _ = put(before.as_ref().map(SecretString::expose));
        }
        return Err(e);
    }
    state.connection = connection;
    Ok(())
}

/// The connected router with its key, read together. Called by `view` and
/// `freellm::harness_a_env_from_store`.
pub fn access(store: &dyn CredentialStore) -> Option<(Connection, Option<SecretString>)> {
    let state = state();
    let connection = state.connection.clone()?;
    Some((connection, load_provider_key(store, KEY).ok().flatten()))
}

/// Why a router can't be used, with its name and what to do.
fn problem(router: RouterKind, status: &FreeLlmStatus) -> Option<String> {
    let name = router.name();
    if status.running && status.error.is_none() {
        return None;
    }
    Some(match status.error.as_deref() {
        Some(freellm::NEEDS_TOKEN) => {
            format!("{name} refused the key. Copy it from {name} again.")
        }
        // It answers, but not as a router does.
        Some(why) if status.running || why.starts_with("HTTP ") => {
            format!("This address answers, but not like {name} ({why}). Check the address.")
        }
        _ => format!("{name} isn't running at this address. Start {name}, then try again."),
    })
}

/// What `connect` will save, after asking the router. A saved key is only used again for the
/// address it was entered for, so it is never sent to another one.
fn check(
    store: &dyn CredentialStore,
    now: Option<&Connection>,
    router: RouterKind,
    address: &str,
    key: Option<&str>,
) -> Result<(Connection, bool), String> {
    if address.trim().is_empty() {
        return Err("Enter FreeLLMAPI's address.".into());
    }
    let address = freellm::normalize_base_url(Some(address));
    super::http::check_address(&address)?;
    let same = now.is_some_and(|c| c.address == address);
    let key = key.map(str::trim).filter(|k| !k.is_empty());
    let token = match key {
        Some(k) => Some(SecretString::new(k)),
        None if same => load_provider_key(store, KEY)?,
        None => None,
    };
    let status = freellm::probe(&address, token.as_ref(), TIMEOUT);
    match problem(router, &status) {
        Some(why) => Err(why),
        None => Ok((Connection { router, address }, same)),
    }
}

fn connect_with(
    store: &dyn CredentialStore,
    router: RouterKind,
    address: &str,
    key: Option<&str>,
) -> Result<(), String> {
    let (connection, same) = check(store, current().as_ref(), router, address, key)?;
    let key = match key.map(str::trim).filter(|k| !k.is_empty()) {
        Some(k) => Some(Some(k)),
        None if same => None,
        None => Some(None),
    };
    change(store, key, Some(connection))
}

/// The Settings section: the connection and whether it works right now.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CentralApiView {
    pub connection: Option<Connection>,
    pub masked_key: Option<String>,
    /// How many models the router lists.
    pub model_count: usize,
    /// Why it can't be used now.
    pub problem: Option<String>,
}

fn view(store: &dyn CredentialStore) -> CentralApiView {
    let Some((connection, key)) = access(store) else {
        return CentralApiView {
            connection: None,
            masked_key: None,
            model_count: 0,
            problem: None,
        };
    };
    let status = freellm::probe(&connection.address, key.as_ref(), TIMEOUT);
    CentralApiView {
        masked_key: provider_key_status(store, KEY).ok().and_then(|k| k.masked),
        model_count: status.models.len(),
        problem: problem(connection.router, &status),
        connection: Some(connection),
    }
}

/// Runs a command's work, which waits for the router, off the UI's threads.
async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|e| format!("Central API didn't answer: {e}"))?
}

/// Tauri command: the Settings section's state.
#[tauri::command]
pub async fn central_api_status() -> Result<CentralApiView, String> {
    crate::guard::answered(blocking(|| Ok(view(&WindowsCredentialStore)))).await
}

/// Tauri command: checks the router and saves it. Nothing changes when the check fails.
#[tauri::command]
pub async fn connect_central_api(
    address: String,
    key: Option<String>,
) -> Result<CentralApiView, String> {
    crate::guard::answered(blocking(move || {
        let router = RouterKind::FreeLlmApi;
        connect_with(&WindowsCredentialStore, router, &address, key.as_deref())?;
        Ok(view(&WindowsCredentialStore))
    }))
    .await
}

/// Tauri command: forgets the router and deletes its key.
#[tauri::command]
pub async fn disconnect_central_api() -> Result<CentralApiView, String> {
    crate::guard::answered(blocking(|| {
        change(&WindowsCredentialStore, Some(None), None)?;
        Ok(view(&WindowsCredentialStore))
    }))
    .await
}

/// Chats started on Central's own router, which was never released (T-193, removed in T-205),
/// go on over the connected one, which has other models. Called where a saved chat is read.
pub fn move_over(source: &mut String, model: &mut String) {
    if source == "router" {
        *source = KEY.into();
        *model = AUTO.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::credentials::MemoryCredentialStore;
    use crate::providers::http::{read_test_http_request, write_test_http_response};
    use std::net::TcpListener;

    /// A router that lists two models to whoever has the key "good-key"; answers `count` times.
    fn router(count: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for _ in 0..count {
                let (mut s, _) = listener.accept().unwrap();
                let request = read_test_http_request(&mut s).to_ascii_lowercase();
                assert!(request.starts_with("get /v1/models "), "{request}");
                let (status, body) = if request.contains("authorization: bearer good-key") {
                    ("200 OK", r#"{"data":[{"id":"auto"},{"id":"m"}]}"#)
                } else {
                    ("401 No", "{}")
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                write_test_http_response(&mut s, reply.as_bytes());
            }
        });
        address
    }

    #[test]
    fn a_router_is_checked_before_anything_is_saved() {
        let store = MemoryCredentialStore::new();
        let address = router(2);
        let ask = |key| check(&store, None, RouterKind::FreeLlmApi, &address, key);
        assert!(
            ask(Some("bad"))
                .unwrap_err()
                .contains("FreeLLMAPI refused the key")
        );
        let (c, same) = ask(Some(" good-key ")).unwrap();
        assert_eq!((c.address.as_str(), same), (address.as_str(), false));

        let gone = check(
            &store,
            None,
            RouterKind::FreeLlmApi,
            "http://127.0.0.1:1",
            None,
        );
        assert!(gone.unwrap_err().contains("FreeLLMAPI isn't running"));
        for bad in ["", "http://192.168.1.5:3001", "ftp://x", "http://a b"] {
            assert!(
                check(&store, None, RouterKind::FreeLlmApi, bad, None).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_saved_key_is_not_sent_to_another_address() {
        let store = MemoryCredentialStore::new();
        save_provider_key(&store, KEY, "good-key").unwrap();
        let (first, second) = (router(1), router(1));
        let now = Connection {
            router: RouterKind::FreeLlmApi,
            address: first.clone(),
        };
        // `/v1` at the end is the same address.
        let again = format!("{first}/v1/");
        assert!(check(&store, Some(&now), RouterKind::FreeLlmApi, &again, None).is_ok());
        let moved = check(&store, Some(&now), RouterKind::FreeLlmApi, &second, None);
        assert!(moved.unwrap_err().contains("refused the key"));
    }

    #[test]
    fn the_file_and_old_chats_keep_their_shape() {
        let saved = r#"{"connection":{"router":"freellmapi","address":"http://127.0.0.1:31415"}}"#;
        let read: Saved = serde_json::from_str(saved).unwrap();
        assert_eq!(serde_json::to_string(&read).unwrap(), saved);
        let moved = |source: &str| {
            let (mut s, mut m) = (source.to_string(), "groq/llama".to_string());
            move_over(&mut s, &mut m);
            format!("{s} {m}")
        };
        assert_eq!(moved("router"), "freellm auto");
        assert_eq!(moved("ollama"), "ollama groq/llama");
    }
}
