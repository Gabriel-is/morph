//! Runtime directory + discovery files (docs/design/security.md, bite 3).
//!
//! `~/Library/Application Support/Morph/run/` (or `$MORPH_RUNTIME_DIR`) must
//! be ours and 0700, or we refuse. Each instance writes `<pid>.json` (0600,
//! created exclusively, never through a symlink) holding its socket path and a
//! per-launch 256-bit token. The token is never put in argv, env or logs.
//! Entries for dead pids are swept at startup.

use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static DISCOVERY: OnceLock<PathBuf> = OnceLock::new();
static TOKEN: OnceLock<String> = OnceLock::new();

pub fn token() -> Option<&'static str> {
    TOKEN.get().map(String::as_str)
}

/// The runtime dir, created 0700 if missing; refused if owned by someone else
/// or readable by others.
pub fn dir() -> Result<PathBuf, String> {
    let dir = match std::env::var_os("MORPH_RUNTIME_DIR") {
        Some(d) => PathBuf::from(d),
        None => {
            let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
            PathBuf::from(home).join("Library/Application Support/Morph/run")
        }
    };
    let mut builder = std::fs::DirBuilder::new();
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true);
    builder.create(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let meta = std::fs::symlink_metadata(&dir).map_err(|e| e.to_string())?;
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    if !meta.is_dir() || meta.uid() != uid {
        return Err(format!("{} is not a directory owned by you; refusing", dir.display()));
    }
    if meta.permissions().mode() & 0o077 != 0 {
        return Err(format!("{} is accessible to other users (mode {:o}); refusing", dir.display(), meta.permissions().mode() & 0o777));
    }
    Ok(dir)
}

/// Remove `<pid>.json` / `<pid>.sock` whose process is gone.
pub fn sweep(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut swept = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".json").or_else(|| name.strip_suffix(".sock")).or_else(|| name.strip_suffix(".sock.new")) else { continue };
        let Ok(pid) = stem.parse::<i32>() else { continue };
        // SAFETY: signal 0 only checks existence.
        let alive = unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        if !alive && std::fs::remove_file(e.path()).is_ok() {
            swept += 1;
        }
    }
    swept
}

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    // SAFETY: getentropy fills up to 256 bytes into our buffer.
    if unsafe { libc::getentropy(bytes.as_mut_ptr().cast(), bytes.len()) } != 0 {
        return Err("getentropy failed".into());
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Write this instance's discovery file. Generates the token.
/// `loopback` is the `--cdp-loopback` WebSocket URL, if enabled.
/// `sandbox` is false only with `--no-sandbox`.
pub fn publish(dir: &Path, socket: &Path, surface: &str, profile: &Path, loopback: Option<&str>, sandbox: bool) -> Result<(), String> {
    let token = new_token()?;
    let pid = std::process::id();
    let path = dir.join(format!("{pid}.json"));
    // A file for *our* pid can only be stale (a crashed earlier process whose
    // pid we reused). It's our dir, so replace it rather than refuse to start.
    let _ = std::fs::remove_file(&path);
    let started = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let loopback = loopback.map(|u| format!(",\"loopback\":{}", json_str(u))).unwrap_or_default();
    let body = format!(
        "{{\"pid\":{pid},\"socket\":{},\"token\":\"{token}\",\"surface\":\"{surface}\",\"profile\":{},\"started\":{started},\"sandbox\":{sandbox}{loopback}}}\n",
        json_str(&socket.to_string_lossy()),
        json_str(&profile.to_string_lossy()),
    );
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true) // O_EXCL
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    let _ = TOKEN.set(token);
    let _ = DISCOVERY.set(path);
    Ok(())
}

/// Remove our discovery file (normal shutdown and hard exits).
pub fn cleanup() {
    if let Some(p) = DISCOVERY.get() {
        let _ = std::fs::remove_file(p);
    }
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Constant-time comparison for the auth token.
pub fn token_matches(given: &str) -> bool {
    let Some(want) = token() else { return false };
    let (a, b) = (want.as_bytes(), given.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// macOS limits unix socket paths to 104 bytes (sun_path). If the default
/// location is too long (long HOME or $MORPH_RUNTIME_DIR), use a short
/// per-user dir, /tmp/morph-<uid>, with the same owner and 0700 checks.
pub fn socket_path(run_dir: &Path, pid: u32) -> Result<PathBuf, String> {
    let default = run_dir.join(format!("{pid}.sock"));
    if default.as_os_str().len() <= crate::cdp_socket::MAX_PATH {
        return Ok(default);
    }
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    let short = PathBuf::from(format!("/tmp/morph-{uid}"));
    let mut builder = std::fs::DirBuilder::new();
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    let _ = builder.create(&short);
    let meta = std::fs::symlink_metadata(&short).map_err(|e| format!("{}: {e}", short.display()))?;
    if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & 0o077 != 0 {
        return Err(format!("{} is not a private directory owned by you; refusing", short.display()));
    }
    let p = short.join(format!("{pid}.sock"));
    if p.as_os_str().len() > crate::cdp_socket::MAX_PATH {
        return Err(format!("socket path {} is too long", p.display()));
    }
    Ok(p)
}
