//! Optional git backing. A store that is (inside) a git work tree gets a
//! commit for every change, in the simple `add:` / `update:` / `delete:`
//! style. `KSS_NO_COMMIT=1` turns that off.

use std::path::Path;
use std::process::{Command, ExitCode};

/// What the gitignore of a new git-backed store says: track only the
/// encrypted files and the store's public key.
pub const GITIGNORE: &str = "\
# kss store: only encrypted files and the store's public key are tracked.
*
!*/
!*.age
!.gitignore
!.kss/
!.kss/recipient
";

fn git(store: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(store);
    command
}

fn run(mut command: Command, what: &str) -> Result<Vec<u8>, String> {
    let output = command
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "git {what} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Whether the store is in a git work tree.
pub fn is_repo(store: &Path) -> bool {
    git(store)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .is_ok_and(|o| o.status.success() && o.stdout.starts_with(b"true"))
}

fn commits_wanted(store: &Path) -> bool {
    let off = std::env::var("KSS_NO_COMMIT").is_ok_and(|v| !v.is_empty() && v != "0");
    !off && is_repo(store)
}

/// Commits `paths` (added, changed or removed) with `message`, if the
/// store is git-backed. Returns a note for the user, if any.
pub fn commit(store: &Path, paths: &[&Path], message: &str) -> Result<Option<String>, String> {
    if !commits_wanted(store) {
        return Ok(None);
    }
    let mut add = git(store);
    add.args(["add", "-A", "--"]).args(paths);
    run(add, "add")?;
    // Nothing staged for these paths: no empty commits.
    let mut staged = git(store);
    staged
        .args(["diff", "--cached", "--quiet", "--"])
        .args(paths);
    if staged.status().is_ok_and(|s| s.success()) {
        return Ok(None);
    }
    let mut commit = git(store);
    commit
        .args(["commit", "-q", "-m", message, "--"])
        .args(paths);
    run(commit, "commit")?;
    Ok(Some(format!("committed: {message}")))
}

/// Commits a rename that changes only the case of `from`, now `to`.
///
/// `commit` cannot: on a disk that ignores case the old name still seems to be
/// there, so git keeps tracking it. Here the old name is dropped and the new
/// one added by hand, in an index of its own so that nothing else staged goes
/// into the commit, and then in the real one.
pub fn commit_recase(
    store: &Path,
    from: &Path,
    to: &Path,
    message: &str,
) -> Result<Option<String>, String> {
    if !commits_wanted(store) {
        return Ok(None);
    }
    let scratch = tempfile::tempdir().map_err(|e| format!("cannot make a temporary index: {e}"))?;
    let index = scratch.path().join("index");
    let restage = |index: Option<&Path>| -> Result<(), String> {
        let with = |args: &[&str], path: Option<&Path>| {
            let mut command = git(store);
            command.args(args);
            if let Some(path) = path {
                command.arg("--").arg(path);
            }
            if let Some(index) = index {
                command.env("GIT_INDEX_FILE", index);
            }
            run(command, args[0])
        };
        if index.is_some() {
            with(&["read-tree", "HEAD"], None)?;
        }
        with(
            &["rm", "-r", "-q", "--cached", "--ignore-unmatch"],
            Some(from),
        )?;
        with(&["add", "-A"], Some(to))?;
        Ok(())
    };
    restage(Some(&index))?;
    let mut commit = git(store);
    commit
        .args(["commit", "-q", "-m", message])
        .env("GIT_INDEX_FILE", &index);
    run(commit, "commit")?;
    restage(None)?;
    Ok(Some(format!("committed: {message}")))
}

/// `git init` in the store and a first commit of its bookkeeping files.
pub fn init(store: &Path) -> Result<(), String> {
    let mut init = git(store);
    init.args(["init", "-q"]);
    run(init, "init")?;
    Ok(())
}

/// A pre-commit hook in a new store's repository that runs `kss check`.
pub fn install_hook(store: &Path) -> Result<bool, String> {
    use std::os::unix::fs::PermissionsExt;
    let hook = store.join(".git/hooks/pre-commit");
    if hook.exists() {
        return Ok(false);
    }
    let fail = |e: std::io::Error| format!("{}: {e}", hook.display());
    if let Some(dir) = hook.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    std::fs::write(
        &hook,
        "#!/bin/sh\n# kss: refuse to commit anything that is not age-encrypted.\nexec kss --store \"$(git rev-parse --show-toplevel)\" check\n",
    )
    .map_err(fail)?;
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).map_err(fail)?;
    Ok(true)
}

/// Files git tracks (the index, so staged files count) under the store,
/// relative to it.
pub fn tracked(store: &Path) -> Result<Vec<String>, String> {
    let mut list = git(store);
    list.args(["ls-files", "-z", "--", "."]);
    let out = run(list, "ls-files")?;
    Ok(out
        .split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .collect())
}

