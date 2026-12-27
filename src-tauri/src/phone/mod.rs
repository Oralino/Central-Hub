//! Central on the owner's phone (T-187, T-188): turns the phone server on and off, shares it on
//! the private Tailscale network, and holds the owner's commands for pairing and removing phones.
//! `server` answers the phones, `policy` says what they may do, `pairing` keeps them, `passkey`
//! checks fingerprints, `tailscale` does the sharing. Off until the owner turns it on.

pub mod pairing;
pub mod passkey;
pub mod policy;
pub mod server;
pub mod tailscale;

use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponse, InvokeResponseBody};
use tauri::webview::InvokeRequest;
use tauri::{AppHandle, Emitter, EventId, Listener, Manager, State};

use pairing::Phones;
use server::{Core, Shared};

/// Fixed, so the address Tailscale forwards to stays the same after a restart.
const PORT: u16 = 4190;
const CHANGED: &str = "phone-changed";
/// Longer than any command that answers; work that takes longer reports through events.
const COMMAND_LIMIT: Duration = Duration::from_secs(180);

struct Running {
    shared: Arc<Shared>,
    listeners: Vec<EventId>,
    address: String,
}

#[derive(Default)]
struct Access {
    running: Option<Running>,
    problem: Option<Problem>,
}

/// Why phone access isn't working; `link` is a page where the owner can fix it.
#[derive(Debug, Clone, Serialize)]
pub struct Problem {
    text: String,
    link: Option<String>,
}

/// Managed state. `switch` lets one on or off run at a time; `access` is only held briefly, so
/// the status can be read while Tailscale is still answering.
pub struct PhoneState {
    phones: Arc<Mutex<Phones>>,
    access: Mutex<Access>,
    switch: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl PhoneState {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            phones: Arc::new(Mutex::new(Phones::load(data_dir))),
            access: Mutex::default(),
            switch: Mutex::default(),
        }
    }
}

/// The running app behind the server: commands go through the main webview's own handler, so a
/// phone reaches exactly the commands the window has, after `policy` let them pass.
struct App(AppHandle);

impl Core for App {
    fn invoke(&self, cmd: &str, args: Value) -> Result<String, Value> {
        let fail = |text: &str| Value::String(text.into());
        let webview = self
            .0
            .get_webview("main")
            .ok_or_else(|| fail("Central's window isn't open."))?;
        let url = webview.url().map_err(|e| fail(&e.to_string()))?;
        let (tx, rx) = mpsc::channel();
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url,
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: self.0.invoke_key().to_string(),
        };
        webview.on_message(
            request,
            Box::new(move |_, _, response, _, _| {
                let _ = tx.send(response);
            }),
        );
        match rx.recv_timeout(COMMAND_LIMIT) {
            Ok(InvokeResponse::Ok(InvokeResponseBody::Json(text))) => Ok(text),
            Ok(InvokeResponse::Ok(InvokeResponseBody::Raw(_))) => {
                Err(fail("Phones can't receive this kind of answer yet."))
            }
            Ok(InvokeResponse::Err(e)) => Err(e.0),
            Err(_) => Err(fail("Central took too long to answer.")),
        }
    }

    fn asset(&self, path: &str) -> Option<(Vec<u8>, String)> {
        let asset = self.0.asset_resolver().get(path.to_string())?;
        // The resolver guesses the type from the content; the manifest must be named right.
        let kind = if path.ends_with(".webmanifest") {
            "application/manifest+json".into()
        } else {
            asset.mime_type
        };
        Some((asset.bytes, kind))
    }

    fn changed(&self) {
        let _ = self.0.emit(CHANGED, ());
    }
}

/// Starts phone access at launch when the owner had it on. Called from `lib.rs`.
pub fn resume(app: &AppHandle) {
    let state = app.state::<PhoneState>();
    if lock(&state.phones).enabled() {
        let app = app.clone();
        std::thread::spawn(move || turn_on(&app));
    }
}

/// Starts the server and shares it, and keeps why it failed for the status.
fn turn_on(app: &AppHandle) {
    let state = app.state::<PhoneState>();
    let _one = lock(&state.switch);
    if !lock(&state.phones).enabled() || lock(&state.access).running.is_some() {
        return;
    }
    let result = start(app, &state);
    {
        let mut access = lock(&state.access);
        match result {
            Ok(running) => {
                access.running = Some(running);
                access.problem = None;
            }
            Err(problem) => access.problem = Some(problem),
        }
    }
    let _ = app.emit(CHANGED, ());
}

