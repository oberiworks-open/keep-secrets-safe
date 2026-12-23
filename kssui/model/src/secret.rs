//! The passwords-and-notes layout of a secret.
//!
//! A secret is text. If its first line is exactly `kss-passwords: v1`, it has a
//! block of password entries, then a `kss-notes:` line, then the notes:
//!
//! ```text
//! kss-passwords: v1
//! password.<name>: <value>
//! password.<name>: <value>
//! kss-notes:
//! <the notes, byte for byte>
//! ```
//!
//! Any other text is **all notes, unchanged**, so a secret made before this
//! layout existed reads and saves exactly as it was. The one rule that makes
//! that safe is [`render`]`(`[`parse`]`(t)) == t` for every `t`: whatever is read
//! is written back byte for byte. A block that cannot be read with certainty
//! (a newer version, a missing `kss-notes:` line, a duplicate name) is
//! [`Secret::Unsupported`], which keeps its text and refuses every change.
//!
//! No TOTP or other two-factor secret belongs in an entry; kss does not keep
//! them.

/// The first line of a secret that has a password block.
pub const MARKER: &str = "kss-passwords: v1";
/// Any first line that starts like this is ours, whatever its version.
const FAMILY: &str = "kss-passwords:";
/// Ends the password block; the notes follow on the next line.
const NOTES_LINE: &str = "kss-notes:";
const PREFIX: &str = "password.";
/// The longest entry name, in characters.
pub const MAX_NAME: usize = 100;

/// One password: a name and a one-line value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub value: String,
}

/// A secret's text, read as passwords and notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Secret {
    /// No password block: the whole text is notes.
    Notes(String),
    /// A password block, and the notes after it.
    Passwords { entries: Vec<Entry>, notes: String },
    /// Starts like a password block but cannot be read with certainty. The text
    /// is kept as it was and nothing may change it through this module.
    Unsupported { reason: String, text: String },
}

fn unsupported(text: &str, reason: &str) -> Secret {
    Secret::Unsupported {
        reason: reason.to_string(),
        text: text.to_string(),
    }
}

/// Reads `text`. Never fails and never changes anything: see the module notes.
pub fn parse(text: &str) -> Secret {
    let first = text.split('\n').next().unwrap_or("");
    if !first.starts_with(FAMILY) {
        return Secret::Notes(text.to_string());
    }
    if first != MARKER {
        return unsupported(text, "it was written by a newer version of kss");
    }
    let Some(mut rest) = text[MARKER.len()..].strip_prefix('\n') else {
        return unsupported(text, "the password block has no 'kss-notes:' line");
    };
    let mut entries: Vec<Entry> = Vec::new();
    loop {
        let Some(end) = rest.find('\n') else {
            return unsupported(text, "the password block has no 'kss-notes:' line");
        };
        let (line, tail) = (&rest[..end], &rest[end + 1..]);
        if line == NOTES_LINE {
            let mut seen = std::collections::HashSet::new();
            if !entries.iter().all(|e| seen.insert(e.name.as_str())) {
                return unsupported(text, "two passwords have the same name");
            }
            return Secret::Passwords {
                entries,
                notes: tail.to_string(),
            };
        }
        if line.contains('\r') {
            return unsupported(text, "the password block has a carriage return");
        }
        let Some(body) = line.strip_prefix(PREFIX) else {
            return unsupported(text, "a line in the password block is not a password");
        };
        let Some(colon) = body.find(':') else {
            return unsupported(text, "a password line has no ':'");
        };
        let Some(value) = body[colon + 1..].strip_prefix(' ') else {
            return unsupported(text, "a password line has no space after ':'");
        };
        entries.push(Entry {
            name: body[..colon].to_string(),
            value: value.to_string(),
        });
        rest = tail;
    }
}

/// Writes a secret back as text. `render(&parse(t)) == t` for every `t`.
pub fn render(secret: &Secret) -> String {
    match secret {
        Secret::Notes(text) => text.clone(),
        Secret::Unsupported { text, .. } => text.clone(),
        Secret::Passwords { entries, notes } => {
            let mut out = String::new();
            out.push_str(MARKER);
            out.push('\n');
            for entry in entries {
                out.push_str(PREFIX);
                out.push_str(&entry.name);
                out.push_str(": ");
                out.push_str(&entry.value);
                out.push('\n');
            }
            out.push_str(NOTES_LINE);
            out.push('\n');
            out.push_str(notes);
            out
        }
    }
}

