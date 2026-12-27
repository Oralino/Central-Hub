//! Finds Tailscale and lets it show the phone server on the owner's private network (T-188):
//! `tailscale serve` adds HTTPS and forwards to 127.0.0.1. Only ever `serve`, never `funnel`
//! (which is public), and never over an address the owner already uses for something else.
//! Called by `mod` when the owner turns phone access on or off.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

const QUICK: Duration = Duration::from_secs(8);
/// `serve` waits for the owner when it must be turned on first, so its link is read early.
const SERVE: Duration = Duration::from_secs(15);
/// The HTTPS ports to try, in order; 443 needs no port in the address.
const PORTS: [u16; 3] = [443, 8443, 10000];

/// What the PC's phone settings say about Tailscale.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum State {
    NotInstalled,
    SignedOut,
    Ready { name: String },
}

/// Why sharing failed; `link` is where the owner turns the feature on, when Tailscale names one.
#[derive(Debug, Clone, PartialEq)]
pub struct ServeError {
    pub text: String,
    pub link: Option<String>,
}

fn find() -> Option<PathBuf> {
    let usual = std::env::var_os("ProgramFiles")
        .map(|p| Path::new(&p).join("Tailscale").join("tailscale.exe"));
    usual.filter(|p| p.is_file())
}

/// Runs one Tailscale command without a window and returns its output, stopping it after `limit`.
/// Both streams are read on threads, so what it printed before the limit isn't lost.
fn run(exe: &Path, args: &[&str], limit: Duration) -> Result<(bool, String), String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Couldn't start Tailscale: {e}."))?;
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let streams: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout.take().map(|s| Box::new(s) as _),
        child.stderr.take().map(|s| Box::new(s) as _),
    ];
    for mut stream in streams.into_iter().flatten() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(n @ 1..) = stream.read(&mut chunk) {
                if tx.send(chunk[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    let until = Instant::now() + limit;
    let mut out = Vec::new();
    let done = loop {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(part) => out.extend(part),
            Err(mpsc::RecvTimeoutError::Disconnected) => break true,
            Err(mpsc::RecvTimeoutError::Timeout) => break false,
        }
    };
    if !done {
        let _ = child.kill();
    }
    let ok = child.wait().is_ok_and(|s| s.success()) && done;
    Ok((ok, String::from_utf8_lossy(&out).into_owned()))
}

pub fn state() -> State {
    let Some(exe) = find() else {
        return State::NotInstalled;
    };
    match run(&exe, &["status", "--json"], QUICK) {
        Ok((_, out)) => read_status(&out),
        Err(_) => State::SignedOut,
    }
}

fn read_status(out: &str) -> State {
    let status: Value = serde_json::from_str(out).unwrap_or(Value::Null);
    let name = status["Self"]["DNSName"].as_str().unwrap_or("");
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    if status["BackendState"] == "Running" && name.ends_with(".ts.net") {
        State::Ready { name }
    } else {
        State::SignedOut
    }
}

/// The address of a machine on one of its HTTPS ports, as browsers write it.
pub fn host(name: &str, port: u16) -> String {
    if port == 443 {
        name.into()
    } else {
        format!("{name}:{port}")
    }
}

/// The first port that is free or already forwards to `target`. `serve status --json` lists what is
/// shared under `Web`, keyed `<name>:<port>`, and raw forwards under `TCP`, keyed by the port.
fn pick_port(status: &Value, name: &str, target: &str) -> Option<u16> {
    let web = |port: u16| &status["Web"][format!("{name}:{port}")]["Handlers"];
    let ours = |port: &u16| {
        web(*port)
            .as_object()
            .is_some_and(|h| h.len() == 1 && h.get("/").is_some_and(|x| x["Proxy"] == target))
    };
    let free = |port: &u16| web(*port).is_null() && status["TCP"][port.to_string()].is_null();
    PORTS
        .into_iter()
        .find(ours)
        .or_else(|| PORTS.into_iter().find(free))
}

fn serve_status(exe: &Path) -> Value {
    run(exe, &["serve", "status", "--json"], QUICK)
        .ok()
        .and_then(|(_, out)| serde_json::from_str(&out).ok())
        .unwrap_or(Value::Null)
}

/// Shares 127.0.0.1:`local` and returns the HTTPS port it is on.
pub fn share(name: &str, local: u16) -> Result<u16, ServeError> {
    let plain = |text: String| ServeError { text, link: None };
    let exe = find().ok_or_else(|| plain("Tailscale isn't installed.".into()))?;
    let target = format!("http://127.0.0.1:{local}");
    let port = pick_port(&serve_status(&exe), name, &target).ok_or_else(|| {
        plain("Tailscale already shares other things on every address Central can use.".into())
    })?;
    let https = format!("--https={port}");
    let (ok, out) = run(&exe, &["serve", "--bg", &https, &target], SERVE).map_err(plain)?;
    if ok {
        return Ok(port);
    }
    let link = out
        .split_whitespace()
        .find(|w| w.starts_with("https://login.tailscale.com/"))
        .map(str::to_string);
    let text = match link {
        Some(_) => "Tailscale has to allow sharing on your network first.".into(),
        None => format!("Tailscale couldn't share Central: {}", last_line(&out)),
    };
    Err(ServeError { text, link })
}

fn last_line(out: &str) -> &str {
    out.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("it gave no reason.")
}

/// Stops sharing, only where the address still forwards to Central.
pub fn unshare(name: &str, local: u16) {
    let Some(exe) = find() else { return };
    let target = format!("http://127.0.0.1:{local}");
    let status = serve_status(&exe);
    for port in PORTS {
        let handlers = &status["Web"][format!("{name}:{port}")]["Handlers"];
        if handlers["/"]["Proxy"] == target.as_str() {
            let https = format!("--https={port}");
            let _ = run(&exe, &["serve", &https, "off"], QUICK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_status() {
        let ready = json!({ "BackendState": "Running", "Self": { "DNSName": "PC.tail1.ts.net." } });
        assert_eq!(
            read_status(&ready.to_string()),
            State::Ready {
                name: "pc.tail1.ts.net".into()
            }
        );
        let stopped =
            json!({ "BackendState": "Stopped", "Self": { "DNSName": "pc.tail1.ts.net." } });
        assert_eq!(read_status(&stopped.to_string()), State::SignedOut);
        assert_eq!(read_status("not json"), State::SignedOut);
    }

    #[test]
    fn never_takes_an_address_in_use() {
        let to = |t: &str| json!({ "Handlers": { "/": { "Proxy": t } } });
        let ours = "http://127.0.0.1:4190";
        let none = Value::Null;
        assert_eq!(pick_port(&none, "pc.ts.net", ours), Some(443));
        let other = json!({ "Web": { "pc.ts.net:443": to("http://127.0.0.1:4180") } });
        assert_eq!(pick_port(&other, "pc.ts.net", ours), Some(8443));
        let both = json!({ "Web": { "pc.ts.net:8443": to(ours) } });
        assert_eq!(
            pick_port(&both, "pc.ts.net", ours),
            Some(8443),
            "keeps its address"
        );
        let tcp = json!({ "TCP": { "443": {}, "8443": {}, "10000": {} } });
        assert_eq!(pick_port(&tcp, "pc.ts.net", ours), None);
    }
}
