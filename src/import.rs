//! `kss import`: a KeePass database (GNOME Secrets, KeePassXC) into the
//! store, one encrypted file per entry.
//!
//! The database is read with `keepassxc-cli export --format csv`, which
//! prompts for its password on the terminal. The export is held in memory
//! only (`Zeroizing`) and never written to disk.

use crate::crypto::{encrypt, recipient};
use crate::store::{write_atomic, Store};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use zeroize::Zeroizing;

type Field = Zeroizing<String>;

/// Splits CSV text into rows of fields: commas, `"quoted"` fields with
/// `""` for a quote, and newlines inside quotes.
fn parse_csv(text: &str) -> Result<Vec<Vec<Field>>, String> {
    let mut rows = Vec::new();
    let mut row: Vec<Field> = Vec::new();
    let mut field = Zeroizing::new(String::new());
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            ',' => row.push(std::mem::replace(&mut field, Zeroizing::new(String::new()))),
            '\r' => {}
            '\n' => {
                row.push(std::mem::replace(&mut field, Zeroizing::new(String::new())));
                rows.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if quoted {
        return Err("export ends inside a quoted field".to_string());
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

/// One path component from a KeePass title or group name.
fn component(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| if c == '/' || c.is_control() { '-' } else { c })
        .collect();
    match clean.as_str() {
        "" | "." | ".." => "untitled".to_string(),
        _ => clean,
    }
}

/// Where an entry goes: `prefix/<groups below the root>/<title>`.
fn entry_path(prefix: &Path, group: &str, title: &str) -> PathBuf {
    let mut path = prefix.to_path_buf();
    for part in group.split('/').skip(1).filter(|p| !p.trim().is_empty()) {
        path.push(component(part));
    }
    path.push(component(title));
    path
}

/// The text kept for an entry: `label: value` lines, then the notes.
fn entry_text<'r>(get: &dyn Fn(&str) -> Option<&'r str>) -> Field {
    let mut text = Zeroizing::new(String::new());
    for (label, column) in [
        ("title", "title"),
        ("username", "username"),
        ("password", "password"),
        ("url", "url"),
        ("totp", "totp"),
    ] {
        if let Some(value) = get(column).filter(|v| !v.is_empty()) {
            text.push_str(label);
            text.push_str(": ");
            text.push_str(value);
            text.push('\n');
        }
    }
    if let Some(notes) = get("notes").filter(|v| !v.trim().is_empty()) {
        text.push_str("notes:\n");
        text.push_str(notes);
        if !notes.ends_with('\n') {
            text.push('\n');
        }
    }
    text
}

pub struct ImportArgs<'a> {
    pub database: &'a Path,
    pub prefix: &'a Path,
    pub key_file: Option<&'a Path>,
    pub no_password: bool,
    pub force: bool,
}

pub struct Imported {
    pub written: Vec<PathBuf>,
    pub skipped: Vec<String>,
}

fn export(args: &ImportArgs) -> Result<Field, String> {
    let mut command = Command::new("keepassxc-cli");
    command.args(["export", "--format", "csv"]);
    if let Some(key) = args.key_file {
        command.arg("--key-file").arg(key);
    }
    if args.no_password {
        command.arg("--no-password");
    }
    command
        .arg(args.database)
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit())
        .stdout(Stdio::piped());
    let output = command.output().map_err(|e| {
        format!("cannot run keepassxc-cli ({e}); install KeePassXC, which provides it")
    })?;
    let stdout = Zeroizing::new(output.stdout);
    if !output.status.success() {
        return Err(format!("keepassxc-cli export failed ({})", output.status));
    }
    let text = String::from_utf8(stdout.to_vec()).map_err(|_| "export is not UTF-8".to_string())?;
    Ok(Zeroizing::new(text))
}

pub fn import(store: &Store, args: &ImportArgs) -> Result<Imported, String> {
    for warning in crate::claim::ensure_writable(&store.root)? {
        eprintln!("kss: {warning}");
    }
    if !args.database.is_file() {
        return Err(format!("{}: no such file", args.database.display()));
    }
    let csv = export(args)?;
    let mut rows = parse_csv(&csv)?.into_iter();
    let header: Vec<String> = rows
        .next()
        .ok_or("the export is empty")?
        .iter()
        .map(|h| h.trim().to_lowercase())
        .collect();
    let column = |name: &str| header.iter().position(|h| h == name);
    let (Some(group_col), Some(title_col)) = (column("group"), column("title")) else {
        return Err(format!("unexpected export columns: {}", header.join(", ")));
    };

    let mut written = Vec::new();
    let mut skipped = Vec::new();
    let recipient = recipient(&store.root)?;
    for row in rows {
        if row.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        let get = |name: &str| column(name).and_then(|i| row.get(i)).map(|f| f.as_str());
        let group = row.get(group_col).map(|f| f.as_str()).unwrap_or("");
        let title = row.get(title_col).map(|f| f.as_str()).unwrap_or("");

        // Same title twice in a group: number the later ones.
        let base = entry_path(args.prefix, group, title);
        let mut name = base.clone();
        let mut n = 2;
        while written.contains(&store.target(&name)?) {
            name = PathBuf::from(format!("{}-{n}", base.display()));
            n += 1;
        }
        let dest = store.target(&name)?;
        if dest.exists() && !args.force {
            skipped.push(format!("{} (already in the store)", store.name(&dest)));
            continue;
        }

        let text = entry_text(&get);
        write_atomic(&dest, &encrypt(text.as_bytes(), &recipient)?, 0o644)?;
        written.push(dest);
    }
    Ok(Imported { written, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_handles_quotes_commas_and_newlines() {
        let rows = parse_csv(
            "\"Group\",\"Title\",\"Notes\"\n\"Root/Email\",\"a, b\",\"line 1\nsaid \"\"hi\"\"\"\n",
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][1].as_str(), "a, b");
        assert_eq!(rows[1][2].as_str(), "line 1\nsaid \"hi\"");
    }

    #[test]
    fn entries_go_under_the_prefix_without_the_root_group() {
        assert_eq!(
            entry_path(
                Path::new("gnome-secrets"),
                "Root/Email/Work",
                "Gmail / main"
            ),
            PathBuf::from("gnome-secrets/Email/Work/Gmail - main")
        );
        assert_eq!(
            entry_path(Path::new("gs"), "Root", ".."),
            PathBuf::from("gs/untitled")
        );
    }

    #[test]
    fn entry_text_skips_empty_fields() {
        let get = |name: &str| match name {
            "title" => Some("GitHub"),
            "password" => Some("pw"),
            "username" => Some(""),
            "notes" => Some("recovery codes\n1234"),
            _ => None,
        };
        assert_eq!(
            entry_text(&get).as_str(),
            "title: GitHub\npassword: pw\nnotes:\nrecovery codes\n1234\n"
        );
    }
}