/// Whether plain notes would be read as a password block if written bare.
fn looks_like_ours(notes: &str) -> bool {
    notes.split('\n').next().unwrap_or("").starts_with(FAMILY)
}

/// Builds a secret from entries and notes: no entries means plain notes, unless
/// the notes begin like a password block, in which case an empty block goes
/// first so they are never misread.
fn from_parts(entries: Vec<Entry>, notes: String) -> Secret {
    if entries.is_empty() && !looks_like_ours(&notes) {
        Secret::Notes(notes)
    } else {
        Secret::Passwords { entries, notes }
    }
}

/// Whether `name` is allowed for a new password.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("give the password a name".to_string());
    }
    if name != name.trim() {
        return Err("a password name cannot start or end with a space".to_string());
    }
    if name.chars().count() > MAX_NAME {
        return Err(format!("a password name is at most {MAX_NAME} characters"));
    }
    if name.contains(':') || name.chars().any(char::is_control) {
        return Err("a password name cannot have ':' or a control character".to_string());
    }
    Ok(())
}

/// Whether `value` can be kept as a password: one line, not empty.
pub fn check_value(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err("a password cannot be empty".to_string());
    }
    if value.contains('\n') || value.contains('\r') {
        return Err("a password is one line".to_string());
    }
    Ok(())
}

impl Secret {
    /// The password names, in the order they are kept.
    pub fn names(&self) -> Vec<&str> {
        match self {
            Secret::Passwords { entries, .. } => entries.iter().map(|e| e.name.as_str()).collect(),
            _ => Vec::new(),
        }
    }

    /// One password's value.
    pub fn value(&self, name: &str) -> Option<&str> {
        match self {
            Secret::Passwords { entries, .. } => entries
                .iter()
                .find(|e| e.name == name)
                .map(|e| e.value.as_str()),
            _ => None,
        }
    }

    /// The notes: all of the text when there is no block. `None` when the
    /// block cannot be read.
    pub fn notes(&self) -> Option<&str> {
        match self {
            Secret::Notes(text) => Some(text),
            Secret::Passwords { notes, .. } => Some(notes),
            Secret::Unsupported { .. } => None,
        }
    }

    fn parts(self) -> Result<(Vec<Entry>, String), String> {
        match self {
            Secret::Notes(notes) => Ok((Vec::new(), notes)),
            Secret::Passwords { entries, notes } => Ok((entries, notes)),
            Secret::Unsupported { reason, .. } => Err(format!(
                "the passwords in this secret cannot be changed here: {reason}"
            )),
        }
    }

    /// Adds a password at the end. A name already there is an error.
    pub fn add(self, name: &str, value: &str) -> Result<Secret, String> {
        self.insert(usize::MAX, name, value)
    }

    /// Adds a password at `index` (the end if that is past it), which is how
    /// an undone delete puts one back where it was.
    pub fn insert(self, index: usize, name: &str, value: &str) -> Result<Secret, String> {
        check_name(name)?;
        check_value(value)?;
        let (mut entries, notes) = self.parts()?;
        if entries.iter().any(|e| e.name == name) {
            return Err(format!("there is already a password called '{name}'"));
        }
        let at = index.min(entries.len());
        entries.insert(
            at,
            Entry {
                name: name.to_string(),
                value: value.to_string(),
            },
        );
        Ok(from_parts(entries, notes))
    }

    /// Where a password is kept.
    pub fn position(&self, name: &str) -> Option<usize> {
        match self {
            Secret::Passwords { entries, .. } => entries.iter().position(|e| e.name == name),
            _ => None,
        }
    }

    /// Replaces a password's value, returning the old one.
    pub fn set(self, name: &str, value: &str) -> Result<(Secret, String), String> {
        check_value(value)?;
        let (mut entries, notes) = self.parts()?;
        let entry = entries
            .iter_mut()
            .find(|e| e.name == name)
            .ok_or_else(|| format!("there is no password called '{name}'"))?;
        let old = std::mem::replace(&mut entry.value, value.to_string());
        Ok((from_parts(entries, notes), old))
    }

