//! One writer at a time for a store shared through git.
//!
//! While a machine has such a store unlocked it holds a *claim* on it, and the
//! others may read the store but not change it. The claim is a git ref on the
//! store's remote, `refs/kss/writer`, outside the store's history. Taking and
//! releasing it uses `--force-with-lease`, so two machines cannot both get it.
//! It expires when the unlock timer would, so a machine that crashed or could
//! not reach the remote when it locked does not hold the store for good.
//!
//! This guards against mistakes, not against anyone: plain `git`, or a `kss`
//! from before claims, takes no notice. When the remote cannot be reached the
//! change is allowed, with a warning. A store with no remote has no claims.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLAIM_REF: &str = "refs/kss/writer";
/// How long any one exchange with the remote may take.
const PATIENCE: Duration = Duration::from_secs(10);

/// This machine, as a claim names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub host: String,
}

/// Who holds the store, and for how much longer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub host: String,
    pub left: Duration,
}

/// What the remote says.
struct Seen {
    /// The claim ref's object, needed to replace or remove it.
    object: Option<String>,
    /// The machine whose unexpired claim it is.
    machine: Option<(Machine, u64)>,
    /// Whether the remote has commits that this copy lacks.
    ahead: bool,
}

impl Seen {
    /// The claim of a machine other than `me`.
    fn other(&self, me: &Machine) -> Option<Holder> {
        let (machine, until) = self.machine.as_ref()?;
        (machine.id != me.id).then(|| Holder {
            host: machine.host.clone(),
            left: Duration::from_secs(until.saturating_sub(now())),
        })
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// This machine: a random name kept in the config directory, made when first
/// needed, and the host name to show people.
fn this_machine() -> Result<Machine, String> {
    let file = crate::crypto::config_dir()
        .ok_or("cannot find your config directory")?
        .join("keepsecretssafe/machine");
    let id = match std::fs::read_to_string(&file) {
        Ok(id) if !id.trim().is_empty() => id.trim().to_string(),
        _ => {
            let mut bytes = [0u8; 16];
            std::fs::File::open("/dev/urandom")
                .and_then(|mut f| f.read_exact(&mut bytes))
                .map_err(|e| format!("cannot name this machine: {e}"))?;
            let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            crate::store::write_atomic(&file, id.as_bytes(), 0o600)?;
            id
        }
    };
    let mut name = [0u8; 256];
    // SAFETY: gethostname writes at most `len` bytes into the buffer we own.
    let got = unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) };
    let host = if got == 0 {
        String::from_utf8_lossy(name.split(|b| *b == 0).next().unwrap_or_default()).into_owned()
    } else {
        "another machine".to_string()
    };
    Ok(Machine { id, host })
}

// ---- git ------------------------------------------------------------------

fn git(root: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(root);
    command
}

/// The trimmed output of a git command that succeeded.
fn say(root: &Path, args: &[&str]) -> Option<String> {
    let out = git(root)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The remote a shared store is kept in step with: the current branch's, else
/// `origin`, else the first. `None` for a store that is not shared.
fn remote(root: &Path) -> Option<String> {
    if !crate::git::is_repo(root) {
        return None;
    }
    let remotes = say(root, &["remote"])?;
    let branch = say(root, &["symbolic-ref", "--short", "HEAD"]);
    let tracked = branch.and_then(|b| say(root, &["config", &format!("branch.{b}.remote")]));
    let all: Vec<&str> = remotes.lines().collect();
    tracked
        .filter(|t| all.contains(&t.as_str()))
        .or_else(|| all.contains(&"origin").then(|| "origin".to_string()))
        .or_else(|| all.first().map(|r| r.to_string()))
}

/// Runs a git command that talks to the remote. It never stops to ask for
/// anything, and is given up on after `PATIENCE`.
fn talk(root: &Path, args: &[&str]) -> Result<String, String> {
    let ssh = std::env::var("GIT_SSH_COMMAND")
        .ok()
        .or_else(|| say(root, &["config", "core.sshCommand"]))
        .unwrap_or_else(|| "ssh".to_string());
    let mut child = git(root)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env(
            "GIT_SSH_COMMAND",
            format!("{ssh} -o BatchMode=yes -o ConnectTimeout=5"),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run git: {e}"))?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < PATIENCE => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the remote did not answer".to_string());
            }
        }
    };
    // What these commands print is far smaller than a pipe's buffer.
    let (mut out, mut err) = (String::new(), String::new());
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_string(&mut out);
    }
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut err);
    }
    if status.success() {
        Ok(out)
    } else {
        Err(err
            .trim()
            .lines()
            .next()
            .unwrap_or("git failed")
            .to_string())
    }
}

