//! One writer at a time for a store shared through git.
//!
//! While a machine has such a store unlocked it holds a *claim* on it, and the
//! others may read the store but not change it. The claim is a git ref on the
//! store's remote, `refs/kss/writer`, outside the store's history. Taking and
//! releasing it uses `--force-with-lease`, so two machines cannot both get it.
//! It expires when the unlock timer would, so a machine that crashed or could
//! not reach the remote when it locked does not hold the store for good.
//!
//! The store is kept in step around the claim: changes are pulled on unlock
//! (and before a change), and pushed on lock, before the claim is given up, so
//! the next machine to take it finds them. That happens only when the store is
//! a repository of its own whose branch already tracks a remote one: `kss`
//! never pushes or rebases a repository the store merely sits in, and the
//! first push stays yours to make.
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

/// Where the store is pulled from and pushed to: the remote and the branch's
/// name there. `None` if `kss` is not to sync it.
fn upstream(root: &Path) -> Option<(String, String)> {
    let top = say(root, &["rev-parse", "--show-toplevel"])?;
    if std::fs::canonicalize(top).ok()? != std::fs::canonicalize(root).ok()? {
        return None;
    }
    let branch = say(root, &["symbolic-ref", "--short", "HEAD"])?;
    let remote = say(root, &["config", &format!("branch.{branch}.remote")])?;
    let merge = say(root, &["config", &format!("branch.{branch}.merge")])?;
    Some((remote, merge))
}

/// How many commits here the remote does not have, as last heard from it.
fn unpushed(root: &Path) -> u64 {
    say(root, &["rev-list", "--count", "@{upstream}..HEAD"])
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Brings in what the remote has: a fast-forward, or this copy's own commits
/// put on top. A clash leaves the store exactly as it was.
fn pull(root: &Path) -> Result<(), String> {
    let Some((remote, branch)) = upstream(root) else {
        return Ok(());
    };
    if talk(root, &["ls-remote", &remote, &branch])?.is_empty() {
        return Ok(());
    }
    talk(root, &["fetch", "-q", "--no-tags", &remote, &branch])?;
    if say(root, &["merge-base", "--is-ancestor", "FETCH_HEAD", "HEAD"]).is_some() {
        return Ok(());
    }
    talk(root, &["rebase", "-q", "--autostash", "FETCH_HEAD"]).inspect_err(|_| {
        // Also when git was given up on half way.
        let _ = say(root, &["rebase", "--abort"]);
    })?;
    Ok(())
}

/// Sends this copy's commits, first taking in any it lacks.
fn push(root: &Path) -> Result<(), String> {
    let Some((remote, branch)) = upstream(root) else {
        return Ok(());
    };
    if unpushed(root) == 0 {
        return Ok(());
    }
    let refspec = format!("HEAD:{branch}");
    let send = || talk(root, &["push", "-q", &remote, &refspec]).map(drop);
    send().or_else(|_| pull(root).and_then(|()| send()))
}

fn not_pulled(why: &str) -> String {
    format!(
        "warning: could not bring in the remote's changes ({why}). If both copies changed the \
         same secret, `kss git pull --rebase` shows which: keep one and redo the other by hand"
    )
}

fn not_pushed(why: &str) -> String {
    format!(
        "warning: could not push ({why}), so other machines cannot see the changes here yet: \
         they are pushed at the next lock, or with `kss git push`"
    )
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
    let listed = talk(root, &["ls-remote", remote, CLAIM_REF])?;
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
    Ok(Seen { object, machine })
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

/// Looks, and takes or renews the claim if `until` is given and no one else
/// has it. Returns who else has it, and warnings. Pulls and pushes nothing.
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
        (None, mut warnings) => {
            // So that the change is made to the latest of it.
            if warnings.is_empty() {
                warnings.extend(pull(root).err().map(|e| not_pulled(&e)));
            }
            Ok(warnings)
        }
    }
}