    /// Removes a password, returning it. The last one goes, and the block with
    /// it, leaving plain notes.
    pub fn remove(self, name: &str) -> Result<(Secret, Entry), String> {
        let (mut entries, notes) = self.parts()?;
        let at = entries
            .iter()
            .position(|e| e.name == name)
            .ok_or_else(|| format!("there is no password called '{name}'"))?;
        let gone = entries.remove(at);
        Ok((from_parts(entries, notes), gone))
    }

    /// Replaces the notes and keeps every password exactly as it is.
    pub fn with_notes(self, notes: &str) -> Result<Secret, String> {
        let (entries, _) = self.parts()?;
        Ok(from_parts(entries, notes.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(entries: &[(&str, &str)], notes: &str) -> String {
        let mut text = format!("{MARKER}\n");
        for (name, value) in entries {
            text.push_str(&format!("password.{name}: {value}\n"));
        }
        text.push_str(&format!("{NOTES_LINE}\n{notes}"));
        text
    }

    /// The rule everything rests on.
    fn assert_round_trips(text: &str) {
        assert_eq!(render(&parse(text)), text, "text: {text:?}");
    }

    #[test]
    fn text_without_a_block_is_all_notes_and_unchanged() {
        for text in [
            "",
            "\n",
            "hello",
            "hello\n",
            "title: x\nusername: u\npassword: p\nnotes: n\n",
            "a\r\nb\r\n",
            "password.x: not a block\n",
            "kss-notes:\n",
            " kss-passwords: v1\n",
            "KSS-PASSWORDS: v1\n",
            "naïve ünïcode ✓\n",
        ] {
            assert_eq!(parse(text), Secret::Notes(text.to_string()), "{text:?}");
            assert_round_trips(text);
        }
    }

    #[test]
    fn a_block_is_read_and_written_back_exactly() {
        let text = block(
            &[("github", "p1"), ("aws", "p:2 x")],
            "line one\nline two\n",
        );
        let Secret::Passwords { entries, notes } = parse(&text) else {
            panic!("not a block");
        };
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "github");
        assert_eq!(entries[1].value, "p:2 x");
        assert_eq!(notes, "line one\nline two\n");
        assert_round_trips(&text);
    }

    #[test]
    fn odd_but_readable_blocks_round_trip() {
        for text in [
            block(&[], ""),
            block(&[], "notes"),
            block(&[("a", "")], "n"),
            block(&[("a", " lead and trail ")], "n"),
            block(&[("a b", "v")], "kss-notes:\nmore\n"),
            block(&[("x", "y")], "kss-passwords: v1\nlooks like a block\n"),
            block(&[("é", "ü")], "\n\n\n"),
        ] {
            assert!(matches!(parse(&text), Secret::Passwords { .. }), "{text:?}");
            assert_round_trips(&text);
        }
    }

    #[test]
    fn what_cannot_be_read_with_certainty_is_kept_as_it_was() {
        for text in [
            "kss-passwords: v2\npassword.a: b\nkss-notes:\nn",
            "kss-passwords: v1",
            "kss-passwords: v1\n",
            "kss-passwords: v1\npassword.a: b\n",
            "kss-passwords: v1\npassword.a: b\nkss-notes:",
            "kss-passwords: v1\nrandom line\nkss-notes:\nn",
            "kss-passwords: v1\npassword.a b\nkss-notes:\nn",
            "kss-passwords: v1\npassword.a:b\nkss-notes:\nn",
            "kss-passwords: v1\npassword.a: b\npassword.a: c\nkss-notes:\nn",
            "kss-passwords: v1\r\npassword.a: b\r\nkss-notes:\r\nn",
            "kss-passwords:\n",
            "kss-passwords: v1 \npassword.a: b\nkss-notes:\nn",
        ] {
            assert!(
                matches!(parse(text), Secret::Unsupported { .. }),
                "{text:?}"
            );
            assert_round_trips(text);
            assert!(parse(text).add("new", "v").is_err());
            assert!(parse(text).with_notes("x").is_err());
            assert!(parse(text).notes().is_none());
        }
    }

    #[test]
    fn round_trip_holds_for_many_generated_texts() {
        // A small deterministic generator, so there is no new dependency.
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let pieces = [
            "kss-passwords: v1",
            "kss-passwords: v2",
            "kss-notes:",
            "password.a: b",
            "password.b: c d",
            "password.x:",
            "password.: ",
            "plain text",
            "",
            "\r",
            "é",
        ];
        for _ in 0..20_000 {
            let lines = (next() % 7) as usize;
            let mut text = String::new();
            for i in 0..lines {
                text.push_str(pieces[(next() % pieces.len() as u64) as usize]);
                if i + 1 < lines || next() % 2 == 0 {
                    text.push('\n');
                }
            }
            assert_round_trips(&text);
        }
    }

    #[test]
    fn adding_a_password_to_plain_notes_keeps_the_notes_exactly() {
        let notes = "title: x\r\nanything\n  at all  \n";
        let secret = parse(notes).add("github", "s3cret").unwrap();
        assert_eq!(secret.names(), ["github"]);
        assert_eq!(secret.value("github"), Some("s3cret"));
        assert_eq!(secret.notes(), Some(notes));
        assert_eq!(render(&secret), block(&[("github", "s3cret")], notes));
    }

    #[test]
    fn deleting_the_last_password_gives_the_plain_notes_back() {
        let notes = "my notes\n";
        let with = parse(notes).add("a", "1").unwrap();
        let (without, gone) = with.remove("a").unwrap();
        assert_eq!(gone.value, "1");
        assert_eq!(render(&without), notes);
    }

    #[test]
    fn notes_that_start_like_a_block_keep_an_empty_block_in_front() {
        let notes = "kss-passwords: v1\nnot really a block\n";
        let secret = parse("old").add("a", "1").unwrap();
        let (secret, _) = secret.remove("a").unwrap();
        // Setting such notes on plain notes must not turn them into a block.
        let secret = secret.with_notes(notes).unwrap();
        let text = render(&secret);
        assert_eq!(text, block(&[], notes));
        assert_eq!(parse(&text).notes(), Some(notes));
        assert_round_trips(&text);
    }

    #[test]
    fn set_and_remove_change_only_that_password() {
        let text = block(&[("a", "1"), ("b", "2"), ("c", "3")], "notes\n");
        let (secret, old) = parse(&text).set("b", "22").unwrap();
        assert_eq!(old, "2");
        assert_eq!(
            render(&secret),
            block(&[("a", "1"), ("b", "22"), ("c", "3")], "notes\n")
        );
        let (secret, gone) = secret.remove("a").unwrap();
        assert_eq!(gone.name, "a");
        assert_eq!(
            render(&secret),
            block(&[("b", "22"), ("c", "3")], "notes\n")
        );
        assert!(parse(&text).set("nope", "x").is_err());
        assert!(parse(&text).remove("nope").is_err());
    }

    #[test]
    fn a_password_can_be_put_back_where_it_was() {
        let text = block(&[("a", "1"), ("b", "2"), ("c", "3")], "n");
        let at = parse(&text).position("b").unwrap();
        let (without, gone) = parse(&text).remove("b").unwrap();
        let back = without.insert(at, &gone.name, &gone.value).unwrap();
        assert_eq!(render(&back), text);
    }

    #[test]
    fn new_notes_leave_the_passwords_alone() {
        let text = block(&[("a", "1"), ("b", "p:w")], "old notes\n");
        let secret = parse(&text).with_notes("brand new\nnotes").unwrap();
        assert_eq!(
            render(&secret),
            block(&[("a", "1"), ("b", "p:w")], "brand new\nnotes")
        );
    }

    #[test]
    fn names_and_values_are_checked() {
        for bad in ["", " ", " a", "a ", "a:b", "a\nb", "a\tb", &"x".repeat(101)] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
        assert!(check_name("a b").is_ok());
        assert!(check_name(&"x".repeat(100)).is_ok());
        assert!(check_value("").is_err());
        assert!(check_value("a\nb").is_err());
        assert!(check_value("a\rb").is_err());
        assert!(check_value("a: b").is_ok());
        let secret = parse("n").add("a", "1").unwrap();
        assert!(secret.clone().add("a", "2").is_err(), "duplicate name");
        assert!(secret.add("b:c", "2").is_err());
    }

    #[test]
    fn a_secret_with_no_block_has_no_passwords() {
        let secret = parse("just notes");
        assert!(secret.names().is_empty());
        assert_eq!(secret.value("x"), None);
        assert_eq!(secret.notes(), Some("just notes"));
    }
}
