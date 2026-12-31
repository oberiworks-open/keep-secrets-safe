//! What you can do to the secrets in a store, shared by the CLI and `kssui`:
//! list, read, put, delete and rename. Each does the writing and the git
//! auto-commit and returns what happened as lines for the front end to show.
//! Asking "are you sure?" and printing are the front end's job.

use crate::claim;
use crate::crypto::{encrypt, recipient, Opener, Plain};
use crate::git;
use crate::store::{fold_case, read, write_atomic, Store};
use std::path::Path;

/// What happened, one line each, for the front end to show.
pub type Done = Result<Vec<String>, String>;

/// Commits if the store is git-backed, adding git's note to `lines`. A commit
/// that fails is a warning, not an error: the change is already saved.
pub fn committed(store: &Store, paths: &[&Path], message: &str, mut lines: Vec<String>) -> Done {
    match git::commit(&store.root, paths, message) {
        Ok(Some(note)) => {
            lines.push(note);
            lines.extend(claim::after_change(&store.root));
        }
        Ok(None) => {}
        Err(e) => lines.push(format!("warning: saved, but not committed: {e}")),
    }
    Ok(lines)
}

/// Every secret's name, sorted.
pub fn list(store: &Store) -> Result<Vec<String>, String> {
    Ok(store
        .encrypted()?
        .iter()
        .map(|file| store.name(file))
        .collect())
}

/// Decrypts the secret `name` with `opener`.
pub fn show(store: &Store, name: &Path, opener: &Opener) -> Result<Plain, String> {
    let path = store.existing(name)?;
    opener
        .decrypt(&read(&path)?)
        .map_err(|e| format!("{}: cannot decrypt: {e}", store.name(&path)))
}

/// Whether the secret `name` is already in the store.
pub fn exists(store: &Store, name: &Path) -> Result<bool, String> {
    Ok(store.target(name)?.exists())
}

/// Encrypts `plain` as the secret `name`. Without `replace`, a secret of that
/// name is an error. Returns the secret's name as stored and what happened.
pub fn put(
    store: &Store,
    name: &Path,
    plain: &[u8],
    replace: bool,
) -> Result<(String, Vec<String>), String> {
    let warnings = claim::ensure_writable(&store.root)?;
    let dest = store.target(name)?;
    let existed = dest.exists();
    let shown = store.name(&dest);
    if existed && !replace {
        return Err(format!("{shown} is already in the store"));
    }
    write_atomic(&dest, &encrypt(plain, &recipient(&store.root)?)?, 0o644)?;
    let verb = if existed { "update" } else { "add" };
    let lines = committed(
        store,
        &[dest.as_path()],
        &format!("{verb}: {shown}"),
        warnings,
    )?;
    Ok((shown, lines))
}

/// Deletes the secret `name`. The caller has already asked for confirmation.
pub fn delete(store: &Store, name: &Path) -> Done {
    let mut lines = claim::ensure_writable(&store.root)?;
    let path = store.existing(name)?;
    let shown = store.name(&path);
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    committed(store, &[path.as_path()], &format!("delete: {shown}"), {
        lines.push(format!("deleted {shown}"));
        lines
    })
}