/// The machine and expiry a claim's message names.
fn parse(message: &str) -> Option<(Machine, u64)> {
    let field = |name: &str| {
        message
            .lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    };
    let machine = Machine {
        id: field("machine")?.to_string(),
        host: field("host")?.chars().filter(|c| !c.is_control()).collect(),
    };
    Some((machine, field("until")?.parse().ok()?))
}

fn look(root: &Path, remote: &str) -> Result<Seen, String> {
    let branch = say(root, &["symbolic-ref", "HEAD"]).unwrap_or_default();
    let listed = talk(root, &["ls-remote", remote, CLAIM_REF, &branch])?;
    let object_of = |name: &str| {
        listed.lines().find_map(|line| {
            let (object, found) = line.split_once('\t')?;
            (found == name).then(|| object.to_string())
        })
    };
    let object = object_of(CLAIM_REF);
    let machine = match &object {
        Some(object) => {
            talk(root, &["fetch", "-q", "--no-tags", remote, CLAIM_REF])?;
            say(root, &["cat-file", "commit", object])
                .and_then(|text| parse(&text))
                .filter(|(_, until)| *until > now())
        }
        None => None,
    };
    let ahead = object_of(&branch).is_some_and(|theirs| {
        say(root, &["merge-base", "--is-ancestor", &theirs, "HEAD"]).is_none()
    });
    Ok(Seen {
        object,
        machine,
        ahead,
    })
}

/// Moves the claim ref from `old` to `new` (empty to remove it), only if it is
/// still `old`.
fn swap(root: &Path, remote: &str, old: Option<&str>, new: &str) -> Result<(), String> {
    let lease = format!("--force-with-lease={CLAIM_REF}:{}", old.unwrap_or(""));
    let refspec = format!("{new}:{CLAIM_REF}");
    talk(
        root,
        &["push", "-q", "--no-verify", &lease, remote, &refspec],
    )
    .map(drop)
}

/// Puts `me`'s claim, good until `until`, in place of `old`.
fn put(
    root: &Path,
    remote: &str,
    old: Option<&str>,
    me: &Machine,
    until: u64,
) -> Result<(), String> {
    let tree = say(root, &["mktree"]).ok_or("git mktree failed")?;
    let message = format!(
        "kss writer\n\nmachine: {}\nhost: {}\nuntil: {until}\n",
        me.id, me.host
    );
    let out = git(root)
        .args(["commit-tree", &tree, "-m", &message])
        .env("GIT_AUTHOR_NAME", "kss")
        .env("GIT_AUTHOR_EMAIL", "kss@localhost")
        .env("GIT_COMMITTER_NAME", "kss")
        .env("GIT_COMMITTER_EMAIL", "kss@localhost")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err("git commit-tree failed".to_string());
    }
    let commit = String::from_utf8_lossy(&out.stdout).trim().to_string();
    swap(root, remote, old, &commit)
}

// ---- what the rest of kss asks --------------------------------------------

/// Why the store cannot be changed here.
fn read_only(holder: &Holder) -> String {
    format!(
        "read-only: {} has this store unlocked, for up to {} more. It can be changed here once \
         that machine locks (if it is lost or stuck: `kss lock`, then `kss unlock --take-over`)",
        holder.host,
        crate::agent::human(holder.left)
    )
}

