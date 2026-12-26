//! Memory rules for browser pages (T-079, after T-065): a page nobody is looking at must not
//! keep costing RAM. A hidden page is suspended after 30 seconds (WebView2's `TrySuspend`: its
//! scripts and timers stop and memory is trimmed) and discarded after 10 minutes (the webview is
//! closed; the address is kept and the page loads again when its tab is shown). Never more than
//! three live pages: opening a fourth discards the one hidden longest. A page that is playing
//! audio is never suspended or discarded. The decisions are plain functions so they can be
//! tested; the WebView2 calls are best effort and need no feature the runtime lacks.

use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Webview};

use super::{BrowserState, gate};

/// How long a page stays hidden before it is suspended.
pub const SUSPEND_AFTER: Duration = Duration::from_secs(30);
/// How long a page stays hidden before it is discarded.
pub const DISCARD_AFTER: Duration = Duration::from_secs(10 * 60);
/// Live pages at most; a new one past this discards the longest hidden.
pub const MAX_LIVE: usize = 3;
const SWEEP_EVERY: Duration = Duration::from_secs(15);

/// What the sweep knows about one live page.
#[derive(Clone, Debug)]
pub struct Seen {
    pub id: String,
    /// How long it has been hidden; `None` while it is shown.
    pub hidden_for: Option<Duration>,
    pub suspended: bool,
    pub audible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Suspend(String),
    Discard(String),
}

/// What the sweep should do with these pages.
pub fn plan(pages: &[Seen]) -> Vec<Step> {
    pages
        .iter()
        .filter(|p| !p.audible)
        .filter_map(|p| match p.hidden_for {
            Some(d) if d >= DISCARD_AFTER => Some(Step::Discard(p.id.clone())),
            Some(d) if d >= SUSPEND_AFTER && !p.suspended => Some(Step::Suspend(p.id.clone())),
            _ => None,
        })
        .collect()
}

/// A live page that may be discarded to make room.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: String,
    pub hidden: bool,
    pub audible: bool,
    pub last_shown: Instant,
}

/// The page to discard so a new one fits within `MAX_LIVE`: the one hidden longest, never one
/// that is shown or playing audio. `None` when there is room, or nothing may be discarded.
pub fn victim(live: &[Candidate]) -> Option<String> {
    if live.len() < MAX_LIVE {
        return None;
    }
    live.iter()
        .filter(|c| c.hidden && !c.audible)
        .min_by_key(|c| c.last_shown)
        .map(|c| c.id.clone())
}

#[cfg(windows)]
mod native {
    use std::sync::mpsc;
    use std::time::Duration;
    use tauri::Webview;
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_3, ICoreWebView2_8};
    use webview2_com::TrySuspendCompletedHandler;
    use windows_core::{BOOL, Interface};

    /// Asks WebView2 to suspend the page. It only works while the view is hidden.
    pub fn suspend(wv: &Webview) {
        let _ = wv.with_webview(|platform| {
            // SAFETY: plain COM calls on the controller Tauri hands us, on its thread.
            unsafe {
                let Ok(core) = platform.controller().CoreWebView2() else {
                    return;
                };
                let Ok(core3) = core.cast::<ICoreWebView2_3>() else {
                    return;
                };
                let done = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                let _ = core3.TrySuspend(&done);
            }
        });
    }

    pub fn resume(wv: &Webview) {
        let _ = wv.with_webview(|platform| {
            // SAFETY: as above.
            unsafe {
                let Ok(core) = platform.controller().CoreWebView2() else {
                    return;
                };
                let Ok(core3) = core.cast::<ICoreWebView2_3>() else {
                    return;
                };
                let _ = core3.Resume();
            }
        });
    }

    /// Whether the page is playing audio now; false when the runtime can't say.
    pub fn audible(wv: &Webview) -> bool {
        let (tx, rx) = mpsc::channel();
        let _ = wv.with_webview(move |platform| {
            // SAFETY: as above.
            let playing = unsafe {
                let Ok(core) = platform.controller().CoreWebView2() else {
                    return;
                };
                let Ok(core8) = core.cast::<ICoreWebView2_8>() else {
                    return;
                };
                let mut playing = BOOL(0);
                core8
                    .IsDocumentPlayingAudio(&mut playing)
                    .is_ok()
                    .then(|| playing.as_bool())
            };
            let _ = tx.send(playing.unwrap_or(false));
        });
        rx.recv_timeout(Duration::from_millis(500)).unwrap_or(false)
    }
}