/// Renames a secret, or moves a folder of them.
pub fn rename(store: &Store, from: &Path, to: &Path) -> Done {
    let mut lines = claim::ensure_writable(&store.root)?;
    let plan = store.plan_move(from, to)?;
    let count = if plan.is_dir {
        store
            .encrypted()?
            .iter()
            .filter(|p| p.starts_with(&plan.from))
            .count()
    } else {
        1
    };
    store.do_move(&plan)?;
    let (old, new) = (store.name(&plan.from), store.name(&plan.to));
    let what = if plan.is_dir {
        let s = if count == 1 { "" } else { "s" };
        format!("moved {old} -> {new} ({count} file{s})")
    } else {
        format!("renamed {old} -> {new}")
    };
    let message = format!("update: rename {old} to {new}");
    lines.push(what);
    if fold_case(plan.from.as_os_str()) != fold_case(plan.to.as_os_str()) {
        return committed(
            store,
            &[plan.from.as_path(), plan.to.as_path()],
            &message,
            lines,
        );
    }
    match git::commit_recase(&store.root, &plan.from, &plan.to, &message) {
        Ok(Some(note)) => {
            lines.push(note);
            lines.extend(claim::after_change(&store.root));
        }
        Ok(None) => {}
        Err(e) => lines.push(format!("warning: saved, but not committed: {e}")),
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{new_key, open_key, parse_key, RECIPIENT_FILE};
    use age::secrecy::SecretString;

    /// A store with a key, and an `Opener` that opens it.
    fn store() -> (tempfile::TempDir, Store, Opener) {
        let dir = tempfile::tempdir().unwrap();
        let pass = || SecretString::from("correct horse".to_string());
        let (file, public) = new_key(pass()).unwrap();
        std::fs::create_dir_all(dir.path().join(".kss")).unwrap();
        std::fs::write(dir.path().join(RECIPIENT_FILE), public).unwrap();
        let opener = Opener::Local(parse_key(&open_key(&file, pass()).unwrap()).unwrap());
        let store = Store::open(dir.path()).unwrap();
        (dir, store, opener)
    }

    fn shown(store: &Store, name: &str, opener: &Opener) -> String {
        String::from_utf8(show(store, Path::new(name), opener).unwrap().to_vec()).unwrap()
    }

    #[test]
    fn a_put_secret_lists_and_shows() {
        let (_dir, store, opener) = store();
        let (name, _) = put(&store, Path::new("notes/servers"), b"hunter2", false).unwrap();
        assert_eq!(name, "notes/servers");
        assert_eq!(list(&store).unwrap(), ["notes/servers"]);
        assert_eq!(shown(&store, "notes/servers", &opener), "hunter2");
    }

    #[test]
    fn put_will_not_replace_unless_told_to() {
        let (_dir, store, opener) = store();
        put(&store, Path::new("a"), b"one", false).unwrap();
        assert!(put(&store, Path::new("a"), b"two", false).is_err());
        assert_eq!(shown(&store, "a", &opener), "one");
        put(&store, Path::new("a"), b"two", true).unwrap();
        assert_eq!(shown(&store, "a", &opener), "two");
    }

    #[test]
    fn exists_says_whether_a_secret_is_there() {
        let (_dir, store, _) = store();
        assert!(!exists(&store, Path::new("a")).unwrap());
        put(&store, Path::new("a"), b"x", false).unwrap();
        assert!(exists(&store, Path::new("a")).unwrap());
    }

    #[test]
    fn delete_removes_the_secret() {
        let (_dir, store, _) = store();
        put(&store, Path::new("a"), b"x", false).unwrap();
        let lines = delete(&store, Path::new("a")).unwrap();
        assert_eq!(lines, ["deleted a"]);
        assert!(list(&store).unwrap().is_empty());
        assert!(delete(&store, Path::new("a")).is_err());
    }

    #[test]
    fn rename_moves_a_secret_and_keeps_its_contents() {
        let (_dir, store, opener) = store();
        put(&store, Path::new("a"), b"x", false).unwrap();
        let lines = rename(&store, Path::new("a"), Path::new("b/c")).unwrap();
        assert_eq!(lines, ["renamed a -> b/c"]);
        assert_eq!(list(&store).unwrap(), ["b/c"]);
        assert_eq!(shown(&store, "b/c", &opener), "x");
    }

    #[test]
    fn a_rename_of_only_the_case_is_committed_and_takes_nothing_else() {
        let (dir, store, _) = store();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        git(&["init", "-q"]);
        git(&["config", "user.name", "test"]);
        git(&["config", "user.email", "test@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        put(&store, Path::new("web/github"), b"x", false).unwrap();
        std::fs::write(dir.path().join("staged.age"), b"x").unwrap();
        git(&["add", "staged.age"]);

        for (from, to, tracked) in [
            ("web/github", "web/GitHub", "web/GitHub.age\n"),
            ("web", "Web", "Web/GitHub.age\n"),
        ] {
            let lines = rename(&store, Path::new(from), Path::new(to)).unwrap();
            assert!(lines[1].starts_with("committed:"), "{lines:?}");
            assert_eq!(git(&["ls-tree", "-r", "--name-only", "HEAD"]), tracked);
            assert_eq!(git(&["status", "--short", "-uno"]), "A  staged.age\n");
        }
    }

    #[test]
    fn a_git_backed_store_commits_each_change() {
        let (dir, store, _) = store();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args(args)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["config", "user.name", "test"]);
        git(&["config", "user.email", "test@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        let (_, lines) = put(&store, Path::new("a"), b"x", false).unwrap();
        assert_eq!(lines, ["committed: add: a"]);
        let lines = delete(&store, Path::new("a")).unwrap();
        assert_eq!(lines, ["deleted a", "committed: delete: a"]);
    }
}
