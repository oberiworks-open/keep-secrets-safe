//! The store: a directory of `.age` files, anywhere. Which file a name
//! means, and writing files safely.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

const EXT: &str = "age";

pub struct Store {
    pub root: PathBuf,
}

/// Whether `path` names an encrypted file (ends `.age`).
pub fn is_age_name(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == EXT)
}

/// `path` with `.age` added, unless it has it.
fn with_ext(path: &Path) -> PathBuf {
    if is_age_name(path) {
        return path.to_path_buf();
    }
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(".");
    name.push(EXT);
    PathBuf::from(name)
}

/// Where named stores live, under the data directory.
pub const NAMED_STORES: &str = "keepsecretssafe-stores";

/// `$XDG_DATA_HOME`, else `~/.local/share`.
pub fn data_dir() -> Result<PathBuf, String> {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
        return Ok(PathBuf::from(data));
    }
    let home = std::env::var_os("HOME").ok_or("HOME is not set; give --store a full path")?;
    Ok(PathBuf::from(home).join(".local/share"))
}

/// The store directory. With no `--store` / `KSS_STORE` it is
/// `$XDG_DATA_HOME/keepsecretssafe`, else `~/.local/share/keepsecretssafe`.
/// Otherwise `given` is one of:
///
/// - a store name, such as `OberiWorks`: the store is
///   `<data dir>/keepsecretssafe-stores/OberiWorks`;
/// - a full path (`/mnt/usb/secrets`, or `~/secrets`).
///
/// A relative path such as `secrets` or `./secrets/x` is refused, never taken
/// from the current folder: a store left in whatever folder you happened to be
/// in is easy to forget about and easy to delete by accident.
pub fn default_root(given: Option<&Path>) -> Result<PathBuf, String> {
    let Some(given) = given else {
        return Ok(data_dir()?.join("keepsecretssafe"));
    };
    let text = given.to_string_lossy();
    if text == "~" || text.starts_with("~/") {
        let home = std::env::var_os("HOME").ok_or("HOME is not set; give --store a full path")?;
        return Ok(PathBuf::from(home).join(text.trim_start_matches('~').trim_start_matches('/')));
    }
    if given.is_absolute() {
        return if given
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            Err(format!("{text}: '..' is not allowed in a store path"))
        } else {
            Ok(given.to_path_buf())
        };
    }
    let mut parts = given.components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(name)), None) if !name.to_string_lossy().starts_with('.') => {
            Ok(data_dir()?.join(NAMED_STORES).join(name))
        }
        _ => Err(format!(
            "--store {text}: not a store name or a full path. A relative path would put the store \
             in the current folder, so it is refused. Use a name with no slashes (it is kept in {}) \
             or a full path",
            data_dir()?.join(NAMED_STORES).display()
        )),
    }
}

impl Store {
    /// The store at `root`, which must exist.
    pub fn open(root: &Path) -> Result<Store, String> {
        if !root.is_dir() {
            return Err(format!(
                "no store at {} (create one with `kss init`, or pass --store / set KSS_STORE)",
                root.display()
            ));
        }
        let root = root
            .canonicalize()
            .map_err(|e| format!("{}: {e}", root.display()))?;
        Ok(Store { root })
    }

    /// `path` relative to the store, without `.age`, for messages and `ls`.
    pub fn name(&self, path: &Path) -> String {
        let rel = path.strip_prefix(&self.root).unwrap_or(path);
        let text = rel.to_string_lossy();
        text.strip_suffix(".age").unwrap_or(&*text).to_string()
    }

    /// Every `.age` file in the store, sorted.
    pub fn encrypted(&self) -> Result<Vec<PathBuf>, String> {
        let mut files = Vec::new();
        walk(&self.root, &mut files)?;
        files.retain(|p| is_age_name(p));
        files.sort();
        Ok(files)
    }