/// Call on unlocking until `until`: claims the store, or says who has it, and
/// pulls either way.
pub fn on_unlock(root: &Path, until: u64, take_over: bool) -> Vec<String> {
    if remote(root).is_none() {
        return vec![];
    }
    let me = match this_machine() {
        Ok(me) => me,
        Err(e) => return vec![unchecked(&e)],
    };
    let (holder, mut lines) = check_as(root, &me, Some(until), take_over);
    if lines.is_empty() {
        lines.extend(pull(root).err().map(|e| not_pulled(&e)));
    }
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

/// Whether both this copy and the remote, as last heard from it, have commits
/// the other lacks: a pull that clashed leaves them so.
fn diverged(root: &Path) -> bool {
    unpushed(root) > 0
        && say(root, &["rev-list", "--count", "HEAD..@{upstream}"]).is_some_and(|n| n != "0")
}

/// Why the store cannot be changed here, or what is wrong with keeping it in
/// step, for `kss status` and the window.
pub fn status_line(root: &Path) -> Option<String> {
    if let Some(holder) = holder(root) {
        return Some(read_only(&holder));
    }
    upstream(root)?;
    if diverged(root) {
        return Some(not_pulled("both copies have changes"));
    }
    // While unlocked, changes waiting for the lock are as they should be.
    (unpushed(root) > 0 && unlocked_until(root).is_none()).then(|| {
        "warning: there are changes here that are not pushed: they go at the next lock, or with \
         `kss git push`"
            .to_string()
    })
}

/// Call after committing a change. A machine that has the store unlocked
/// pushes when it locks; one that does not has no lock coming, so push now.
pub fn after_change(root: &Path) -> Option<String> {
    if unlocked_until(root).is_some() {
        return None;
    }
    push(root).err().map(|e| not_pushed(&e))
}

/// Pushes, then gives up `me`'s claim, in that order: the next machine to take
/// the store must find the changes there. Nothing is pushed while another
/// machine holds it.
fn release_as(root: &Path, me: &Machine) -> Vec<String> {
    let Some(remote) = remote(root) else {
        return vec![];
    };
    let held = |why: String| {
        format!(
            "warning: could not tell the remote this store is locked ({why}); other machines \
             stay read-only until the unlock would have run out"
        )
    };
    let seen = match look(root, &remote) {
        Ok(seen) => seen,
        Err(e) => {
            let mut lines = vec![held(e.clone())];
            if unpushed(root) > 0 {
                lines.push(not_pushed(&e));
            }
            return lines;
        }
    };
    if seen.other(me).is_some() {
        return vec![];
    }
    let mut lines: Vec<String> = push(root)
        .err()
        .map(|e| not_pushed(&e))
        .into_iter()
        .collect();
    if seen.machine.is_some() {
        if let Err(e) = swap(root, &remote, seen.object.as_deref(), "") {
            lines.push(held(e));
        }
    }
    lines
}

/// Call on locking. Returns what the user should know.
pub fn release(root: &Path) -> Vec<String> {
    if remote(root).is_none() {
        return vec![];
    }
    match this_machine() {
        Ok(me) => release_as(root, &me),
        Err(e) => vec![not_pushed(&e)],
    }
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
        assert!(release_as(&b, &linux).is_empty());
        assert!(check_as(&b, &linux, None, false).0.is_some());
        assert!(release_as(&a, &mac).is_empty());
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

    fn commit(dir: &Path, name: &str, text: &str) {
        std::fs::write(dir.join(name), text).unwrap();
        run(dir, &["add", name]);
        run(dir, &["commit", "-q", "-m", name]);
    }

    /// Gives the second clone an identity, as a machine that commits has.
    fn identify(dir: &Path) {
        for (k, v) in [
            ("user.name", "t"),
            ("user.email", "t@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            run(dir, &["config", k, v]);
        }
    }

    #[test]
    fn what_one_machine_pushes_on_locking_the_other_pulls() {
        let (_dir, a, b) = shared();
        identify(&b);
        let mac = machine("mac");
        check_as(&a, &mac, later(), false);
        commit(&a, "one.age", "1");
        assert!(release_as(&a, &mac).is_empty());
        assert_eq!(unpushed(&a), 0);
        // The other has a commit of its own, made offline: both are kept.
        commit(&b, "two.age", "2");
        pull(&b).unwrap();
        assert!(b.join("one.age").is_file() && b.join("two.age").is_file());
        push(&b).unwrap();
        pull(&a).unwrap();
        assert!(a.join("two.age").is_file());
    }

    #[test]
    fn a_clash_is_reported_and_leaves_the_store_as_it_was() {
        let (_dir, a, b) = shared();
        identify(&b);
        commit(&a, "one.age", "mac's");
        push(&a).unwrap();
        commit(&b, "one.age", "linux's");
        assert!(pull(&b).is_err());
        assert!(diverged(&b));
        assert!(push(&b).is_err());
        assert_eq!(
            std::fs::read_to_string(b.join("one.age")).unwrap(),
            "linux's"
        );
        assert_eq!(say(&b, &["status", "--porcelain"]).unwrap(), "");
        assert!(
            say(&b, &["symbolic-ref", "HEAD"]).is_some(),
            "no rebase left"
        );
    }

    #[test]
    fn a_repository_the_store_only_sits_in_is_never_synced() {
        let (_dir, a, _b) = shared();
        let store = a.join("secrets");
        std::fs::create_dir(&store).unwrap();
        commit(&a, "work.txt", "not the store's to push");
        assert_eq!(upstream(&store), None);
        push(&store).unwrap();
        assert_eq!(unpushed(&a), 1);
    }

    #[test]
    fn nothing_is_pushed_before_the_first_push_is_made() {
        let (_dir, a, _b) = shared();
        run(&a, &["branch", "--unset-upstream"]);
        assert_eq!(upstream(&a), None);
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
