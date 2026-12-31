//! What differs between Linux and macOS, besides the lock triggers (see
//! `lockwatch`): where the agent's socket goes, and how the agent is hardened.

use std::path::PathBuf;

/// A per-user directory no one else can read, for the agent's socket:
/// `XDG_RUNTIME_DIR`, which on Linux is also RAM-backed.
///
/// macOS does not set it, so there the system's per-user temporary directory is
/// used. It is asked of the system rather than read from `TMPDIR`, which can
/// differ between a terminal and an application: all must find the same agent.
pub fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(user_temp_dir)
}

#[cfg(target_os = "macos")]
fn user_temp_dir() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut buffer = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: confstr writes at most `len` bytes into the buffer we own.
    let len = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    // The length counts the closing NUL.
    if len == 0 || len > buffer.len() {
        return None;
    }
    buffer.truncate(len - 1);
    Some(PathBuf::from(std::ffi::OsString::from_vec(buffer)))
}

#[cfg(not(target_os = "macos"))]
fn user_temp_dir() -> Option<PathBuf> {
    None
}

/// Stops other processes reading this one's memory, and core dumps of it.
#[cfg(target_os = "linux")]
pub fn harden_process() {
    let zero: libc::c_ulong = 0;
    // SAFETY: a plain call on this process, no pointers involved.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, zero, zero, zero, zero);
    }
}

/// Stops debuggers attaching to this process, and core dumps of it.
#[cfg(target_os = "macos")]
pub fn harden_process() {
    let none = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: PT_DENY_ATTACH takes no address, and setrlimit only reads the
    // struct we pass.
    unsafe {
        libc::ptrace(libc::PT_DENY_ATTACH, 0, std::ptr::null_mut(), 0);
        libc::setrlimit(libc::RLIMIT_CORE, &none);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn macos_has_a_private_temp_directory_to_use() {
        use std::os::unix::fs::PermissionsExt;
        let dir = user_temp_dir().expect("a per-user temp directory");
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{} is open to others", dir.display());
    }
}
