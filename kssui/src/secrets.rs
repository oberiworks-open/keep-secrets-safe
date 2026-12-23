//! What the window can do to the passwords and notes inside one secret.
//!
//! Every function takes the store and an `Opener`, so the tests can use a key
//! of their own while the window uses the unlocked agent. A change reads the
//! secret, edits it through [`kssui_model::secret`], and writes it back with
//! `ops::put`, which is the same atomic write and git commit as any update.
//! A password's value leaves here only when the window asks for that one
//! password; the list the window gets is names.

use keepsecretssafe::crypto::Opener;
use keepsecretssafe::store::Store;
use keepsecretssafe::{git, ops};
use kssui_model::secret::{self, Secret};
use kssui_model::{Changed, PastValue, SecretView};
use std::collections::HashMap;
use std::path::Path;
use zeroize::Zeroizing;

/// How many changes of one secret the history looks back over.
const HISTORY_LIMIT: usize = 20;

/// A change that Undo can take back.
enum Change {
    Updated {
        entry: String,
        old: Zeroizing<String>,
    },
    Deleted {
        index: usize,
        entry: String,
        value: Zeroizing<String>,
    },
}

/// What can be undone while a secret is open. Held in memory only, never
/// written anywhere, and dropped when the secret is closed or the store locks.
#[derive(Default)]
pub struct Undo {
    changes: HashMap<String, Vec<Change>>,
}

impl Undo {
    /// Forgets everything: the store locked.
    pub fn clear(&mut self) {
        self.changes.clear();
    }

    /// Forgets one secret's changes: it was closed.
    pub fn close(&mut self, store: &Store, name: &str) {
        if let Ok(path) = store.existing(Path::new(name)) {
            self.changes.remove(&key(store, &store.name(&path)));
        }
    }

    fn push(&mut self, key: String, change: Change) {
        self.changes.entry(key).or_default().push(change);
    }

    fn label(&self, key: &str) -> Option<String> {
        self.changes.get(key)?.last().map(|c| match c {
            Change::Updated { entry, .. } => format!("update of '{entry}'"),
            Change::Deleted { entry, .. } => format!("delete of '{entry}'"),
        })
    }
}

/// Which secret, in which store: the same name can be in two stores.
fn key(store: &Store, name: &str) -> String {
    format!("{}\n{name}", store.root.display())
}

/// The secret as text, read as passwords and notes, and its name as stored.
fn load(store: &Store, name: &Path, opener: &Opener) -> Result<(String, Secret), String> {
    let path = store.existing(name)?;
    let canonical = store.name(&path);
    let plain = ops::show(store, name, opener)?;
    let text = std::str::from_utf8(&plain)
        .map_err(|_| format!("{canonical}: not text, so it has no passwords or notes here"))?;
    Ok((canonical, secret::parse(text)))
}

fn view(store: &Store, canonical: &str, secret: &Secret, undo: &Undo) -> SecretView {
    SecretView {
        names: secret.names().into_iter().map(str::to_string).collect(),
        undo: undo.label(&key(store, canonical)),
        unsupported: match secret {
            Secret::Unsupported { reason, .. } => Some(reason.clone()),
            _ => None,
        },
        git: git::is_repo(&store.root),
    }
}

/// Writes the secret back, as the store does for any update.
fn save(store: &Store, canonical: &str, secret: &Secret) -> Result<Vec<String>, String> {
    let text = Zeroizing::new(secret::render(secret));
    let (_, lines) = ops::put(store, Path::new(canonical), text.as_bytes(), true)?;
    Ok(lines)
}

/// The passwords' names, and whether anything can be undone. Changes nothing.
pub fn open(
    store: &Store,
    name: &Path,
    opener: &Opener,
    undo: &Undo,
) -> Result<SecretView, String> {
    let (canonical, secret) = load(store, name, opener)?;
    Ok(view(store, &canonical, &secret, undo))
}

/// The notes: all of the text when there is no password block.
pub fn notes(store: &Store, name: &Path, opener: &Opener) -> Result<String, String> {
    let (canonical, secret) = load(store, name, opener)?;
    match &secret {
        Secret::Unsupported { reason, text } => Err(format!(
            "{canonical}: the password block cannot be read ({reason}); edit it with `kss edit`. \
             It starts: {}",
            text.lines().next().unwrap_or("")
        )),
        other => Ok(other.notes().unwrap_or_default().to_string()),
    }
}

