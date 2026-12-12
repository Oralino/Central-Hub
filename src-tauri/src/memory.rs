//! Lowers WebView2's memory use while the hub window is minimized (T-006). Called from the
//! window-event hook in `lib.rs`. WebView2's "low" memory target trims its processes; minimizing
//! alone gives nothing back (measured: 70 MB private either way), and the hub often sits
//! minimized while jobs run.

use tauri::{Manager, Window, WindowEvent};

/// Sets WebView2's memory usage target to low (when hidden/minimized) or normal (when shown).
/// Called by `on_window_event` on minimize/restore and by `tray` when hiding to or restoring from the tray.
pub fn set_window_low_memory(webview: &tauri::WebviewWindow, low: bool) {
    let _ = webview.with_webview(move |platform| set_low_memory(platform, low));
}

/// On every resize (minimize and restore both arrive as resizes), sets the webview's memory
/// target to low when minimized and back to normal otherwise.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if !matches!(event, WindowEvent::Resized(_)) {
        return;
    }
    let Ok(minimized) = window.is_minimized() else {
        return;
    };
    let Some(webview) = window.app_handle().get_webview_window(window.label()) else {
        return;
    };
    set_window_low_memory(&webview, minimized);
}

#[cfg(windows)]
fn set_low_memory(platform: tauri::webview::PlatformWebview, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19,
    };
    use windows_core::Interface;

    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    // SAFETY: plain COM calls on the controller Tauri hands us, on the thread it calls us on.
    // Each step fails softly: an older WebView2 runtime without ICoreWebView2_19 just keeps
    // its normal memory level.
    unsafe {
        let Ok(core) = platform.controller().CoreWebView2() else {
            return;
        };
        let Ok(core19) = core.cast::<ICoreWebView2_19>() else {
            return;
        };
        let _ = core19.SetMemoryUsageTargetLevel(level);
    }
}

#[cfg(not(windows))]
fn set_low_memory(_platform: tauri::webview::PlatformWebview, _low: bool) {}
