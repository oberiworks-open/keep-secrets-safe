//! `kss unlock`: an agent, like ssh-agent, that holds the unlocked key
//! until a fixed time, then locks (forgets the key and exits). It also
//! locks when the screen locks or the machine sleeps or shuts down (see
//! `lockwatch`).
//!
//! The lock time counts from unlock, not from last use: using the store
//! never extends it. Default 15 minutes; `--timeout`, then `KSS_LOCK_AFTER`,
//! then `lock_after = "…"` in `~/.config/keepsecretssafe/config.toml`.
//!
//! The agent never hands out the key. A client sends an age file and gets
//! the plaintext back, over a socket in `$XDG_RUNTIME_DIR/kss/` (directory
//! 0700, socket 0600; macOS uses its per-user temporary directory, see
//! `platform`). The agent keeps debuggers out and dumps no core and locks the memory that holds the key out of swap. Only those
//! pages are locked, so it fits under the default `RLIMIT_MEMLOCK`; `kss unlock`
//! says so when the system refuses.

use crate::crypto::{ask_and_open_key, decrypt_with, open_key_file, parse_key, Plain};

use age::secrecy::SecretString;
use age::Identity;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

pub const DEFAULT_LOCK_AFTER: Duration = Duration::from_secs(15 * 60);

const OK: u8 = 0;
const ERR: u8 = 1;
const DECRYPT: u8 = b'D';
const STATUS: u8 = b'S';
const LOCK: u8 = b'L';
const PUBLIC: u8 = b'P';
const MEMLOCK: u8 = b'M';
/// The largest message either side accepts.
const MAX_FRAME: usize = 256 << 20;

// ---- durations and settings ---------------------------------------------

/// `90s`, `15m`, `1h`, or a bare number of minutes.
pub fn parse_duration(text: &str) -> Result<Duration, String> {
    let bad = || format!("'{text}': not a duration (like 90s, 15m or 1h)");
    let text = text.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let n: u64 = number.parse().map_err(|_| bad())?;
    let seconds = match unit.trim() {
        "s" | "sec" => n,
        "" | "m" | "min" => n * 60,
        "h" => n * 3600,
        _ => return Err(bad()),
    };
    if seconds == 0 {
        return Err(format!("'{text}': must be more than zero"));
    }
    Ok(Duration::from_secs(seconds))
}

/// The `lock_after` value in a config file's text, if set.
fn lock_after_in(config: &str) -> Option<String> {
    config.lines().find_map(|line| {
        let line = line.trim();
        if line.starts_with('#') {
            return None;
        }
        let (key, value) = line.split_once('=')?;
        (key.trim() == "lock_after").then(|| value.trim().trim_matches('"').to_string())
    })
}

/// How long to stay unlocked: `flag`, else `KSS_LOCK_AFTER`, else the
/// config file, else 15 minutes.
pub fn lock_after(flag: Option<&str>) -> Result<Duration, String> {
    if let Some(flag) = flag {
        return parse_duration(flag).map_err(|e| format!("--timeout {e}"));
    }
    if let Some(env) = std::env::var("KSS_LOCK_AFTER")
        .ok()
        .filter(|v| !v.is_empty())
    {
        return parse_duration(&env).map_err(|e| format!("KSS_LOCK_AFTER {e}"));
    }
    if let Some(file) = crate::crypto::config_dir().map(|d| d.join("keepsecretssafe/config.toml")) {
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Some(value) = lock_after_in(&text) {
                return parse_duration(&value)
                    .map_err(|e| format!("{}: lock_after {e}", file.display()));
            }
        }
    }
    Ok(DEFAULT_LOCK_AFTER)
}

