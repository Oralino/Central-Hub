//! System tray icon and hide-on-close behavior (T-052).
//! Registered in `lib.rs` during app setup and window event handling so clicking `X` can keep
//! background chats and jobs alive in the Windows system tray.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{
    App, AppHandle, CloseRequestApi, Manager, Window,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

/// Bypass flag set while the auto-updater is installing a new version (T-054),
/// so `close_to_tray` never blocks Windows NSIS from closing `central-hub.exe`.
static ALLOW_EXIT_FOR_UPDATE: AtomicBool = AtomicBool::new(false);

/// Enables or clears the close-to-tray bypass used during an auto-update install.
/// Called by `updater::install_update` right before launching the Windows NSIS installer.
pub fn set_allow_exit_for_update(allow: bool) {
    ALLOW_EXIT_FOR_UPDATE.store(allow, Ordering::SeqCst);
}

/// Returns whether close-to-tray is currently bypassed for an update install.
#[cfg(test)]
pub(crate) fn is_exit_allowed_for_update() -> bool {
    ALLOW_EXIT_FOR_UPDATE.load(Ordering::SeqCst)
}

/// Registers the Central tray icon, tooltip, and Open/Quit menu during app startup.
/// Left-clicking the icon or selecting Open calls `show_main_window`; Quit exits the process.
pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Central", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("Central")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

/// Restores, shows, and focuses the main hub window and returns WebView2 to normal memory.
/// Called from tray left-click, the tray context menu's "Open Central" item and a clicked
/// notification. Not `get_webview_window`: it finds nothing while the built-in browser has a page
/// open, as the window then holds more than one webview (T-173).
pub fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
    if let Some(webview) = app.get_webview("main") {
        crate::memory::set_window_low_memory(&webview, false);
    }
}

/// Intercepts window close (`X`) when `close_to_tray` is enabled in `StoreState`.
/// Prevents exit, hides the window to the tray, and drops WebView2's memory target to low.
pub fn on_close_requested(window: &Window, api: &CloseRequestApi) {
    if ALLOW_EXIT_FOR_UPDATE.load(Ordering::SeqCst) {
        return;
    }
    let hide = window
        .app_handle()
        .state::<crate::store::StoreState>()
        .get_settings()
        .close_to_tray
        .0;
    if !hide {
        return;
    }
    api.prevent_close();
    let _ = window.hide();
    if let Some(webview) = window.app_handle().get_webview(window.label()) {
        crate::memory::set_window_low_memory(&webview, true);
    }
}
