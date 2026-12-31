//! The commands the window can call. Each returns `Result<_, String>` so a
//! failure reaches the window as plain text.

use crate::PanelMode;
use crate::generate;
use crate::secrets::{self, Undo};
use keepsecretssafe::crypto::Opener;
use keepsecretssafe::store::{Store, default_root};
use keepsecretssafe::{SecretString, agent, claim, ops, stores};
use kssui_model::{
    Changed, GenerateOptions, Generated, KeepFor, PastValue, SecretView, Shown, Status, Stores,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use tauri::State;

/// What can be undone while a secret is open: in memory only, forgotten when
/// the secret is closed or the store locks.
#[derive(Default)]
pub struct UndoState(pub Mutex<Undo>);

/// Takes the undo list for a command that needs the store unlocked. If the
/// agent has locked meanwhile (its timer, the screen lock), the list is wiped
/// here, so a locked store holds no old password in memory.
fn open_state<'a>(undo: &'a State<UndoState>) -> Result<MutexGuard<'a, Undo>, String> {
    let mut guard = undo
        .0
        .lock()
        .map_err(|_| "the undo list is unusable: restart kssui".to_string())?;
    if let Err(e) = unlocked() {
        guard.clear();
        return Err(e);
    }
    Ok(guard)
}

fn current() -> Status {
    let locks_in_secs = agent::remaining().map(|left| left.as_secs());
    let held = agent::public_keys();
    let open = if locks_in_secs.is_some() {
        available()
            .map(|(all, _)| all)
            .unwrap_or_default()
            .into_iter()
            .filter(|c| {
                keepsecretssafe::crypto::recipient(&c.path)
                    .is_ok_and(|r| held.contains(&r.to_string()))
            })
            .map(|c| c.name)
            .collect()
    } else {
        Vec::new()
    };
    Status {
        locks_in_secs,
        open,
    }
}

/// A store the window may open: what it calls it, and where it is.
struct Choice {
    name: String,
    path: PathBuf,
}

/// The default store and the named ones, as `kss store list` has them, and the
/// one `KSS_STORE` names, which may be somewhere else altogether. Also which
/// of them that is.
fn choices(
    default: &Path,
    named: &Path,
    set: Option<OsString>,
) -> Result<(Vec<Choice>, Option<String>), String> {
    let mut all: Vec<Choice> = stores::list(default, named)?
        .into_iter()
        .map(|info| Choice {
            name: info.name,
            path: info.path,
        })
        .collect();
    let mut from_env = None;
    if let Some(set) = set {
        let text = set.to_string_lossy().into_owned();
        let path = store_root(Some(set))?;
        let name = match all.iter().find(|c| c.path == path) {
            Some(listed) => listed.name.clone(),
            None => {
                // Never two with one name: the path tells them apart.
                let name = if all.iter().any(|c| c.name == text) {
                    path.display().to_string()
                } else {
                    text
                };
                all.push(Choice {
                    name: name.clone(),
                    path,
                });
                name
            }
        };
        from_env = Some(name);
    }
    // A default store that was never made is not worth offering beside others.
    if all.len() > 1 && !default.is_dir() && from_env.as_deref() != Some(stores::DEFAULT) {
        all.retain(|c| c.path != default);
    }
    Ok((all, from_env))
}

fn available() -> Result<(Vec<Choice>, Option<String>), String> {
    choices(
        &default_root(None)?,
        &stores::stores_dir()?,
        std::env::var_os("KSS_STORE"),
    )
}

/// The store the window calls `name`. Only one of those offered: the window
/// cannot send a path of its own.
fn store(name: &str) -> Result<Store, String> {
    let (all, _) = available()?;
    let choice = all
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("no store called '{name}'"))?;
    Store::open(&choice.path)
}

/// The stores to choose from. Their names are no secret, so this works while
/// locked.
#[tauri::command]
pub fn stores() -> Result<Stores, String> {
    let (all, from_env) = available()?;
    Ok(Stores {
        names: all.into_iter().map(|c| c.name).collect(),
        from_env,
    })
}

/// Where that store is, given what `KSS_STORE` holds: a store name or a full
/// path. Set but empty is an error, as it is to `kss`, rather than a quiet
/// move to the default store.
fn store_root(set: Option<OsString>) -> Result<PathBuf, String> {
    if set.as_ref().is_some_and(|s| s.is_empty()) {
        return Err(
            "KSS_STORE is empty: unset it, or give a store name or a full path".to_string(),
        );
    }
    default_root(set.as_deref().map(Path::new))
}

#[tauri::command]
pub fn status() -> Status {
    current()
}

