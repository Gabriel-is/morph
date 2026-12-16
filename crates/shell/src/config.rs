//! Launch configuration, read from the process command line.
//!
//! Switches (all optional):
//!   --url=<url>          page to open (default: about:blank)
//!   --cdp-port=<port>    remote debugging port (default: 9222)
//!   --headed             show a native window instead of rendering off-screen
//!   --profile-dir=<dir>  browser profile/cache root (default: a fresh temp dir)

use cef::{CefString, CommandLine, ImplCommandLine};
use std::path::PathBuf;

/// How the browser is presented. Off-screen is the default so the shell runs in
/// CI and on headless machines; `Native` opens a real window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Offscreen,
    Native,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub url: String,
    pub cdp_port: u16,
    pub surface: Surface,
    pub profile_dir: PathBuf,
    /// True when Morph made the profile dir itself (and should remove it).
    pub temp_profile: bool,
    /// Orderly-shutdown deadline (`--shutdown-deadline-ms`, default 10 s).
    pub shutdown_deadline: std::time::Duration,
    /// Test hook (`--test-only-stall-shutdown`): the orderly close never finishes.
    pub stall_shutdown: bool,
    /// Stale temp profiles removed at startup.
    pub swept: usize,
}

pub const DEFAULT_CDP_PORT: u16 = 9222;
pub const OFFSCREEN_WIDTH: i32 = 1280;
pub const OFFSCREEN_HEIGHT: i32 = 800;

fn switch(cmd: &CommandLine, name: &str) -> Option<String> {
    let name = CefString::from(name);
    if cmd.has_switch(Some(&name)) == 0 {
        return None;
    }
    Some(CefString::from(&cmd.switch_value(Some(&name))).to_string())
}

impl Config {
    pub fn from_command_line(cmd: &CommandLine) -> Result<Self, String> {
        let url = switch(cmd, "url")
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "about:blank".into());
        let cdp_port = match switch(cmd, "cdp-port") {
            Some(p) => p.parse().map_err(|_| format!("invalid --cdp-port: {p}"))?,
            None => DEFAULT_CDP_PORT,
        };
        let surface = if switch(cmd, "headed").is_some() {
            Surface::Native
        } else {
            Surface::Offscreen
        };
        let shutdown_deadline = match switch(cmd, "shutdown-deadline-ms") {
            Some(v) => std::time::Duration::from_millis(v.parse().map_err(|_| format!("invalid --shutdown-deadline-ms: {v}"))?),
            None => std::time::Duration::from_secs(10),
        };
        let stall_shutdown = switch(cmd, "test-only-stall-shutdown").is_some();
        let swept = sweep_stale_profiles();
        let (profile_dir, temp_profile) = match switch(cmd, "profile-dir").filter(|d| !d.is_empty()) {
            Some(d) => (PathBuf::from(d), false),
            None => (fresh_temp_profile()?, true),
        };
        // CEF canonicalizes root_cache_path but not cache_path; on macOS
        // /var -> /private/var then makes the cache "not a child" of the root
        // and CEF silently falls back to an in-memory profile. Resolve it here.
        std::fs::create_dir_all(&profile_dir)
            .map_err(|e| format!("cannot create profile dir {}: {e}", profile_dir.display()))?;
        let profile_dir = std::fs::canonicalize(&profile_dir)
            .map_err(|e| format!("cannot resolve profile dir {}: {e}", profile_dir.display()))?;
        Ok(Self { url, cdp_port, surface, profile_dir, temp_profile, shutdown_deadline, stall_shutdown, swept })
    }
}

/// A brand-new, owner-only (0700) profile dir with an unguessable name, so a
/// crashed run's cookies are never picked up by a later run.
fn fresh_temp_profile() -> Result<PathBuf, String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    for attempt in 0..16u32 {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let name = format!("morph-profile-{}-{:x}{:x}", std::process::id(), nanos, attempt);
        let dir = std::env::temp_dir().join(name);
        // Created 0700 atomically (no window where it's world-readable).
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("cannot create temp profile: {e}")),
        }
    }
    Err("cannot create a unique temp profile".into())
}

/// Remove `morph-profile-<pid>-*` temp profiles whose process is gone (a
/// crash or SIGKILL skips our own cleanup). Only folders we own, only dead pids.
fn sweep_stale_profiles() -> usize {
    use std::os::unix::fs::MetadataExt;
    let me = std::process::id();
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else { return 0 };
    let mut swept = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(rest) = name.strip_prefix("morph-profile-") else { continue };
        let Some(pid) = rest.split('-').next().and_then(|p| p.parse::<u32>().ok()) else { continue };
        if pid == me {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_dir() || meta.uid() != uid {
            continue;
        }
        // kill(pid, 0) fails with ESRCH when no such process exists.
        // SAFETY: signal 0 only checks for existence.
        let alive = unsafe { libc::kill(pid as libc::pid_t, 0) } == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        if !alive && std::fs::remove_dir_all(entry.path()).is_ok() {
            swept += 1;
        }
    }
    swept
}
