//! kssui's backend: a few Tauri commands, each a thin wrapper over the `kss`
//! library. The window is untrusted, so what it sends is a request: names are
//! resolved by the store (which refuses anything outside it), and the key and
//! the passphrase never leave this side except the one passphrase typed in.
//!
//! `kssui` opens as an ordinary window. `kssui --panel` instead starts hidden
//! behind a tray icon and shows a small borderless panel from its menu.

mod commands;
mod generate;
mod panel;
mod secrets;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tauri::Manager;
use tauri_plugin_window_state::StateFlags;

/// Whether `--panel` was given. Managed as state so commands can read it.
pub struct PanelMode(pub std::sync::atomic::AtomicBool);

impl PanelMode {
    pub fn is_on(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// What to print instead of opening a window, if the command line asks for it.
/// Answered before Tauri starts, so it works with no display.
fn early_answer(args: &[String]) -> Option<String> {
    for arg in args {
        match arg.as_str() {
            "--version" | "-V" => return Some(format!("kssui {}", keepsecretssafe::VERSION)),
            "--help" | "-h" => {
                return Some(
                    "kssui: a window for the kss store\n\n\
                     Usage: kssui [--panel]\n\n\
                     \x20 --panel        start hidden behind a tray icon, with a small panel\n\
                     \x20 -V, --version  print the version\n\
                     \x20 -h, --help     print this help"
                        .to_string(),
                );
            }
            _ => {}
        }
    }
    None
}

/// `path` with `dir` added at the end, unless it is there already.
fn path_with(path: Option<OsString>, dir: &Path) -> Option<OsString> {
    let mut dirs: Vec<PathBuf> = path
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if !dirs.iter().any(|d| d == dir) {
        dirs.push(dir.to_path_buf());
    }
    std::env::join_paths(dirs).ok()
}

/// A git-backed store's pre-commit hook runs `kss`, and an app opened from
/// Finder or a launcher may not have it on its `PATH`: add the folder kssui is
/// in, where its own `kss` is.
fn add_own_dir_to_path() {
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    let path = me
        .parent()
        .and_then(|dir| path_with(std::env::var_os("PATH"), dir));
    if let Some(path) = path {
        // SAFETY: called first thing, before any other thread is started.
        unsafe { std::env::set_var("PATH", path) };
    }
}

pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(text) = early_answer(&args) {
        println!("{text}");
        return;
    }
    add_own_dir_to_path();
    let panel = args.iter().any(|a| a == "--panel");
    let mut builder = tauri::Builder::default()
        // A second `kssui` raises the one that is running instead of starting
        // another that would hold the same store open twice.
        // A plain launch while the panel runs turns it into the ordinary
        // window, rather than hand you a borderless panel that hides on click.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == "--panel") {
                panel::become_window(app);
            }
            panel::show(app);
        }));
    // The window comes back at the size and place it was left. Not the panel,
    // which has a size of its own and must not overwrite the window's; and not
    // whether it was visible, which `setup` below decides.
    if !panel {
        builder = builder.plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        );
    }
    builder
        .manage(PanelMode(std::sync::atomic::AtomicBool::new(panel)))
        .manage(commands::UndoState::default())
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::unlock,
            commands::lock,
            commands::stores,
            commands::list,
            commands::read_only,
            commands::show,
            commands::add,
            commands::remove,
            commands::rename,
            commands::generate_password,
            commands::open_secret,
            commands::close_secret,
            commands::secret_notes,
            commands::update_notes,
            commands::entry_value,
            commands::entry_add,
            commands::entry_set,
            commands::entry_delete,
            commands::entry_undo,
            commands::entry_history,
            commands::removed_passwords,
            commands::is_panel,
            commands::hide_panel,
        ])
        .setup(move |app| {
            // The window starts hidden (tauri.conf.json), so a panel never
            // flashes up before it is hidden again.
            if panel && panel::set_up(app) {
                return Ok(());
            }
            if let Some(window) = app.get_webview_window("main") {
                window.show()?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let Some(mode) = window.app_handle().try_state::<PanelMode>() else {
                return;
            };
            if !mode.is_on() {
                return;
            }
            match event {
                // A panel goes away when you click elsewhere, or close it,
                // and keeps running behind its tray icon.
                tauri::WindowEvent::Focused(false) => {
                    let _ = window.hide();
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = window.hide();
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running kssui");
}

#[cfg(test)]
mod tests {
    use super::{early_answer, path_with};
    use std::path::Path;

    #[test]
    fn the_apps_folder_is_added_to_the_path_once() {
        let add = |path: &str| path_with(Some(path.into()), Path::new("/app")).unwrap();
        assert_eq!(add("/usr/bin"), "/usr/bin:/app");
        assert_eq!(add("/app:/usr/bin"), "/app:/usr/bin");
        assert_eq!(path_with(None, Path::new("/app")).unwrap(), "/app");
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn version_flag_prints_the_kss_version() {
        let said = early_answer(&args(&["--version"])).unwrap();
        assert_eq!(said, format!("kssui {}", keepsecretssafe::VERSION));
        assert_eq!(early_answer(&args(&["-V"])).unwrap(), said);
    }

    #[test]
    fn help_flag_mentions_the_panel_option() {
        assert!(
            early_answer(&args(&["--help"]))
                .unwrap()
                .contains("--panel")
        );
    }

    #[test]
    fn no_flag_or_panel_opens_the_window() {
        assert!(early_answer(&args(&[])).is_none());
        assert!(early_answer(&args(&["--panel"])).is_none());
    }
}
