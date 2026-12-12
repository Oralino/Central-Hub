//! System tray icon and hide-on-close behavior (T-052).
//! Registered in `lib.rs` during app setup and window event handling so clicking `X` can keep
//! background chats and jobs alive in the Windows system tray.

use tauri::{
    App, AppHandle, CloseRequestApi, Manager, Window,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

/// Registers the Central Hub tray icon, tooltip, and Open/Quit menu during app startup.
/// Left-clicking the icon or selecting Open calls `show_main_window`; Quit exits the process.
pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Central Hub", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("Central Hub")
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
/// Called from tray left-click and the tray context menu's "Open Central Hub" item.
pub fn show_main_window(app: &AppHandle) {
    let win = app
        .get_webview_window("main")
        .or_else(|| app.webview_windows().into_values().next());
    if let Some(win) = win {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        crate::memory::set_window_low_memory(&win, false);
    }
}

/// Intercepts window close (`X`) when `close_to_tray` is enabled in `StoreState`.
/// Prevents exit, hides the window to the tray, and drops WebView2's memory target to low.
pub fn on_close_requested(window: &Window, api: &CloseRequestApi) {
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
    if let Some(webview) = window.app_handle().get_webview_window(window.label()) {
        crate::memory::set_window_low_memory(&webview, true);
    }
}