fn unchecked(why: &str) -> String {
    format!(
        "warning: could not check whether another machine has this store unlocked ({why}); \
         changes made on both will have to be sorted out by hand"
    )
}

const BEHIND: &str =
    "warning: the remote has changes this copy does not: `kss git pull` before changing more";

/// Looks, and takes or renews the claim if `until` is given and no one else
/// has it. Returns who else has it, and warnings.
fn check_as(
    root: &Path,
    me: &Machine,
    until: Option<u64>,
    take_over: bool,
) -> (Option<Holder>, Vec<String>) {
    let Some(remote) = remote(root) else {
        return (None, vec![]);
    };
    let mut seen = match look(root, &remote) {
        Ok(seen) => seen,
        Err(e) => return (None, vec![unchecked(&e)]),
    };
    let mut warnings = Vec::new();
    if let Some(until) = until {
        if take_over || seen.other(me).is_none() {
            if let Err(e) = put(root, &remote, seen.object.as_deref(), me, until) {
                // Someone else may have taken it between the look and now.
                match look(root, &remote) {
                    Ok(again) if again.other(me).is_some() => seen = again,
                    _ => warnings.push(unchecked(&e)),
                }
            } else {
                seen.machine = None;
            }
        }
    }
    if seen.ahead {
        warnings.push(BEHIND.to_string());
    }
    (seen.other(me), warnings)
}

/// When this machine's unlock of the store at `root` runs out, if it has one.
fn unlocked_until(root: &Path) -> Option<u64> {
    let public = crate::crypto::recipient(root).ok()?.to_string();
    let left = crate::agent::remaining()?;
    crate::agent::holds(&public).then(|| now() + left.as_secs())
}

/// Call before changing the store: an error if another machine has it
/// unlocked, else any warnings to show.
pub fn ensure_writable(root: &Path) -> Result<Vec<String>, String> {
    if remote(root).is_none() {
        return Ok(vec![]);
    }
    // A machine that has it unlocked holds the claim: take it now if the
    // one that had it has locked since.
    match check_as(root, &this_machine()?, unlocked_until(root), false) {
        (Some(holder), _) => Err(read_only(&holder)),
        (None, warnings) => Ok(warnings),
    }
}

/// Call on unlocking until `until`: claims the store, or says who has it.
pub fn on_unlock(root: &Path, until: u64, take_over: bool) -> Vec<String> {
    if remote(root).is_none() {
        return vec![];
    }
    let me = match this_machine() {
        Ok(me) => me,
        Err(e) => return vec![unchecked(&e)],
    };
    let (holder, mut lines) = check_as(root, &me, Some(until), take_over);
    if let Some(holder) = holder {
        lines.insert(0, read_only(&holder));
    }
    lines
}

/// Who else has the store unlocked, if anyone, for showing. Changes nothing.
pub fn holder(root: &Path) -> Option<Holder> {
    remote(root)?;
    check_as(root, &this_machine().ok()?, None, false).0
}

/// Why the store cannot be changed here, if it cannot.
pub fn status_line(root: &Path) -> Option<String> {
    holder(root).map(|h| read_only(&h))
}

/// Gives up `me`'s claim, if it holds one.
fn release_as(root: &Path, me: &Machine) -> Result<(), String> {
    let Some(remote) = remote(root) else {
        return Ok(());
    };
    let seen = look(root, &remote)?;
    match &seen.machine {
        Some((machine, _)) if machine.id == me.id => {
            swap(root, &remote, seen.object.as_deref(), "")
        }
        _ => Ok(()),
    }
}