    /// Every other file in the store that isn't the store's own bookkeeping
    /// (.gitignore, .gitkeep, interrupted writes; `.kss` is not walked): plain text
    /// that shouldn't be there. Sorted.
    pub fn plaintext(&self) -> Result<Vec<PathBuf>, String> {
        let mut files = Vec::new();
        walk(&self.root, &mut files)?;
        files.retain(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            !is_age_name(p)
                && ![".gitkeep", ".gitignore"].contains(&name.as_str())
                && !name.starts_with(".kss-write-")
                && !name.starts_with(".pre-commit")
        });
        files.sort();
        Ok(files)
    }

    /// The existing encrypted file `name` means: a path (as given, or from
    /// the store, with or without `.age`), else a file name that matches
    /// exactly one file. `None` if nothing matches.
    pub fn resolve(&self, name: &Path) -> Result<Option<PathBuf>, String> {
        let candidates = [self.root.join(name), name.to_path_buf()];
        let direct = candidates
            .iter()
            .flat_map(|c| [with_ext(c), c.clone()])
            .find(|c| c.is_file() && is_age_name(c) && self.spelled_as_on_disk(c));
        let file = match direct {
            Some(file) => file,
            None => {
                let Some(wanted) = name.file_name() else {
                    return Ok(None);
                };
                let wanted_age = with_ext(Path::new(wanted));
                let matches: Vec<PathBuf> = self
                    .encrypted()?
                    .into_iter()
                    .filter(|p| p.file_name().is_some_and(|n| n == wanted_age.as_os_str()))
                    .collect();
                match matches.len() {
                    0 => return Ok(None),
                    1 => matches.into_iter().next().expect("one"),
                    _ => {
                        let list: Vec<String> = matches.iter().map(|m| self.name(m)).collect();
                        return Err(format!(
                            "{} matches {}; give the path",
                            name.display(),
                            list.join(", ")
                        ));
                    }
                }
            }
        };
        let file = file
            .canonicalize()
            .map_err(|e| format!("{}: {e}", file.display()))?;
        if !file.starts_with(&self.root) {
            return Err(format!(
                "{}: not in the store {}",
                file.display(),
                self.root.display()
            ));
        }
        Ok(Some(file))
    }

    /// `resolve`, with nothing found an error.
    pub fn existing(&self, name: &Path) -> Result<PathBuf, String> {
        self.resolve(name)?
            .ok_or_else(|| format!("{}: not in the store", name.display()))
    }

    /// Where a new encrypted file called `name` goes: in the store, ending
    /// `.age`. Relative names are taken from the store root.
    pub fn target(&self, name: &Path) -> Result<PathBuf, String> {
        let path = with_ext(&self.inside(name)?);
        self.refuse_case_clash(&path, None)?;
        Ok(path)
    }

    /// Whether `path`, if it is in the store, is written in the same case as
    /// the files and folders it names. A disk that ignores case (as macOS's
    /// does by default) would otherwise find `GitHub.age` for `github`.
    fn spelled_as_on_disk(&self, path: &Path) -> bool {
        let Ok(rel) = path.strip_prefix(&self.root) else {
            return true;
        };
        let mut dir = self.root.clone();
        rel.components().all(|part| {
            let found = names_in(&dir).iter().any(|n| n == part.as_os_str());
            dir.push(part);
            found
        })
    }

    /// Refuses a path that differs only in case from a file or folder already
    /// in the store: macOS's disks keep only one of the two, so such a store
    /// could not be shared with it. `renaming` is a path allowed to clash,
    /// because it is the one being renamed.
    fn refuse_case_clash(&self, path: &Path, renaming: Option<&Path>) -> Result<(), String> {
        let Ok(rel) = path.strip_prefix(&self.root) else {
            return Ok(());
        };
        let mut dir = self.root.clone();
        for part in rel.components() {
            let wanted = part.as_os_str();
            let names = names_in(&dir);
            if !names.iter().any(|n| n == wanted) {
                let folded = fold_case(wanted);
                let clash = names
                    .iter()
                    .find(|n| fold_case(n) == folded && renaming != Some(&*dir.join(n)));
                if let Some(other) = clash {
                    return Err(format!(
                        "'{}' differs only in case from '{}', which is already in the store; \
                         macOS could not keep both, so pick another name or spell it the same",
                        self.name(&dir.join(wanted)),
                        self.name(&dir.join(other))
                    ));
                }
            }
            dir.push(wanted);
        }
        Ok(())
    }

    /// `name` as a path inside the store, which must not be the store itself
    /// or its bookkeeping. Relative names are taken from the store root.
    fn inside(&self, name: &Path) -> Result<PathBuf, String> {
        if name.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(format!("{}: '..' is not allowed", name.display()));
        }
        let path = if name.is_absolute() {
            name.to_path_buf()
        } else {
            self.root.join(name)
        };
        if !path.starts_with(&self.root) || path == self.root {
            return Err(format!(
                "{}: not in the store {}",
                name.display(),
                self.root.display()
            ));
        }
        let top = path
            .strip_prefix(&self.root)
            .ok()
            .and_then(|rel| rel.components().next());
        if top.is_some_and(|c| c.as_os_str() == crate::crypto::META_DIR || c.as_os_str() == ".git")
        {
            return Err(format!(
                "{}: that is the store's own bookkeeping",
                name.display()
            ));
        }
        Ok(path)
    }

    /// The folder `name` means, if there is one in the store.
    fn folder(&self, name: &Path) -> Option<PathBuf> {
        let path = self.inside(name).ok()?;
        let path = path.canonicalize().ok()?;
        (path.is_dir() && path.starts_with(&self.root) && path != self.root).then_some(path)
    }

    /// Works out what `kss mv from to` would do, and refuses anything that
    /// would overwrite: a file or folder already at `to` is an error, never
    /// replaced. `from` is a file (as `show` takes it) or a folder, which moves
    /// with everything in it.
    pub fn plan_move(&self, from: &Path, to: &Path) -> Result<Move, String> {
        let (from_path, to_path, is_dir) = match self.resolve(from)? {
            Some(file) => (file, with_ext(&self.inside(to)?), false),
            None => match self.folder(from) {
                Some(dir) => (dir, self.inside(to)?, true),
                None => return Err(format!("{}: not in the store", from.display())),
            },
        };
        if to_path == from_path {
            return Err(format!("{} is already called that", self.name(&from_path)));
        }
        if is_dir && to_path.starts_with(&from_path) {
            return Err(format!("cannot move {} into itself", self.name(&from_path)));
        }
        self.refuse_case_clash(&to_path, Some(&from_path))?;
        // Changing only the case: a disk that ignores case says it is taken.
        let recase = fold_case(to_path.as_os_str()) == fold_case(from_path.as_os_str());
        let exists = |p: &Path| p.exists() && (!recase || self.spelled_as_on_disk(p));
        let taken = exists(&to_path) || (is_dir && exists(&with_ext(&to_path)));
        if taken {
            return Err(format!(
                "{} already exists: kss mv never overwrites. Pick another name, or `kss rm` it first",
                self.name(&to_path)
            ));
        }
        Ok(Move {
            from: from_path,
            to: to_path,
            is_dir,
        })
    }

    /// Does what `plan_move` worked out, then tidies away folders it left empty.
    pub fn do_move(&self, plan: &Move) -> Result<(), String> {
        use std::os::unix::fs::DirBuilderExt;
        let fail = |e: std::io::Error| format!("{}: {e}", plan.to.display());
        if let Some(dir) = plan.to.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)
                .map_err(fail)?;
        }
        fs::rename(&plan.from, &plan.to).map_err(fail)?;
        for dir in plan.from.ancestors().skip(1) {
            // Only empty folders go; the store itself never does.
            if dir == self.root || fs::remove_dir(dir).is_err() {
                break;
            }
        }
        Ok(())
    }
}

