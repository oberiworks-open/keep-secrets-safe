//! `kssui --panel`: a tray icon with a menu, and a small borderless window that
//! the menu shows and hides.
//!
//! On Linux a tray icon can only show a menu: Tauri gets no click events from
//! it, so the menu, not a click, is how the panel is shown.

use crate::PanelMode;
use keepsecretssafe::agent;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, LogicalSize, Manager, Wry};

/// Shows the main window and focuses it.
pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Turns the panel into the ordinary window: a frame, resizable, in the
/// taskbar, and it stays until closed. The tray icon stays, and its menu
/// still shows and hides the window.
pub fn become_window(app: &AppHandle) {
    if let Some(mode) = app.try_state::<PanelMode>() {
        if !mode.is_on() {
            return;
        }
        mode.0.store(false, Ordering::Relaxed);
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_decorations(true);
        let _ = window.set_always_on_top(false);
        let _ = window.set_skip_taskbar(false);
        let _ = window.set_resizable(true);
        let _ = window.set_size(LogicalSize::new(900.0, 620.0));
        let _ = window.center();
    }
}

fn toggle(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
    } else {
        show(app);
    }
}

fn status_line() -> String {
    match agent::remaining() {
        Some(left) => format!("Unlocked, locks in {}", agent::human(left)),
        None => "Locked".to_string(),
    }
}

/// Makes the window a panel and puts its tray icon up. Returns false if there
/// is no tray to be had (no appindicator library, or a desktop without a
/// tray), so the caller shows an ordinary window rather than leave kssui
/// running with nothing to click.
pub fn set_up(app: &tauri::App) -> bool {
    // The tray library can panic, not just fail, when its system library is
    // missing; either way the answer is "no tray".
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tray(app)));
    match built {
        Ok(Ok(())) => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_decorations(false);
                let _ = window.set_always_on_top(true);
                let _ = window.set_skip_taskbar(true);
                let _ = window.set_size(LogicalSize::new(520.0, 560.0));
            }
            true
        }
        Ok(Err(e)) => {
            eprintln!("kssui: no tray icon ({e}); showing the window instead");
            false
        }
        Err(_) => {
            eprintln!(
                "kssui: no tray icon (the tray library is missing); showing the window instead"
            );
            false
        }
    }
}

fn tray(app: &tauri::App) -> tauri::Result<()> {
    let toggle_item =
        MenuItem::with_id(app, "toggle", "Show or hide the panel", true, None::<&str>)?;
    let status = MenuItem::with_id(app, "status", status_line(), false, None::<&str>)?;
    let lock = MenuItem::with_id(app, "lock", "Lock now", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &toggle_item,
            &status,
            &lock,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id("kssui")
        .tooltip("Keep Secrets Safe")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => toggle(app),
            "lock" => {
                let _ = agent::lock();
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;

    // The menu is the only place the state shows, so keep its line current.
    keep_current(status);
    Ok(())
}

fn keep_current(status: MenuItem<Wry>) {
    std::thread::spawn(move || {
        loop {
            let _ = status.set_text(status_line());
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}