/// Call on locking. Returns what the user should know.
pub fn release(root: &Path) -> Vec<String> {
    if remote(root).is_none() {
        return vec![];
    }
    let mut lines = Vec::new();
    if let Err(e) = this_machine().and_then(|me| release_as(root, &me)) {
        lines.push(format!(
            "warning: could not tell the remote this store is locked ({e}); other machines stay \
             read-only until the unlock would have run out"
        ));
    }
    let unpushed = say(root, &["rev-list", "--count", "@{upstream}..HEAD"]);
    if unpushed.is_some_and(|n| n != "0") {
        lines.push(
            "warning: there are changes here that are not pushed, so other machines cannot see \
             them: `kss git push`"
                .to_string(),
        );
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn run(dir: &Path, args: &[&str]) {
        let status = git(dir).args(args).status().unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// A remote and two clones of it, as two machines sharing a store have.
    fn shared() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let [origin, a, b] = ["origin", "a", "b"].map(|n| dir.path().join(n));
        run(
            dir.path(),
            &["init", "-q", "--bare", "-b", "main", "origin"],
        );
        run(dir.path(), &["clone", "-q", "origin", "a"]);
        for (k, v) in [
            ("user.name", "t"),
            ("user.email", "t@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            run(&a, &["config", k, v]);
        }
        run(&a, &["commit", "-q", "--allow-empty", "-m", "first"]);
        run(&a, &["push", "-q", "-u", "origin", "HEAD:main"]);
        run(dir.path(), &["clone", "-q", "origin", "b"]);
        assert!(origin.is_dir());
        (dir, a, b)
    }

    fn machine(name: &str) -> Machine {
        Machine {
            id: name.to_string(),
            host: format!("{name}-host"),
        }
    }

    fn later() -> Option<u64> {
        Some(now() + 600)
    }

    #[test]
    fn one_machine_at_a_time_holds_a_shared_store() {
        let (_dir, a, b) = shared();
        let (mac, linux) = (machine("mac"), machine("linux"));
        assert_eq!(check_as(&a, &mac, later(), false), (None, vec![]));
        // The holder may carry on; the other is told who has it.
        assert_eq!(check_as(&a, &mac, later(), false).0, None);
        let holder = check_as(&b, &linux, later(), false).0.unwrap();
        assert_eq!(holder.host, "mac-host");
        assert!(holder.left > Duration::from_secs(590));
        // Looking or unlocking does not take it from them, and neither does
        // releasing what you do not hold.
        release_as(&b, &linux).unwrap();
        assert!(check_as(&b, &linux, None, false).0.is_some());
        release_as(&a, &mac).unwrap();
        assert_eq!(check_as(&b, &linux, later(), false).0, None);
        assert_eq!(
            check_as(&a, &mac, None, false).0.unwrap().host,
            "linux-host"
        );
    }

    #[test]
    fn a_claim_runs_out_and_can_be_taken_over() {
        let (_dir, a, b) = shared();
        let (mac, linux) = (machine("mac"), machine("linux"));
        check_as(&a, &mac, Some(now() - 1), false);
        assert_eq!(check_as(&b, &linux, None, false).0, None, "expired");
        check_as(&a, &mac, later(), false);
        assert_eq!(check_as(&b, &linux, later(), true).0, None, "taken over");
        assert!(check_as(&a, &mac, None, false).0.is_some());
    }

    #[test]
    fn a_copy_that_is_behind_is_told_to_pull() {
        let (_dir, a, b) = shared();
        run(&a, &["commit", "-q", "--allow-empty", "-m", "second"]);
        run(&a, &["push", "-q"]);
        let (_, warnings) = check_as(&b, &machine("linux"), None, false);
        assert_eq!(warnings, [BEHIND]);
    }

    #[test]
    fn an_unreachable_remote_warns_and_a_store_without_one_is_left_alone() {
        let (dir, a, _b) = shared();
        std::fs::rename(dir.path().join("origin"), dir.path().join("gone")).unwrap();
        let (holder, warnings) = check_as(&a, &machine("mac"), later(), false);
        assert_eq!(holder, None);
        assert!(warnings[0].contains("could not check"), "{warnings:?}");
        run(&a, &["remote", "remove", "origin"]);
        assert_eq!(ensure_writable(&a), Ok(vec![]));
    }
}