/// A rename worked out by `Store::plan_move`.
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
    pub is_dir: bool,
}

/// The names of what is in `dir`; none if it cannot be read.
fn names_in(dir: &Path) -> Vec<OsString> {
    fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default()
}

/// `name` as a disk that ignores case compares it.
pub fn fold_case(name: &OsStr) -> String {
    name.to_string_lossy().to_lowercase()
}

/// Whether `name` is a file macOS scatters about by itself: Finder's
/// `.DS_Store`, and the `._*` companions it writes on some disks.
pub fn is_finder_litter(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name == ".DS_Store" || name.starts_with("._")
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        if entry.file_name() == ".git"
            || entry.file_name() == crate::crypto::META_DIR
            || is_finder_litter(&entry.file_name())
        {
            continue;
        }
        let kind = entry
            .file_type()
            .map_err(|e| format!("{}: {e}", entry.path().display()))?;
        if kind.is_dir() {
            walk(&entry.path(), out)?;
        } else if kind.is_file() {
            out.push(entry.path());
        }
    }
    Ok(())
}

pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes `bytes` to `path` through a temporary file in the same directory,
/// so `path` is either the old file or the new one, never half of either.
/// Keeps an existing file's mode; new files get `mode`. Makes missing
/// parent directories.
pub fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let dir = path
        .parent()
        .ok_or_else(|| format!("{}: no directory", path.display()))?;
    fs::create_dir_all(dir).map_err(fail)?;
    let mode = fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o777)
        .unwrap_or(mode);
    let mut tmp = tempfile::Builder::new()
        .prefix(".kss-write-")
        .tempfile_in(dir)
        .map_err(fail)?;
    tmp.write_all(bytes).map_err(fail)?;
    tmp.as_file().sync_all().map_err(fail)?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(mode)).map_err(fail)?;
    tmp.persist(path).map_err(|e| fail(e.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("aws")).unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join(".git/config"), b"x").unwrap();
        fs::write(dir.path().join("aws/root.txt.age"), b"x").unwrap();
        fs::write(dir.path().join("notes.md.age"), b"x").unwrap();
        fs::write(dir.path().join(".gitignore"), b"*").unwrap();
        fs::write(dir.path().join("left-behind.txt"), b"plain").unwrap();
        let store = Store::open(dir.path()).unwrap();
        (dir, store)
    }

    #[test]
    fn names_resolve_by_path_or_file_name() {
        let (_dir, store) = store();
        let want = store.root.join("aws/root.txt.age");
        for name in [
            "aws/root.txt.age",
            "aws/root.txt",
            "root.txt",
            "root.txt.age",
        ] {
            assert_eq!(
                store.resolve(Path::new(name)).unwrap(),
                Some(want.clone()),
                "{name}"
            );
        }
        assert_eq!(store.resolve(Path::new("missing")).unwrap(), None);
        assert_eq!(store.name(&want), "aws/root.txt");
    }

    #[test]
    fn a_store_is_a_name_or_a_full_path_never_the_current_folder() {
        // One test, because it sets a process-wide environment variable.
        std::env::set_var("XDG_DATA_HOME", "/data");
        let root = |s: &str| default_root(Some(Path::new(s)));
        assert_eq!(
            default_root(None).unwrap(),
            PathBuf::from("/data/keepsecretssafe")
        );
        assert_eq!(
            root("OberiWorks").unwrap(),
            PathBuf::from("/data/keepsecretssafe-stores/OberiWorks")
        );
        assert_eq!(
            root("/mnt/usb/secrets").unwrap(),
            PathBuf::from("/mnt/usb/secrets")
        );
        for refused in [
            "secrets/work",
            "./secrets",
            "../secrets",
            ".hidden",
            ".",
            "..",
            "/a/../b",
            "",
        ] {
            assert!(root(refused).is_err(), "{refused:?} should be refused");
        }
        let home = std::env::var("HOME").unwrap();
        assert_eq!(
            root("~/secrets").unwrap(),
            PathBuf::from(home).join("secrets")
        );
    }

    #[test]
    fn mv_renames_a_file_and_tidies_the_empty_folder() {
        let (_dir, store) = store();
        let plan = store
            .plan_move(Path::new("root.txt"), Path::new("cloud/aws-root"))
            .unwrap();
        store.do_move(&plan).unwrap();
        assert!(!store.root.join("aws").exists(), "empty folder is removed");
        assert!(store.root.join("cloud/aws-root.age").is_file());
        assert_eq!(store.name(&plan.to), "cloud/aws-root");
    }

    #[test]
    fn mv_moves_a_folder_with_what_is_in_it() {
        let (_dir, store) = store();
        let plan = store
            .plan_move(Path::new("aws"), Path::new("cloud/amazon"))
            .unwrap();
        assert!(plan.is_dir);
        store.do_move(&plan).unwrap();
        assert!(store.root.join("cloud/amazon/root.txt.age").is_file());
        assert!(!store.root.join("aws").exists());
    }

    #[test]
    fn mv_never_overwrites() {
        let (_dir, store) = store();
        let err = |from: &str, to: &str| store.plan_move(Path::new(from), Path::new(to)).err();
        // a file that is there
        let msg = err("aws/root.txt", "notes.md").expect("refused");
        assert!(msg.contains("never overwrites"), "{msg}");
        // a folder that is there
        fs::create_dir_all(store.root.join("old")).unwrap();
        assert!(err("aws", "old").is_some());
        // a file standing where a folder would go
        assert!(err("aws", "notes.md").is_some());
        // nothing was changed
        assert!(store.root.join("notes.md.age").is_file());
        assert!(store.root.join("aws/root.txt.age").is_file());
    }

    #[test]
    fn mv_refuses_nonsense() {
        let (_dir, store) = store();
        let err = |from: &str, to: &str| store.plan_move(Path::new(from), Path::new(to)).err();
        assert!(err("missing", "x").is_some());
        assert!(err("aws", "aws/inside").is_some());
        assert!(err("notes.md", "notes.md").is_some());
        assert!(err("notes.md", "../outside").is_some());
        assert!(err("notes.md", ".kss/recipient").is_some());
        assert!(err("notes.md", ".git/hooks/x").is_some());
        assert!(err(".kss", "x").is_some());
    }

    #[test]
    fn names_that_differ_only_in_case_are_refused() {
        let (_dir, store) = store();
        for name in ["Notes.md", "AWS/root.txt", "Aws/new"] {
            let err = store.target(Path::new(name)).unwrap_err();
            assert!(err.contains("differs only in case"), "{name}: {err}");
        }
        assert!(store.target(Path::new("aws/new")).is_ok());
        assert!(store.target(Path::new("aws/root.txt")).is_ok());
        assert!(store
            .plan_move(Path::new("notes.md"), Path::new("AWS/notes"))
            .is_err());
    }

    #[test]
    fn a_secret_is_found_only_by_its_own_spelling() {
        let (_dir, store) = store();
        assert_eq!(store.resolve(Path::new("Notes.md")).unwrap(), None);
        assert_eq!(store.resolve(Path::new("aws/Root.txt")).unwrap(), None);
    }

    #[test]
    fn mv_can_change_only_the_case() {
        let (_dir, store) = store();
        let plan = store
            .plan_move(Path::new("notes.md"), Path::new("Notes.md"))
            .unwrap();
        store.do_move(&plan).unwrap();
        assert_eq!(
            store.resolve(Path::new("Notes.md")).unwrap(),
            Some(store.root.join("Notes.md.age"))
        );
    }

    #[test]
    fn finder_litter_is_neither_a_secret_nor_plain_text() {
        let (_dir, store) = store();
        fs::write(store.root.join(".DS_Store"), b"x").unwrap();
        fs::write(store.root.join("aws/._root.txt.age"), b"x").unwrap();
        assert_eq!(store.encrypted().unwrap().len(), 2);
        assert_eq!(store.plaintext().unwrap().len(), 1);
    }

    #[test]
    fn targets_stay_in_the_store_and_end_in_age() {
        let (_dir, store) = store();
        assert_eq!(
            store.target(Path::new("new/key.txt")).unwrap(),
            store.root.join("new/key.txt.age")
        );
        assert_eq!(
            store.target(Path::new("x.age")).unwrap(),
            store.root.join("x.age")
        );
        assert!(store.target(Path::new("../escape")).is_err());
        assert!(store.target(Path::new("/etc/passwd")).is_err());
    }

    #[test]
    fn listing_splits_encrypted_from_plain_and_skips_git() {
        let (_dir, store) = store();
        assert_eq!(store.encrypted().unwrap().len(), 2);
        assert_eq!(
            store.plaintext().unwrap(),
            vec![store.root.join("left-behind.txt")]
        );
    }
}