/// One password's value.
pub fn entry_value(
    store: &Store,
    name: &Path,
    opener: &Opener,
    entry: &str,
) -> Result<Zeroizing<String>, String> {
    let (canonical, secret) = load(store, name, opener)?;
    secret
        .value(entry)
        .map(|v| Zeroizing::new(v.to_string()))
        .ok_or_else(|| format!("{canonical}: there is no password called '{entry}'"))
}

/// Adds a password.
pub fn add_entry(
    store: &Store,
    name: &Path,
    opener: &Opener,
    undo: &Undo,
    entry: &str,
    value: &str,
) -> Result<Changed, String> {
    let (canonical, secret) = load(store, name, opener)?;
    let secret = secret.add(entry, value)?;
    let notes = save(store, &canonical, &secret)?;
    Ok(Changed {
        view: view(store, &canonical, &secret, undo),
        notes,
    })
}

/// Replaces a password's value. The old value can be undone while the secret
/// stays open.
pub fn set_entry(
    store: &Store,
    name: &Path,
    opener: &Opener,
    undo: &mut Undo,
    entry: &str,
    value: &str,
) -> Result<Changed, String> {
    let (canonical, secret) = load(store, name, opener)?;
    let (secret, old) = secret.set(entry, value)?;
    let notes = save(store, &canonical, &secret)?;
    undo.push(
        key(store, &canonical),
        Change::Updated {
            entry: entry.to_string(),
            old: Zeroizing::new(old),
        },
    );
    Ok(Changed {
        view: view(store, &canonical, &secret, undo),
        notes,
    })
}

/// Deletes a password. It stays in git history where the store has any, and
/// can be undone while the secret stays open.
pub fn delete_entry(
    store: &Store,
    name: &Path,
    opener: &Opener,
    undo: &mut Undo,
    entry: &str,
) -> Result<Changed, String> {
    let (canonical, secret) = load(store, name, opener)?;
    let index = secret.position(entry).unwrap_or(0);
    let (secret, gone) = secret.remove(entry)?;
    let notes = save(store, &canonical, &secret)?;
    undo.push(
        key(store, &canonical),
        Change::Deleted {
            index,
            entry: gone.name,
            value: Zeroizing::new(gone.value),
        },
    );
    Ok(Changed {
        view: view(store, &canonical, &secret, undo),
        notes,
    })
}

/// Takes back the latest update or delete.
pub fn undo_last(
    store: &Store,
    name: &Path,
    opener: &Opener,
    undo: &mut Undo,
) -> Result<Changed, String> {
    let (canonical, secret) = load(store, name, opener)?;
    let key = key(store, &canonical);
    let change = undo
        .changes
        .get_mut(&key)
        .and_then(Vec::pop)
        .ok_or_else(|| "there is nothing to undo".to_string())?;
    let secret = match change {
        Change::Updated { entry, old } => secret.set(&entry, &old)?.0,
        Change::Deleted {
            index,
            entry,
            value,
        } => secret.insert(index, &entry, &value)?,
    };
    let notes = save(store, &canonical, &secret)?;
    Ok(Changed {
        view: view(store, &canonical, &secret, undo),
        notes,
    })
}

/// Replaces the notes. The passwords are kept exactly as they are.
pub fn update_notes(
    store: &Store,
    name: &Path,
    opener: &Opener,
    undo: &Undo,
    text: &str,
) -> Result<Changed, String> {
    let (canonical, secret) = load(store, name, opener)?;
    let secret = secret.with_notes(text)?;
    let notes = save(store, &canonical, &secret)?;
    Ok(Changed {
        view: view(store, &canonical, &secret, undo),
        notes,
    })
}

/// The decrypted versions of a secret, newest first, for the history.
fn versions(store: &Store, name: &Path, opener: &Opener) -> Result<Vec<(String, Secret)>, String> {
    let path = store.existing(name)?;
    let relative = path
        .strip_prefix(&store.root)
        .map_err(|_| "not in the store".to_string())?;
    let mut found = Vec::new();
    for revision in git::history(&store.root, relative, HISTORY_LIMIT)? {
        let Ok(bytes) = git::blob(&store.root, &revision.commit, &revision.path) else {
            continue; // the commit that deleted it
        };
        let Ok(plain) = opener.decrypt(&bytes) else {
            continue; // made with another key
        };
        let Ok(text) = std::str::from_utf8(&plain) else {
            continue;
        };
        found.push((revision.date, secret::parse(text)));
    }
    Ok(found)
}