#[cfg(not(windows))]
mod native {
    use tauri::Webview;
    pub fn suspend(_wv: &Webview) {}
    pub fn resume(_wv: &Webview) {}
    pub fn audible(_wv: &Webview) -> bool {
        false
    }
}

pub fn suspend(wv: &Webview) {
    native::suspend(wv);
}

pub fn resume(wv: &Webview) {
    native::resume(wv);
}

pub fn audible(wv: &Webview) -> bool {
    native::audible(wv)
}

/// Starts the sweep: every few seconds, suspends and discards what has been hidden long enough.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(SWEEP_EVERY);
            crate::guard::caught("the browser memory sweep", || {
                tauri::async_runtime::block_on(sweep(&app));
            });
        }
    });
}

async fn sweep(app: &AppHandle) {
    let _turn = gate().lock().await;
    let state = app.state::<BrowserState>();
    let seen: Vec<Seen> = state
        .snapshot()
        .into_iter()
        .map(|(id, label, hidden_for, suspended)| {
            let wv = app.get_webview(&label);
            // Only a page that is about to be acted on is asked whether it plays audio.
            let due = hidden_for.is_some_and(|d| d >= SUSPEND_AFTER);
            let audible = due && wv.as_ref().is_some_and(audible);
            Seen {
                id,
                hidden_for,
                suspended,
                audible,
            }
        })
        .collect();
    for step in plan(&seen) {
        match step {
            Step::Suspend(id) => state.suspend_page(app, &id),
            Step::Discard(id) => state.discard_page(app, &id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(id: &str, hidden_secs: Option<u64>, suspended: bool, audible: bool) -> Seen {
        Seen {
            id: id.into(),
            hidden_for: hidden_secs.map(Duration::from_secs),
            suspended,
            audible,
        }
    }

    #[test]
    fn a_shown_page_is_left_alone() {
        assert!(plan(&[seen("a", None, false, false)]).is_empty());
    }

    #[test]
    fn a_page_hidden_a_while_is_suspended_once() {
        assert!(plan(&[seen("a", Some(10), false, false)]).is_empty());
        assert_eq!(
            plan(&[seen("a", Some(45), false, false)]),
            [Step::Suspend("a".into())]
        );
        assert!(plan(&[seen("a", Some(45), true, false)]).is_empty());
    }

    #[test]
    fn a_page_hidden_long_is_discarded_even_when_suspended() {
        assert_eq!(
            plan(&[seen("a", Some(601), true, false)]),
            [Step::Discard("a".into())]
        );
    }

    #[test]
    fn a_page_playing_audio_is_never_touched() {
        assert!(plan(&[seen("a", Some(9999), false, true)]).is_empty());
    }

    fn cand(id: &str, hidden: bool, audible: bool, age_secs: u64) -> Candidate {
        Candidate {
            id: id.into(),
            hidden,
            audible,
            last_shown: Instant::now() - Duration::from_secs(age_secs),
        }
    }

    #[test]
    fn there_is_room_for_three_pages() {
        let live = [cand("a", true, false, 5), cand("b", true, false, 9)];
        assert_eq!(victim(&live), None);
    }

    #[test]
    fn the_fourth_page_discards_the_one_hidden_longest() {
        let live = [
            cand("new", false, false, 0),
            cand("old", true, false, 900),
            cand("mid", true, false, 60),
        ];
        assert_eq!(victim(&live).as_deref(), Some("old"));
    }

    #[test]
    fn a_shown_or_audible_page_is_never_the_victim() {
        let live = [
            cand("shown", false, false, 900),
            cand("loud", true, true, 800),
            cand("quiet", true, false, 10),
        ];
        assert_eq!(victim(&live).as_deref(), Some("quiet"));
        let none = [
            cand("shown", false, false, 900),
            cand("loud", true, true, 800),
            cand("loud2", true, true, 700),
        ];
        assert_eq!(victim(&none), None);
    }
}
