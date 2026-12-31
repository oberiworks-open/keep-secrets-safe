//! `kss edit`: change (or create) an encrypted file in your editor.
//! Adapted from pathrc's `edit.rs`.
//!
//! The file is decrypted to a temporary file, mode 0600 in a 0700
//! directory under `$XDG_RUNTIME_DIR` (a tmpfs on most systems); edited;
//! and encrypted back. The temporary file is removed on every way out:
//! success, an editor error, a panic (it is dropped), and Ctrl-C (kss
//! ignores SIGINT while the editor runs, so it lives to clean up).

use crate::crypto::{encrypt, recipient, Opener};
use crate::store::{read, write_atomic, Store};
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use zeroize::Zeroizing;

const NO_RAM_DIR: &str = if cfg!(target_os = "macos") {
    "macOS has no RAM-backed place for the decrypted text; pass --tmp-ok to keep it in your \
     private temp directory, on disk, while you edit"
} else {
    "XDG_RUNTIME_DIR is not set, so there is no RAM-backed place for the decrypted text; \
     pass --tmp-ok to use the system temp directory"
};

/// A private, RAM-backed directory for the decrypted copy.
fn temp_dir(tmp_ok: bool) -> Result<PathBuf, String> {
    use std::os::unix::fs::DirBuilderExt;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty());
    let base = match runtime {
        Some(dir) => PathBuf::from(dir),
        None if tmp_ok => std::env::temp_dir(),
        None => return Err(NO_RAM_DIR.to_string()),
    };
    let dir = base.join("kss");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// The editor command: `$VISUAL`, `$EDITOR`, else `vi`. Run through `sh`
/// so a value with arguments (`code --wait`) works.
fn run_editor(file: &Path) -> Result<(), String> {
    let editor = ["VISUAL", "EDITOR"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|e| !e.trim().is_empty()))
        .unwrap_or_else(|| "vi".to_string());
    let status = Command::new("sh")
        .arg("-c")
        .arg(format!("{editor} \"$1\""))
        .arg("sh")
        .arg(file)
        .status()
        .map_err(|e| format!("cannot run the editor '{editor}': {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "the editor '{editor}' failed ({status}); nothing saved"
        ))
    }
}

/// The temporary file's suffix: the file's own extension, so the editor
/// highlights it (`notes.md.age` edits as `.md`).
fn suffix(path: &Path) -> String {
    path.file_stem()
        .map(Path::new)
        .and_then(|stem| stem.extension())
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default()
}

pub struct Edited {
    pub path: PathBuf,
    pub created: bool,
    pub message: String,
}

/// Returns `None` if nothing changed. Before an existing secret is replaced,
/// `approve` is called with its name; if it fails, nothing is saved. The
/// decrypted copy is already gone by then.
pub fn edit(
    store: &Store,
    name: &Path,
    tmp_ok: bool,
    approve: impl FnOnce(&str) -> Result<(), String>,
) -> Result<Option<Edited>, String> {
    // Before the editor opens, so no typing is lost to a refusal.
    let warnings = crate::claim::ensure_writable(&store.root)?;
    for warning in warnings {
        eprintln!("kss: {warning}");
    }
    let (path, original) = match store.resolve(name)? {
        Some(path) => {
            let plain = Opener::load(&store.root)?
                .decrypt(&read(&path)?)
                .map_err(|e| format!("{}: cannot decrypt: {e}", store.name(&path)))?;
            (path, Some(plain))
        }
        None => (store.target(name)?, None),
    };

    let mut temp = tempfile::Builder::new()
        .prefix("kss-edit-")
        .suffix(&suffix(&path))
        .tempfile_in(temp_dir(tmp_ok)?)
        .map_err(|e| format!("cannot make a temporary file: {e}"))?;
    {
        let file = temp.as_file_mut();
        let shown: &[u8] = original.as_ref().map(|p| &p[..]).unwrap_or(b"");
        file.set_len(0)
            .and_then(|_| file.rewind())
            .and_then(|_| file.write_all(shown))
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("cannot write the temporary file: {e}"))?;
    }
    run_editor(temp.path())?;
    let edited = Zeroizing::new(
        std::fs::read(temp.path())
            .map_err(|e| format!("cannot read the temporary file back: {e}"))?,
    );
    drop(temp); // removes the decrypted copy

    let mut saved = save(
        store,
        path,
        original.as_ref().map(|p| &p[..]),
        &edited,
        approve,
    )?;
    // Saved all the same: throwing the typing away would be worse.
    if let (Some(edited), Some(holder)) = (&mut saved, crate::claim::holder(&store.root)) {
        edited.message.push_str(&format!(
            " (warning: {} unlocked the store while you were editing)",
            holder.host
        ));
    }
    Ok(saved)
}