/// The staged contents of `path` (relative to the store).
pub fn staged(store: &Path, path: &str) -> Result<Vec<u8>, String> {
    let mut show = git(store);
    show.arg("show").arg(format!(":./{path}"));
    run(show, &format!("show {path}"))
}

/// One change to a file, as the history lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub commit: String,
    /// When it was committed, ISO 8601.
    pub date: String,
    pub subject: String,
    /// The file's path (relative to the store) as of that commit, which differs
    /// from today's after a rename.
    pub path: String,
}

/// The changes to `file` (relative to the store), newest first, at most
/// `limit`, following renames. Empty when the store is not under git.
pub fn history(store: &Path, file: &Path, limit: usize) -> Result<Vec<Revision>, String> {
    if !is_repo(store) {
        return Ok(Vec::new());
    }
    let mut log = git(store);
    log.args([
        "log",
        "--follow",
        "--relative",
        "--name-only",
        "--format=%x1e%H%x1f%aI%x1f%s",
        "-n",
    ])
    .arg(limit.to_string())
    .arg("--")
    .arg(file);
    let out = run(log, "log")?;
    let text = String::from_utf8_lossy(&out);
    let mut revisions = Vec::new();
    for record in text.split('\x1e').filter(|r| !r.trim().is_empty()) {
        let mut lines = record.lines();
        let mut head = lines.next().unwrap_or("").split('\x1f');
        let (Some(commit), Some(date), Some(subject)) = (head.next(), head.next(), head.next())
        else {
            continue;
        };
        let path = lines
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default()
            .to_string();
        revisions.push(Revision {
            commit: commit.to_string(),
            date: date.to_string(),
            subject: subject.to_string(),
            path,
        });
    }
    Ok(revisions)
}

/// What `path` (relative to the store) held at `commit`. An error if it held
/// nothing there (it was deleted by that commit).
pub fn blob(store: &Path, commit: &str, path: &str) -> Result<Vec<u8>, String> {
    let mut show = git(store);
    show.arg("show").arg(format!("{commit}:./{path}"));
    run(show, &format!("show {commit}:{path}"))
}

/// `kss git ARGS`: git, run in the store.
pub fn passthrough(store: &Path, args: &[String]) -> ExitCode {
    match git(store).args(args).status() {
        Ok(status) if status.success() => ExitCode::SUCCESS,
        Ok(status) => ExitCode::from(status.code().unwrap_or(1).clamp(1, 255) as u8),
        Err(e) => {
            eprintln!("kss: cannot run git: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "test"],
            &["config", "user.email", "test@example.com"],
            &["config", "commit.gpgsign", "false"],
        ] {
            let status = git(dir.path()).args(args).status().unwrap();
            assert!(status.success());
        }
        dir
    }

    fn save(dir: &Path, name: &str, text: &str, message: &str) {
        std::fs::write(dir.join(name), text).unwrap();
        commit(dir, &[Path::new(name)], message).unwrap();
    }

    #[test]
    fn history_lists_the_changes_newest_first_and_blobs_read_the_old_text() {
        let dir = repo();
        save(dir.path(), "a.age", "one", "add: a");
        save(dir.path(), "a.age", "two", "update: a");
        save(dir.path(), "b.age", "other", "add: b");
        save(dir.path(), "a.age", "three", "update: a");
        let revs = history(dir.path(), Path::new("a.age"), 20).unwrap();
        let subjects: Vec<_> = revs.iter().map(|r| r.subject.as_str()).collect();
        assert_eq!(subjects, ["update: a", "update: a", "add: a"]);
        let texts: Vec<_> = revs
            .iter()
            .map(|r| blob(dir.path(), &r.commit, &r.path).unwrap())
            .collect();
        assert_eq!(texts, [b"three".to_vec(), b"two".to_vec(), b"one".to_vec()]);
        assert_eq!(history(dir.path(), Path::new("a.age"), 2).unwrap().len(), 2);
    }

    #[test]
    fn history_follows_a_rename() {
        let dir = repo();
        save(
            dir.path(),
            "old.age",
            "the same text, long enough to be seen as a rename",
            "add: old",
        );
        std::fs::rename(dir.path().join("old.age"), dir.path().join("new.age")).unwrap();
        commit(
            dir.path(),
            &[Path::new("old.age"), Path::new("new.age")],
            "update: rename old to new",
        )
        .unwrap();
        let revs = history(dir.path(), Path::new("new.age"), 20).unwrap();
        assert_eq!(revs.len(), 2, "{revs:?}");
        assert_eq!(revs[0].path, "new.age");
        assert_eq!(revs[1].path, "old.age");
        assert!(blob(dir.path(), &revs[1].commit, &revs[1].path).is_ok());
    }

    #[test]
    fn no_git_means_no_history() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.age"), "x").unwrap();
        assert!(history(dir.path(), Path::new("a.age"), 20)
            .unwrap()
            .is_empty());
    }
}