/// Opens the chosen store's key with `passphrase` and starts the agent, the same one
/// `kss unlock` starts, so the command line is unlocked too.
#[tauri::command(async)]
pub fn unlock(store: String, passphrase: String, keep: KeepFor) -> Result<Status, String> {
    let store = self::store(&store)?;
    agent::unlock_with(&store.root, SecretString::from(passphrase), keep.timeout())?;
    Ok(current())
}

#[tauri::command(async)]
pub fn lock(undo: State<UndoState>) -> Result<Status, String> {
    if let Ok(mut guard) = undo.0.lock() {
        guard.clear();
    }
    agent::lock()?;
    Ok(current())
}

/// Why the store cannot be changed here, if another machine has it unlocked.
/// Off the main thread: it asks the store's remote.
#[tauri::command(async)]
pub fn read_only(store: String) -> Result<Option<String>, String> {
    Ok(claim::status_line(&self::store(&store)?.root))
}

#[tauri::command]
pub fn list(store: String) -> Result<Vec<String>, String> {
    ops::list(&self::store(&store)?)
}

/// Every command that reads or changes a secret needs the store unlocked, so
/// a locked window can do nothing but ask for the passphrase.
fn unlocked() -> Result<(), String> {
    if agent::is_running() {
        Ok(())
    } else {
        Err("the store is locked".to_string())
    }
}

/// A secret's name as the store wants it: not empty, no stray spaces.
fn clean(name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("give the secret a name".to_string());
    }
    Ok(PathBuf::from(name))
}

/// A secret's contents. The window never asks for a passphrase on a terminal
/// it does not have.
#[tauri::command]
pub fn show(store: String, name: String) -> Result<Shown, String> {
    unlocked()?;
    let plain = ops::show(&self::store(&store)?, Path::new(&name), &Opener::Agent)?;
    Ok(Shown::from_bytes(&plain))
}

/// A new secret. A name already in the store is an error, not a replacement.
#[tauri::command(async)]
pub fn add(store: String, name: String, text: String) -> Result<Vec<String>, String> {
    unlocked()?;
    let (_, lines) = ops::put(
        &self::store(&store)?,
        &clean(&name)?,
        text.as_bytes(),
        false,
    )?;
    Ok(lines)
}

/// Deletes a secret. The window asks "are you sure?" before it calls this.
#[tauri::command(async)]
pub fn remove(store: String, name: String) -> Result<Vec<String>, String> {
    unlocked()?;
    ops::delete(&self::store(&store)?, &clean(&name)?)
}

#[tauri::command(async)]
pub fn rename(store: String, from: String, to: String) -> Result<Vec<String>, String> {
    unlocked()?;
    ops::rename(&self::store(&store)?, &clean(&from)?, &clean(&to)?)
}

/// A password from the options. It needs no store and no unlock.
#[tauri::command]
pub fn generate_password(options: GenerateOptions) -> Result<Generated, String> {
    generate::generate(&options)
}

/// A secret's password names (never their values) and what can be undone.
#[tauri::command]
pub fn open_secret(
    store: String,
    name: String,
    undo: State<UndoState>,
) -> Result<SecretView, String> {
    let undo = open_state(&undo)?;
    secrets::open(
        &self::store(&store)?,
        Path::new(&name),
        &Opener::Agent,
        &undo,
    )
}

/// Forgets what could be undone for a secret that is no longer open.
#[tauri::command]
pub fn close_secret(store: String, name: String, undo: State<UndoState>) -> Result<(), String> {
    if let Ok(mut guard) = undo.0.lock() {
        guard.close(&self::store(&store)?, &name);
    }
    Ok(())
}

/// The notes: what is left once the passwords are set aside.
#[tauri::command]
pub fn secret_notes(store: String, name: String) -> Result<String, String> {
    unlocked()?;
    secrets::notes(&self::store(&store)?, Path::new(&name), &Opener::Agent)
}

/// New notes. The passwords are kept exactly as they are.
#[tauri::command(async)]
pub fn update_notes(
    store: String,
    name: String,
    text: String,
    undo: State<UndoState>,
) -> Result<Changed, String> {
    let undo = open_state(&undo)?;
    secrets::update_notes(
        &self::store(&store)?,
        Path::new(&name),
        &Opener::Agent,
        &undo,
        &text,
    )
}

/// One password's value, for Show.
#[tauri::command]
pub fn entry_value(store: String, name: String, entry: String) -> Result<String, String> {
    unlocked()?;
    let value = secrets::entry_value(
        &self::store(&store)?,
        Path::new(&name),
        &Opener::Agent,
        &entry,
    )?;
    Ok(value.to_string())
}

#[tauri::command(async)]
pub fn entry_add(
    store: String,
    name: String,
    entry: String,
    value: String,
    undo: State<UndoState>,
) -> Result<Changed, String> {
    let undo = open_state(&undo)?;
    secrets::add_entry(
        &self::store(&store)?,
        Path::new(&name),
        &Opener::Agent,
        &undo,
        &entry,
        &value,
    )
}