/// Encrypts `edited` into `path`, unless there is nothing to save or
/// `approve` says not to replace `original`.
fn save(
    store: &Store,
    path: PathBuf,
    original: Option<&[u8]>,
    edited: &[u8],
    approve: impl FnOnce(&str) -> Result<(), String>,
) -> Result<Option<Edited>, String> {
    match original {
        Some(original) if original == edited => return Ok(None),
        None if edited.iter().all(u8::is_ascii_whitespace) => return Ok(None),
        Some(_) => approve(&store.name(&path))?,
        None => {}
    }

    let bytes = encrypt(edited, &recipient(&store.root)?)?;
    write_atomic(&path, &bytes, 0o644)?;
    Ok(Some(Edited {
        created: original.is_none(),
        message: format!("saved {}", store.name(&path)),
        path,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store holding `a.age`, with the text "one".
    fn store() -> (tempfile::TempDir, Store, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (_, public) = crate::crypto::new_key(age::secrecy::SecretString::from(
            "correct horse".to_string(),
        ))
        .unwrap();
        write_atomic(
            &dir.path().join(crate::crypto::RECIPIENT_FILE),
            format!("{public}\n").as_bytes(),
            0o644,
        )
        .unwrap();
        let store = Store::open(dir.path()).unwrap();
        let path = store.root.join("a.age");
        let bytes = encrypt(b"one", &recipient(&store.root).unwrap()).unwrap();
        write_atomic(&path, &bytes, 0o644).unwrap();
        (dir, store, path)
    }

    #[test]
    fn a_refused_change_leaves_the_secret_alone() {
        let (_dir, store, path) = store();
        let before = read(&path).unwrap();
        let refused = save(&store, path.clone(), Some(b"one"), b"two", |name| {
            assert_eq!(name, "a");
            Err("no".to_string())
        });
        assert_eq!(refused.err().as_deref(), Some("no"));
        assert_eq!(read(&path).unwrap(), before);
    }

    #[test]
    fn an_approved_change_is_saved() {
        let (_dir, store, path) = store();
        let before = read(&path).unwrap();
        let saved = save(&store, path.clone(), Some(b"one"), b"two", |_| Ok(())).unwrap();
        assert!(!saved.unwrap().created);
        assert_ne!(read(&path).unwrap(), before);
    }

    #[test]
    fn nothing_is_asked_for_a_new_or_unchanged_secret() {
        let (_dir, store, path) = store();
        let ask = |_: &str| -> Result<(), String> { panic!("asked") };
        assert!(save(&store, path, Some(b"one"), b"one", ask)
            .unwrap()
            .is_none());
        let new = store.root.join("b.age");
        assert!(save(&store, new.clone(), None, b" \n", ask)
            .unwrap()
            .is_none());
        assert!(!new.exists());
        assert!(
            save(&store, new.clone(), None, b"x", ask)
                .unwrap()
                .unwrap()
                .created
        );
        assert!(new.is_file());
    }

    #[test]
    fn the_temp_file_keeps_the_inner_extension() {
        assert_eq!(suffix(Path::new("/s/notes.md.age")), ".md");
        assert_eq!(suffix(Path::new("/s/token.age")), "");
    }
}