/// `12m 03s`.
pub fn human(d: Duration) -> String {
    let s = d.as_secs();
    match (s / 3600, (s % 3600) / 60, s % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s:02}s"),
        (h, m, _) => format!("{h}h {m:02}m"),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---- the socket and its messages ------------------------------------------

fn socket_path() -> Result<PathBuf, String> {
    let runtime = crate::platform::runtime_dir()
        .ok_or("XDG_RUNTIME_DIR is not set, so there is no private place for the agent's socket")?;
    Ok(runtime.join("kss").join("agent.sock"))
}

/// A Unix socket path must fit in `sun_path` (108 bytes on Linux, 104 on
/// macOS); a longer one makes `bind` fail without saying why.
fn check_socket_path(socket: &Path) -> Result<(), String> {
    const MAX: usize = if cfg!(target_os = "linux") { 107 } else { 103 };
    let len = socket.as_os_str().len();
    if len > MAX {
        return Err(format!(
            "the agent socket path is {len} bytes, over the {MAX} a Unix socket allows: {} (point XDG_RUNTIME_DIR somewhere shorter)",
            socket.display()
        ));
    }
    Ok(())
}

fn write_frame(w: &mut impl Write, tag: u8, payload: &[u8]) -> std::io::Result<()> {
    let len = u32::try_from(payload.len())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "message too large"))?;
    w.write_all(&[tag])?;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(payload)?;
    w.flush()
}

fn read_frame(r: &mut impl Read) -> std::io::Result<(u8, Zeroizing<Vec<u8>>)> {
    let mut head = [0u8; 5];
    r.read_exact(&mut head)?;
    let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len > MAX_FRAME {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "message too large",
        ));
    }
    let mut body = Zeroizing::new(vec![0u8; len]);
    r.read_exact(&mut body)?;
    Ok((head[0], body))
}

// ---- the client side ------------------------------------------------------

fn request(op: u8, payload: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut stream =
        UnixStream::connect(socket_path()?).map_err(|_| "the store is locked".to_string())?;
    write_frame(&mut stream, op, payload).map_err(|e| format!("agent: {e}"))?;
    let (tag, body) = read_frame(&mut stream).map_err(|e| format!("agent: {e}"))?;
    if tag == OK {
        Ok(body)
    } else {
        Err(format!("agent: {}", String::from_utf8_lossy(&body)))
    }
}

/// Whether an agent is answering.
pub fn is_running() -> bool {
    remaining().is_some()
}

/// How long until the agent locks, if one is running.
pub fn remaining() -> Option<Duration> {
    let body = request(STATUS, b"").ok()?;
    let bytes: [u8; 8] = body.as_slice().try_into().ok()?;
    Some(Duration::from_secs(u64::from_be_bytes(bytes)))
}

/// Whether the agent managed to lock the key's memory out of swap, if one is
/// running.
pub fn key_memory_locked() -> Option<bool> {
    request(MEMLOCK, b"")
        .ok()
        .map(|body| body.first() == Some(&1))
}