fn start(app: &AppHandle, state: &PhoneState) -> Result<Running, Problem> {
    let plain = |text: String| Problem { text, link: None };
    let tailscale::State::Ready { name } = tailscale::state() else {
        return Err(plain(
            "Tailscale isn't connected on this PC. Open it and sign in.".into(),
        ));
    };
    // Bound before it is shared, so Tailscale never points at another program's port.
    let listener = TcpListener::bind(("127.0.0.1", PORT)).map_err(|_| {
        plain(format!(
            "Port {PORT} is in use, probably by another Central. Close that one and try again."
        ))
    })?;
    let https = tailscale::share(&name, PORT).map_err(|e| Problem {
        text: e.text,
        link: e.link,
    })?;
    let host = tailscale::host(&name, https);
    let shared = Shared::new(
        Arc::clone(&state.phones),
        vec![host.clone(), format!("localhost:{PORT}")],
        Arc::new(App(app.clone())),
    )
    .map_err(plain)?;
    let shared = Arc::new(shared);
    let listeners = policy::EVENTS
        .iter()
        .map(|name| {
            let shared = Arc::clone(&shared);
            app.listen_any(*name, move |event| shared.publish(name, event.payload()))
        })
        .collect();
    let serving = Arc::clone(&shared);
    std::thread::spawn(move || server::serve(&listener, &serving));
    Ok(Running {
        shared,
        listeners,
        address: format!("https://{host}"),
    })
}

/// Stops the server and every open connection, and stops sharing the address. Quitting Central skips
/// this: the address stays with Tailscale, so the phone finds Central again at the next start.
fn turn_off(app: &AppHandle) {
    let state = app.state::<PhoneState>();
    let _one = lock(&state.switch);
    let running = {
        let mut access = lock(&state.access);
        access.problem = None;
        access.running.take()
    };
    if let Some(r) = running {
        for id in r.listeners {
            app.unlisten(id);
        }
        r.shared.stop(PORT);
        if let tailscale::State::Ready { name } = tailscale::state() {
            tailscale::unshare(&name, PORT);
        }
    }
    let _ = app.emit(CHANGED, ());
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneRow {
    id: String,
    name: String,
    added_ms: u64,
    last_used_ms: u64,
    has_passkey: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    code: String,
    /// What the QR code holds.
    link: String,
    seconds_left: u64,
}

/// Everything Settings shows about phones. Mirrored in the UI's `src/phones/api.ts`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneStatus {
    enabled: bool,
    address: Option<String>,
    problem: Option<Problem>,
    confirm: bool,
    phones: Vec<PhoneRow>,
    pairing: Option<PairingCode>,
}

#[tauri::command]
pub fn phone_status(state: State<'_, PhoneState>) -> PhoneStatus {
    let (address, problem) = {
        let access = lock(&state.access);
        (
            access.running.as_ref().map(|r| r.address.clone()),
            access.problem.clone(),
        )
    };
    let phones = lock(&state.phones);
    let pairing = address.as_ref().and_then(|a| {
        let (code, seconds_left) = phones.code()?;
        Some(PairingCode {
            link: format!("{a}/#pair={code}"),
            code,
            seconds_left,
        })
    });
    PhoneStatus {
        enabled: phones.enabled(),
        confirm: phones.confirm(),
        phones: phones
            .list()
            .iter()
            .map(|p| PhoneRow {
                id: p.id.clone(),
                name: p.name.clone(),
                added_ms: p.added_ms,
                last_used_ms: p.last_used_ms,
                has_passkey: p.passkey.is_some(),
            })
            .collect(),
        address,
        problem,
        pairing,
    }
}

/// What Tailscale is doing on this PC, for the steps shown before phone access is on.
#[tauri::command]
pub async fn phone_tailscale() -> Result<tailscale::State, String> {
    tauri::async_runtime::spawn_blocking(tailscale::state)
        .await
        .map_err(|e| e.to_string())
}

/// Turns phone access on or off. Saved first, so off stays off even if stopping fails.
#[tauri::command]
pub async fn phone_set_enabled(app: AppHandle, on: bool) -> Result<(), String> {
    lock(&app.state::<PhoneState>().phones).set_enabled(on)?;
    tauri::async_runtime::spawn_blocking(move || {
        if on {
            turn_on(&app);
        } else {
            turn_off(&app);
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Opens a pairing code for ten minutes. The code is read from `phone_status`.
#[tauri::command]
pub fn phone_start_pairing(app: AppHandle, state: State<'_, PhoneState>) -> Result<(), String> {
    if lock(&state.access).running.is_none() {
        return Err("Turn on phone access first.".into());
    }
    lock(&state.phones).open_code()?;
    let _ = app.emit(CHANGED, ());
    Ok(())
}

#[tauri::command]
pub fn phone_stop_pairing(app: AppHandle, state: State<'_, PhoneState>) {
    lock(&state.phones).close_code();
    let _ = app.emit(CHANGED, ());
}

/// Removes a phone: its cookie stops working and its open connection ends at once.
#[tauri::command]
pub fn phone_remove(
    app: AppHandle,
    state: State<'_, PhoneState>,
    id: String,
) -> Result<(), String> {
    lock(&state.phones).remove(&id)?;
    if let Some(r) = &lock(&state.access).running {
        r.shared.wake();
    }
    let _ = app.emit(CHANGED, ());
    Ok(())
}

/// Whether risky steps on a phone ask for a fingerprint or face. Only the PC can change this.
#[tauri::command]
pub fn phone_set_confirm(
    app: AppHandle,
    state: State<'_, PhoneState>,
    on: bool,
) -> Result<(), String> {
    lock(&state.phones).set_confirm(on)?;
    let _ = app.emit(CHANGED, ());
    Ok(())
}