/// A new value for a password. The window asks "are you sure?" first.
#[tauri::command(async)]
pub fn entry_set(
    store: String,
    name: String,
    entry: String,
    value: String,
    undo: State<UndoState>,
) -> Result<Changed, String> {
    let mut undo = open_state(&undo)?;
    secrets::set_entry(
        &self::store(&store)?,
        Path::new(&name),
        &Opener::Agent,
        &mut undo,
        &entry,
        &value,
    )
}

/// Deletes a password. The window asks "are you sure?" first.
#[tauri::command(async)]
pub fn entry_delete(
    store: String,
    name: String,
    entry: String,
    undo: State<UndoState>,
) -> Result<Changed, String> {
    let mut undo = open_state(&undo)?;
    secrets::delete_entry(
        &self::store(&store)?,
        Path::new(&name),
        &Opener::Agent,
        &mut undo,
        &entry,
    )
}

/// Takes back the latest update or delete made while the secret was open.
#[tauri::command(async)]
pub fn entry_undo(store: String, name: String, undo: State<UndoState>) -> Result<Changed, String> {
    let mut undo = open_state(&undo)?;
    secrets::undo_last(
        &self::store(&store)?,
        Path::new(&name),
        &Opener::Agent,
        &mut undo,
    )
}

/// The values a password had before, from git, newest first.
#[tauri::command]
pub fn entry_history(store: String, name: String, entry: String) -> Result<Vec<PastValue>, String> {
    unlocked()?;
    secrets::entry_history(
        &self::store(&store)?,
        Path::new(&name),
        &Opener::Agent,
        &entry,
    )
}

/// Passwords an earlier version had and this one does not, from git.
#[tauri::command]
pub fn removed_passwords(store: String, name: String) -> Result<Vec<String>, String> {
    unlocked()?;
    secrets::removed_names(&self::store(&store)?, Path::new(&name), &Opener::Agent)
}

/// Whether kssui was started with `--panel`.
#[tauri::command]
pub fn is_panel(mode: State<PanelMode>) -> bool {
    mode.is_on()
}

/// Hides the panel (Esc, in the window). It does not lock: the agent's own
/// timer does that.
#[tauri::command]
pub fn hide_panel(window: tauri::WebviewWindow, mode: State<PanelMode>) {
    if mode.is_on() {
        let _ = window.hide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kss_store_chooses_the_store() {
        let root = |set: &str| store_root(Some(set.into()));
        let default = store_root(None).unwrap();
        assert!(default.ends_with("keepsecretssafe"));
        assert_eq!(
            root("/mnt/usb/secrets").unwrap(),
            Path::new("/mnt/usb/secrets")
        );
        assert!(
            root("OberiWorks")
                .unwrap()
                .ends_with("keepsecretssafe-stores/OberiWorks")
        );
        assert!(root("").is_err());
        assert!(root("./here").is_err());
    }

    #[test]
    fn the_stores_offered() {
        use keepsecretssafe::crypto::RECIPIENT_FILE;

        let tmp = tempfile::tempdir().unwrap();
        let (default, named) = (tmp.path().join("default"), tmp.path().join("named"));
        let names = |set: Option<&str>| {
            let (all, from_env) = choices(&default, &named, set.map(OsString::from)).unwrap();
            let all: Vec<String> = all.into_iter().map(|c| c.name).collect();
            (all, from_env)
        };
        // Nothing made yet: the default, so that its error can say how.
        assert_eq!(names(None).0, ["default"]);

        let marker = named.join("Work").join(RECIPIENT_FILE);
        std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
        std::fs::write(marker, "").unwrap();
        assert_eq!(names(None).0, ["Work"]);
        std::fs::create_dir_all(&default).unwrap();
        assert_eq!(names(None).0, ["default", "Work"]);

        // KSS_STORE naming a listed store adds nothing; another path does.
        let work = named.join("Work").display().to_string();
        assert_eq!(names(Some(&work)).1.as_deref(), Some("Work"));
        let (all, from_env) = names(Some("/mnt/usb/secrets"));
        assert_eq!(all, ["default", "Work", "/mnt/usb/secrets"]);
        assert_eq!(from_env.as_deref(), Some("/mnt/usb/secrets"));
        assert!(choices(&default, &named, Some("".into())).is_err());
    }

    #[test]
    fn each_keep_for_choice_is_a_time_kss_accepts() {
        for timeout in KeepFor::ALL.into_iter().filter_map(KeepFor::timeout) {
            agent::parse_duration(timeout).unwrap();
        }
    }

    #[test]
    fn a_secret_needs_a_name() {
        assert!(clean("").is_err());
        assert!(clean("   ").is_err());
        assert_eq!(clean(" notes/a ").unwrap(), PathBuf::from("notes/a"));
    }
}