/// The public keys of the key the agent holds, if one is running.
pub fn public_keys() -> Vec<String> {
    request(PUBLIC, b"")
        .map(|body| {
            String::from_utf8_lossy(&body)
                .lines()
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the agent holds the key for the public key `public`.
pub fn holds(public: &str) -> bool {
    public_keys().iter().any(|k| k == public)
}

/// Decrypts an age file through the agent.
pub fn decrypt(ciphertext: &[u8]) -> Result<Plain, String> {
    request(DECRYPT, ciphertext)
}

/// `kss lock`.
pub fn lock() -> Result<Vec<String>, String> {
    if !is_running() {
        return Ok(vec!["already locked".to_string()]);
    }
    // The reply carries anything the user should know about a shared store.
    let said = request(LOCK, b"")?;
    let mut lines = vec!["locked".to_string()];
    lines.extend(String::from_utf8_lossy(&said).lines().map(str::to_string));
    Ok(lines)
}

/// `kss status`.
pub fn status() -> Result<Vec<String>, String> {
    Ok(vec![match remaining() {
        Some(left) => format!("unlocked; locks in {}", human(left)),
        None => "locked".to_string(),
    }])
}

/// `kss unlock`: ask for the passphrase here, open the store's key, then hand it
/// to a background agent over a pipe (never a file).
pub fn unlock(root: &Path, timeout: Option<&str>, take_over: bool) -> Result<Vec<String>, String> {
    // Fail before asking if there is nothing to unlock.
    check_can_unlock(timeout)?;
    start(root, ask_and_open_key(root)?, timeout, take_over)
}

/// Like `unlock`, with a passphrase the caller already has, for `kssui`.
pub fn unlock_with(
    root: &Path,
    passphrase: SecretString,
    timeout: Option<&str>,
) -> Result<Vec<String>, String> {
    lock_after(timeout)?;
    check_socket_path(&socket_path()?)?;
    let key = open_key_file(root, passphrase)?;
    // A window that unlocks another store means to swap keys, and has the
    // right passphrase for it: so let go of the one held now, once the new
    // passphrase has proved good.
    if is_running() {
        let public = parse_key(&key)?[0].to_public().to_string();
        if holds(&public) {
            return Ok(vec!["already unlocked".to_string()]);
        }
        lock()?;
    }
    start(root, key, timeout, false)
}

fn check_can_unlock(timeout: Option<&str>) -> Result<(), String> {
    lock_after(timeout)?;
    if let Some(left) = remaining() {
        return Err(format!(
            "already unlocked (locks in {}); the agent holds one key at a time, so \
             `kss lock` first to unlock another store or start again",
            human(left)
        ));
    }
    check_socket_path(&socket_path()?)
}

/// The `kss` that runs the agent. From `kss` itself that is this program; from
/// another front end (`kssui`) it is the `kss` beside it, else the one on PATH.
fn agent_program() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| format!("cannot find kss itself: {e}"))?;
    if me.file_stem().is_some_and(|n| n == "kss") {
        return Ok(me);
    }
    let beside = me.with_file_name("kss");
    Ok(if beside.is_file() {
        beside
    } else {
        PathBuf::from("kss")
    })
}

fn start(
    root: &Path,
    text: Zeroizing<String>,
    timeout: Option<&str>,
    take_over: bool,
) -> Result<Vec<String>, String> {
    use std::os::unix::process::CommandExt;
    let after = lock_after(timeout)?;
    parse_key(&text)?;

    let lock_at = now() + after.as_secs();
    let mut command = Command::new(agent_program()?);
    command
        .args(["__agent", "--lock-at", &lock_at.to_string()])
        // So that it can give up its claim on a shared store when it locks.
        .arg("--store")
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        // Only read if the agent fails to start; it writes nothing once serving.
        .stderr(Stdio::piped());
    // Its own session: closing this terminal doesn't take the agent with it.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot start the agent: {e}"))?;
    {
        let mut stdin = child.stdin.take().ok_or("no pipe to the agent")?;
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("cannot hand the key to the agent: {e}"))?;
    } // closes the pipe
    drop(text);

    for _ in 0..50 {
        if is_running() {
            let mut lines = vec![format!("unlocked; locks in {}", human(after))];
            if key_memory_locked() == Some(false) {
                lines.push(NOT_LOCKED.to_string());
            }
            lines.extend(crate::claim::on_unlock(root, lock_at, take_over));
            return Ok(lines);
        }
        if let Ok(Some(status)) = child.try_wait() {
            let mut why = String::new();
            if let Some(mut err) = child.stderr.take() {
                let _ = err.read_to_string(&mut why);
            }
            let why = why.trim();
            return Err(if why.is_empty() {
                format!("the agent stopped ({status})")
            } else {
                format!("the agent stopped ({status}): {why}")
            });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("the agent did not start".to_string())
}

/// What `kss unlock` warns when the system refuses to lock the key's memory.
const NOT_LOCKED: &str = "warning: the system would not lock the key's memory, so it could be \
     written to swap while unlocked (the limit is `ulimit -l`; encrypted swap also covers this)";

// ---- the agent itself -----------------------------------------------------

type Keys = Arc<Mutex<Option<Vec<age::x25519::Identity>>>>;

/// Forgets the key (age zeroizes it on drop), removes the socket, gives up
/// the claim on a shared store, tells `asker` how that went, and exits.
fn shut(keys: &Keys, socket: &Path, root: &Path, asker: Option<&mut UnixStream>) -> ! {
    // Held until the process ends: several things can ask for a lock at once.
    static SHUTTING: Mutex<()> = Mutex::new(());
    let _only = SHUTTING.lock().unwrap_or_else(|p| p.into_inner());
    match keys.lock() {
        Ok(mut k) => *k = None,
        Err(poisoned) => *poisoned.into_inner() = None,
    }
    let _ = std::fs::remove_file(socket);
    let said = crate::claim::release(root);
    if let Some(stream) = asker {
        let _ = write_frame(stream, OK, said.join("\n").as_bytes());
    }
    std::process::exit(0)
}

/// One request. Returns whether to lock afterwards.
fn handle(stream: &mut UnixStream, keys: &Keys, lock_at: u64, locked: bool) -> bool {
    let Ok((op, body)) = read_frame(stream) else {
        return false;
    };
    if now() >= lock_at {
        let _ = write_frame(stream, ERR, b"the store is locked");
        return true;
    }
    match op {
        DECRYPT => {
            let guard = keys.lock().unwrap_or_else(|p| p.into_inner());
            let reply = match guard.as_ref() {
                None => Err("the store is locked".to_string()),
                Some(ids) => decrypt_with(ids.iter().map(|i| i as &dyn Identity), &body),
            };
            drop(guard);
            let _ = match reply {
                Ok(plain) => write_frame(stream, OK, &plain),
                Err(e) => write_frame(stream, ERR, e.as_bytes()),
            };
            false
        }
        MEMLOCK => {
            let _ = write_frame(stream, OK, &[u8::from(locked)]);
            false
        }
        PUBLIC => {
            let guard = keys.lock().unwrap_or_else(|p| p.into_inner());
            let list: Vec<String> = guard
                .iter()
                .flatten()
                .map(|i| i.to_public().to_string())
                .collect();
            drop(guard);
            let _ = write_frame(stream, OK, list.join("\n").as_bytes());
            false
        }
        STATUS => {
            let left = lock_at.saturating_sub(now());
            let _ = write_frame(stream, OK, &left.to_be_bytes());
            false
        }
        // Answered by `shut`, once it is done.
        LOCK => true,
        _ => {
            let _ = write_frame(stream, ERR, b"unknown request");
            false
        }
    }
}

/// `kss __agent --lock-at T`, started by `kss unlock`: reads the key from
/// stdin and serves until `T` (seconds since the epoch) or `kss lock`.
/// The agent's stderr goes back to `kss unlock`, which shows it if startup fails.
fn fail(why: &str) -> ExitCode {
    let _ = writeln!(std::io::stderr(), "{why}");
    ExitCode::FAILURE
}

/// Locks the pages holding `len` bytes at `ptr` into memory, so they are never
/// written to swap. Whole pages, so a little else on them is locked too.
/// Whether it worked: a limit lower than that is refused.
fn lock_pages(ptr: *const u8, len: usize) -> bool {
    // SAFETY: sysconf and mlock take no pointers they would write through; mlock
    // only pins the pages, and ours are mapped.
    unsafe {
        let page = libc::sysconf(libc::_SC_PAGESIZE).max(4096) as usize;
        let start = ptr as usize & !(page - 1);
        let end = (ptr as usize + len + page - 1) & !(page - 1);
        libc::mlock(start as *const libc::c_void, end - start) == 0
    }
}

pub fn serve(lock_at: u64, root: &Path) -> ExitCode {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    crate::platform::harden_process();
    // SAFETY: a plain libc call on this process, no pointers involved.
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
    }
    // The key's text is read into memory that is locked first, so it is never
    // on a page that could be written to swap. The key file's text is far
    // under this size, so the buffer is not moved.
    let mut text = Zeroizing::new(String::with_capacity(1024));
    let mut locked = lock_pages(text.as_ptr(), text.capacity());
    if std::io::stdin().read_to_string(&mut text).is_err() {
        return fail("cannot read the key from stdin");
    }
    let ids = match parse_key(&text) {
        Ok(ids) => ids,
        Err(e) => return fail(&e),
    };
    drop(text);
    // And the parsed key. Best effort: a refusal is reported to `kss unlock`
    // and the agent still works.
    locked &= lock_pages(
        ids.as_ptr().cast(),
        std::mem::size_of_val(ids.as_slice()).max(1),
    );
    let keys: Keys = Arc::new(Mutex::new(Some(ids)));

    let socket = match socket_path() {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    if let Err(e) = check_socket_path(&socket) {
        return fail(&e);
    }
    let Some(dir) = socket.parent() else {
        return fail("the socket path has no directory");
    };
    if let Err(e) = std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
    {
        return fail(&format!("cannot create {}: {e}", dir.display()));
    }
    // A socket left by an agent that was killed: nothing answers it.
    if socket.exists() && UnixStream::connect(&socket).is_err() {
        let _ = std::fs::remove_file(&socket);
    }
    let listener = match UnixListener::bind(&socket) {
        Ok(l) => l,
        Err(e) => return fail(&format!("cannot listen on {}: {e}", socket.display())),
    };
    let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600));

    // Lock on time, by the wall clock, so time asleep (suspend) counts.
    {
        let keys = keys.clone();
        let socket = socket.clone();
        let root = root.to_path_buf();
        std::thread::spawn(move || {
            while now() < lock_at {
                std::thread::sleep(Duration::from_secs(1));
            }
            shut(&keys, &socket, &root, None);
        });
    }

    // Lock when the screen locks, or the machine sleeps or shuts down.
    {
        let keys = keys.clone();
        let socket = socket.clone();
        let root = root.to_path_buf();
        crate::lockwatch::spawn(Arc::new(move || shut(&keys, &socket, &root, None)));
    }

    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
        if handle(&mut stream, &keys, lock_at, locked) {
            shut(&keys, &socket, root, Some(&mut stream));
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_front_end_that_is_not_kss_starts_the_agent_through_kss() {
        // The test binary is not called `kss` and has no `kss` beside it.
        assert_eq!(agent_program().unwrap(), PathBuf::from("kss"));
    }

    #[test]
    fn a_small_buffer_can_be_locked_under_the_default_limit() {
        // Only meaningful where the limit allows a page; a container may forbid it.
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: fills the struct we pass.
        unsafe { libc::getrlimit(libc::RLIMIT_MEMLOCK, &mut limit) };
        if limit.rlim_cur < 64 * 1024 {
            return;
        }
        let buffer = [0u8; 100];
        assert!(lock_pages(buffer.as_ptr(), buffer.len()));
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("90s").unwrap(), Duration::from_secs(90));
        assert_eq!(parse_duration("15m").unwrap(), Duration::from_secs(900));
        assert_eq!(parse_duration("15").unwrap(), Duration::from_secs(900));
        assert_eq!(parse_duration("1h").unwrap(), Duration::from_secs(3600));
        assert!(parse_duration("0m").is_err());
        assert!(parse_duration("soon").is_err());
        assert!(parse_duration("5d").is_err());
    }

    #[test]
    fn config_file_value() {
        let text = "# kss\n# lock_after = \"1h\"\nlock_after = \"30m\"\n";
        assert_eq!(lock_after_in(text).as_deref(), Some("30m"));
        assert_eq!(lock_after_in("other = 1\n"), None);
    }

    #[test]
    fn long_socket_paths_are_refused_with_a_reason() {
        assert!(check_socket_path(Path::new("/run/user/1000/kss/agent.sock")).is_ok());
        let long = format!("/tmp/{}/kss/agent.sock", "x".repeat(120));
        let err = check_socket_path(Path::new(&long)).unwrap_err();
        assert!(err.contains("XDG_RUNTIME_DIR"), "{err}");
    }

    #[test]
    fn human_durations() {
        assert_eq!(human(Duration::from_secs(45)), "45s");
        assert_eq!(human(Duration::from_secs(723)), "12m 03s");
        assert_eq!(human(Duration::from_secs(3900)), "1h 05m");
    }

    #[test]
    fn frames_round_trip_and_refuse_huge_ones() {
        let mut wire = Vec::new();
        write_frame(&mut wire, DECRYPT, b"age bytes").unwrap();
        let (tag, body) = read_frame(&mut wire.as_slice()).unwrap();
        assert_eq!(tag, DECRYPT);
        assert_eq!(&body[..], b"age bytes");

        let mut huge = vec![DECRYPT];
        huge.extend_from_slice(&u32::MAX.to_be_bytes());
        assert!(read_frame(&mut huge.as_slice()).is_err());
    }
}