/// The values a password had before, newest first, each with when it was saved.
/// Empty when the store has no git history.
pub fn entry_history(
    store: &Store,
    name: &Path,
    opener: &Opener,
    entry: &str,
) -> Result<Vec<PastValue>, String> {
    let (_, now) = load(store, name, opener)?;
    let mut last = now.value(entry).map(str::to_string);
    let mut out = Vec::new();
    for (date, version) in versions(store, name, opener)? {
        if let Some(value) = version.value(entry)
            && last.as_deref() != Some(value)
        {
            last = Some(value.to_string());
            out.push(PastValue {
                date,
                value: value.to_string(),
            });
        }
    }
    Ok(out)
}

/// The names of passwords that earlier versions had and this one does not.
pub fn removed_names(store: &Store, name: &Path, opener: &Opener) -> Result<Vec<String>, String> {
    let (_, now) = load(store, name, opener)?;
    let current = now.names();
    let mut out: Vec<String> = Vec::new();
    for (_, version) in versions(store, name, opener)? {
        for old in version.names() {
            if !current.contains(&old) && !out.iter().any(|o| o == old) {
                out.push(old.to_string());
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use keepsecretssafe::SecretString;
    use keepsecretssafe::crypto::{RECIPIENT_FILE, new_key, open_key, parse_key};

    struct Fixture {
        dir: tempfile::TempDir,
        store: Store,
        opener: Opener,
    }

    fn fixture(with_git: bool) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let pass = || SecretString::from("correct horse".to_string());
        let (file, public) = new_key(pass()).unwrap();
        std::fs::create_dir_all(dir.path().join(".kss")).unwrap();
        std::fs::write(dir.path().join(RECIPIENT_FILE), public).unwrap();
        let opener = Opener::Local(parse_key(&open_key(&file, pass()).unwrap()).unwrap());
        if with_git {
            for args in [
                &["init", "-q"][..],
                &["config", "user.name", "test"],
                &["config", "user.email", "test@example.com"],
                &["config", "commit.gpgsign", "false"],
            ] {
                let status = std::process::Command::new("git")
                    .arg("-C")
                    .arg(dir.path())
                    .args(args)
                    .status()
                    .unwrap();
                assert!(status.success());
            }
        }
        let store = Store::open(dir.path()).unwrap();
        Fixture { dir, store, opener }
    }

    impl Fixture {
        fn put(&self, name: &str, text: &str) {
            ops::put(&self.store, Path::new(name), text.as_bytes(), true).unwrap();
        }

        fn text(&self, name: &str) -> String {
            let plain = ops::show(&self.store, Path::new(name), &self.opener).unwrap();
            String::from_utf8(plain.to_vec()).unwrap()
        }

        fn bytes(&self, name: &str) -> Vec<u8> {
            std::fs::read(self.dir.path().join(format!("{name}.age"))).unwrap()
        }
    }

    const OLD_STYLE: &str =
        "title: GitHub\nusername: me\npassword: hunter2\nnotes: keep\r\n  this\n";

    #[test]
    fn an_old_secret_reads_as_notes_with_no_passwords() {
        let f = fixture(false);
        f.put("old", OLD_STYLE);
        let v = open(&f.store, Path::new("old"), &f.opener, &Undo::default()).unwrap();
        assert!(v.names.is_empty() && v.undo.is_none() && v.unsupported.is_none());
        assert_eq!(
            notes(&f.store, Path::new("old"), &f.opener).unwrap(),
            OLD_STYLE
        );
    }

    #[test]
    fn looking_at_a_secret_never_writes_to_it() {
        let f = fixture(false);
        f.put("old", OLD_STYLE);
        f.put(
            "new",
            &secret::render(&secret::parse("n").add("a", "1").unwrap()),
        );
        let before = (f.bytes("old"), f.bytes("new"));
        let p = Path::new("old");
        let undo = Undo::default();
        for name in ["old", "new"] {
            open(&f.store, Path::new(name), &f.opener, &undo).unwrap();
            notes(&f.store, Path::new(name), &f.opener).unwrap();
        }
        let _ = entry_value(&f.store, Path::new("new"), &f.opener, "a").unwrap();
        let _ = entry_history(&f.store, p, &f.opener, "x").unwrap();
        assert_eq!((f.bytes("old"), f.bytes("new")), before);
    }

    #[test]
    fn adding_a_password_keeps_old_notes_to_the_byte() {
        let f = fixture(false);
        f.put("old", OLD_STYLE);
        let changed = add_entry(
            &f.store,
            Path::new("old"),
            &f.opener,
            &Undo::default(),
            "github",
            "s3cret",
        )
        .unwrap();
        assert_eq!(changed.view.names, ["github"]);
        assert_eq!(
            notes(&f.store, Path::new("old"), &f.opener).unwrap(),
            OLD_STYLE
        );
        assert_eq!(
            entry_value(&f.store, Path::new("old"), &f.opener, "github")
                .unwrap()
                .as_str(),
            "s3cret"
        );
        // The file on disk is the documented layout, so kss show and kss edit
        // see exactly what the window made.
        assert_eq!(
            f.text("old"),
            format!("kss-passwords: v1\npassword.github: s3cret\nkss-notes:\n{OLD_STYLE}")
        );
    }

    #[test]
    fn editing_the_notes_never_touches_the_passwords() {
        let f = fixture(false);
        let undo = Undo::default();
        f.put("s", "old notes");
        add_entry(&f.store, Path::new("s"), &f.opener, &undo, "a", "p:1 x").unwrap();
        add_entry(&f.store, Path::new("s"), &f.opener, &undo, "b", "2").unwrap();
        let block = "kss-passwords: v1\npassword.a: p:1 x\npassword.b: 2\nkss-notes:\n";
        update_notes(&f.store, Path::new("s"), &f.opener, &undo, "new\nnotes\n").unwrap();
        assert_eq!(f.text("s"), format!("{block}new\nnotes\n"));
        // Notes that look like the marker do not turn into a second block.
        update_notes(
            &f.store,
            Path::new("s"),
            &f.opener,
            &undo,
            "kss-passwords: v1\nx",
        )
        .unwrap();
        assert_eq!(f.text("s"), format!("{block}kss-passwords: v1\nx"));
    }

    #[test]
    fn update_then_undo_restores_the_value() {
        let f = fixture(false);
        let mut undo = Undo::default();
        f.put("s", "n");
        add_entry(&f.store, Path::new("s"), &f.opener, &undo, "a", "first").unwrap();
        let before = f.text("s");
        let changed = set_entry(
            &f.store,
            Path::new("s"),
            &f.opener,
            &mut undo,
            "a",
            "second",
        )
        .unwrap();
        assert_eq!(changed.view.undo.as_deref(), Some("update of 'a'"));
        assert!(f.text("s").contains("password.a: second"));
        let changed = undo_last(&f.store, Path::new("s"), &f.opener, &mut undo).unwrap();
        assert!(changed.view.undo.is_none());
        assert_eq!(f.text("s"), before);
        assert!(undo_last(&f.store, Path::new("s"), &f.opener, &mut undo).is_err());
    }

    #[test]
    fn delete_then_undo_puts_it_back_where_it_was() {
        let f = fixture(false);
        let mut undo = Undo::default();
        f.put("s", "n");
        for (n, v) in [("a", "1"), ("b", "2"), ("c", "3")] {
            add_entry(&f.store, Path::new("s"), &f.opener, &undo, n, v).unwrap();
        }
        let before = f.text("s");
        let changed = delete_entry(&f.store, Path::new("s"), &f.opener, &mut undo, "b").unwrap();
        assert_eq!(changed.view.names, ["a", "c"]);
        undo_last(&f.store, Path::new("s"), &f.opener, &mut undo).unwrap();
        assert_eq!(f.text("s"), before);
    }

    #[test]
    fn deleting_the_last_password_leaves_plain_notes() {
        let f = fixture(false);
        let mut undo = Undo::default();
        f.put("s", OLD_STYLE);
        add_entry(&f.store, Path::new("s"), &f.opener, &undo, "a", "1").unwrap();
        delete_entry(&f.store, Path::new("s"), &f.opener, &mut undo, "a").unwrap();
        assert_eq!(f.text("s"), OLD_STYLE);
    }

    #[test]
    fn closing_or_locking_forgets_what_could_be_undone() {
        let f = fixture(false);
        let mut undo = Undo::default();
        f.put("s", "n");
        add_entry(&f.store, Path::new("s"), &f.opener, &undo, "a", "1").unwrap();
        set_entry(&f.store, Path::new("s"), &f.opener, &mut undo, "a", "2").unwrap();
        undo.close(&f.store, "s");
        assert!(undo_last(&f.store, Path::new("s"), &f.opener, &mut undo).is_err());
        set_entry(&f.store, Path::new("s"), &f.opener, &mut undo, "a", "3").unwrap();
        undo.clear();
        assert!(undo_last(&f.store, Path::new("s"), &f.opener, &mut undo).is_err());
    }

    #[test]
    fn a_block_that_cannot_be_read_is_left_alone() {
        let f = fixture(false);
        let mut undo = Undo::default();
        let odd = "kss-passwords: v2\npassword.a: b\nkss-notes:\nn";
        f.put("odd", odd);
        let before = f.bytes("odd");
        let v = open(&f.store, Path::new("odd"), &f.opener, &undo).unwrap();
        assert!(v.unsupported.is_some());
        assert!(notes(&f.store, Path::new("odd"), &f.opener).is_err());
        assert!(add_entry(&f.store, Path::new("odd"), &f.opener, &undo, "x", "y").is_err());
        assert!(set_entry(&f.store, Path::new("odd"), &f.opener, &mut undo, "a", "y").is_err());
        assert!(delete_entry(&f.store, Path::new("odd"), &f.opener, &mut undo, "a").is_err());
        assert!(update_notes(&f.store, Path::new("odd"), &f.opener, &undo, "z").is_err());
        assert_eq!(f.bytes("odd"), before);
    }

    #[test]
    fn a_secret_that_is_not_text_is_refused_without_a_change() {
        let f = fixture(false);
        ops::put(&f.store, Path::new("bin"), &[0xff, 0xfe, 0x00], true).unwrap();
        let before = f.bytes("bin");
        assert!(open(&f.store, Path::new("bin"), &f.opener, &Undo::default()).is_err());
        assert!(
            add_entry(
                &f.store,
                Path::new("bin"),
                &f.opener,
                &Undo::default(),
                "a",
                "b"
            )
            .is_err()
        );
        assert_eq!(f.bytes("bin"), before);
    }

    #[test]
    fn git_keeps_old_values_and_removed_passwords() {
        let f = fixture(true);
        let mut undo = Undo::default();
        f.put("s", "notes");
        add_entry(&f.store, Path::new("s"), &f.opener, &undo, "web", "v1").unwrap();
        add_entry(
            &f.store,
            Path::new("s"),
            &f.opener,
            &undo,
            "old",
            "gone-soon",
        )
        .unwrap();
        set_entry(&f.store, Path::new("s"), &f.opener, &mut undo, "web", "v2").unwrap();
        set_entry(&f.store, Path::new("s"), &f.opener, &mut undo, "web", "v3").unwrap();
        let changed = delete_entry(&f.store, Path::new("s"), &f.opener, &mut undo, "old").unwrap();
        assert!(changed.view.git);
        assert!(changed.notes.iter().any(|l| l.contains("committed")));

        let past = entry_history(&f.store, Path::new("s"), &f.opener, "web").unwrap();
        let values: Vec<_> = past.iter().map(|p| p.value.as_str()).collect();
        assert_eq!(values, ["v2", "v1"]);
        assert!(past.iter().all(|p| !p.date.is_empty()));

        assert_eq!(
            removed_names(&f.store, Path::new("s"), &f.opener).unwrap(),
            ["old"]
        );
        let gone = entry_history(&f.store, Path::new("s"), &f.opener, "old").unwrap();
        assert_eq!(gone.first().map(|p| p.value.as_str()), Some("gone-soon"));
    }

    #[test]
    fn without_git_there_is_no_history_and_the_view_says_so() {
        let f = fixture(false);
        let mut undo = Undo::default();
        f.put("s", "n");
        add_entry(&f.store, Path::new("s"), &f.opener, &undo, "a", "1").unwrap();
        let changed = set_entry(&f.store, Path::new("s"), &f.opener, &mut undo, "a", "2").unwrap();
        assert!(!changed.view.git);
        assert!(
            entry_history(&f.store, Path::new("s"), &f.opener, "a")
                .unwrap()
                .is_empty()
        );
        assert!(
            removed_names(&f.store, Path::new("s"), &f.opener)
                .unwrap()
                .is_empty()
        );
    }
}
