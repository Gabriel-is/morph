//! Launch configuration, read from the process command line.
//!
//! Switches (all optional):
//!   --url=<url>          page to open (default: about:blank)
//!   --cdp-loopback       also serve CDP on 127.0.0.1 (bearer token; for Playwright)
//!   --headed             show a native window instead of rendering off-screen
//!                        (implied when Morph is opened as an app)
//!   --profile-dir=<dir>  browser profile/cache root (default: the person's own
//!                        for a window they open, else a fresh temp dir; profile.rs)
//!   --import-from=<dir>  first bring over bookmarks and history from another
//!                        Chromium browser's profile folder (import.rs)
//!   --no-restore         start without last time's tabs (session.rs)
//!   --themes             offer Morph's own themes (docs/design/themes.md; not
//!                        finished, so off by default)
//!   --temp-profile       a fresh temp profile for a window too
//!   --insecure-mock-keychain  encrypt a kept profile's secrets with a public key
//!                        instead of one in the Keychain (tests; keychain.rs)

use crate::profile;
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
    /// `--cdp-loopback`: serve CDP on 127.0.0.1 too (token required).
    pub cdp_loopback: bool,
    /// Ask before a new client takes control (S1): always for headed windows,
    /// or with `--approve-clients=ask`.
    pub ask_clients: bool,
    /// `--test-only-approval=allow|deny`: answer the prompt automatically.
    pub test_approval: Option<bool>,
    pub surface: Surface,
    pub profile_dir: PathBuf,
    /// True when Morph made the profile dir itself (and should remove it).
    pub temp_profile: bool,
    /// A Morph is running on this profile: give it the page and exit.
    pub handing_over: bool,
    /// Encrypt saved cookies and passwords with Chromium's public test key:
    /// for temp profiles, and with `--insecure-mock-keychain`.
    pub mock_keychain: bool,
    /// `--import-from=<dir>`: see import.rs.
    pub import_from: Option<PathBuf>,
    /// `--no-restore`: don't bring back last time's tabs.
    pub no_restore: bool,
    /// `--themes`: agents can put one on, and kept ones are worn.
    pub themes: bool,
    /// Test hook (`--test-only-no-keychain-prompt`): where macOS would ask
    /// about the Keychain, act as if the person refused.
    pub no_keychain_prompt: bool,
    /// Test hook (`--test-only-quit-signal`): SIGUSR2 is Cmd-Q.
    pub quit_signal: bool,
    /// Test hook (`--test-only-stuck-windows`): windows ignore being closed.
    pub stuck_windows: bool,
    /// Test hook (`--test-only-app-link=open|stay`): see applinks.rs.
    pub test_app_link: Option<bool>,
    /// Test hook (`--test-only-lists-from=<url>/`): fetch the ad lists there, at once.
    pub test_lists_from: Option<String>,
    /// Test hook (`--test-only-pick-file`): see picker.rs.
    pub test_pick_file: Option<String>,
    /// Test hook (`--test-only-background`, or `MORPH_TEST_BACKGROUND=1`,
    /// which every test sets): windows nobody sees, that never take the focus.
    /// `MORPH_TEST_SHOW=1` shows them.
    pub background: bool,
    /// Orderly-shutdown deadline (`--shutdown-deadline-ms`, default 10 s).
    pub shutdown_deadline: std::time::Duration,
    /// Test hook (`--test-only-stall-shutdown`): the orderly close never finishes.
    pub stall_shutdown: bool,
    /// Stale temp profiles removed at startup.
    pub swept: usize,
    /// `--lifeline-fd=N`: shut down when this inherited pipe hits EOF.
    pub lifeline_fd: Option<i32>,
    /// `--idle-exit=<dur>` (e.g. 30s, 10m, off). Default 10m for off-screen
    /// runs without a lifeline; never for headed windows (Gabe owns those).
    pub idle_exit: Option<std::time::Duration>,
    /// `--cookie-cap-days=N` (default 7, `0` = off): the longest a cookie may
    /// live on a site you haven't kept (tracking design A1).
    pub cookie_cap_days: u32,
    /// `--keep-sites=a.com,b.org`: sites whose cookies keep their lifetime.
    pub keep_sites: Vec<String>,
    /// `--test-only-keep-answer=keep|not-now`: answer "Bring back your tabs?", "Keep me signed in?"
    /// and "Keep this remix?" automatically (an off-screen Morph has no window to ask in).
    pub test_keep_answer: Option<bool>,
}

/// "2s", "10m", "1500ms", "0"/"off" -> duration (None = off).
pub fn parse_duration(v: &str) -> Result<Option<std::time::Duration>, String> {
    let v = v.trim();
    if v.is_empty() || v == "0" || v == "off" {
        return Ok(None);
    }
    let (num, unit) = v.split_at(v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len()));
    let n: u64 = num.parse().map_err(|_| format!("invalid duration: {v}"))?;
    let d = match unit {
        "ms" => std::time::Duration::from_millis(n),
        "" | "s" => std::time::Duration::from_secs(n),
        "m" => std::time::Duration::from_secs(n * 60),
        "h" => std::time::Duration::from_secs(n * 3600),
        _ => return Err(format!("invalid duration unit in {v} (use ms, s, m, h)")),
    };
    Ok(Some(d))
}

/// Short human form of a duration for logs ("2s", "10m").
pub fn human(d: std::time::Duration) -> String {
    let s = d.as_secs();
    if s >= 60 && s % 60 == 0 { format!("{}m", s / 60) } else if s > 0 { format!("{s}s") } else { format!("{}ms", d.as_millis()) }
}

pub const OFFSCREEN_WIDTH: i32 = 1280;
pub const OFFSCREEN_HEIGHT: i32 = 800;

/// `--cdp-port` used to open Chromium's debugging server, which has no auth:
/// anyone on the machine could drive the browser. It is gone for good.
pub const REMOVED_CDP_PORT: &str = "--cdp-port was removed: Chromium's debugging port has no authentication. \
Agents: run morph-mcp (it finds this Morph through its discovery file). \
Playwright and tools: pass --cdp-loopback and connect to the \"loopback\" URL in the discovery file \
with the header \"Authorization: Bearer <token>\". See docs/design/security.md (S1).";

pub fn switch(cmd: &CommandLine, name: &str) -> Option<String> {
    let name = CefString::from(name);
    if cmd.has_switch(Some(&name)) == 0 {
        return None;
    }
    Some(CefString::from(&cmd.switch_value(Some(&name))).to_string())
}

impl Config {
    pub fn from_command_line(cmd: &CommandLine, as_app: bool) -> Result<Self, String> {
        let url = switch(cmd, "url")
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "about:blank".into());
        if switch(cmd, "cdp-port").is_some() || switch(cmd, "remote-debugging-port").is_some() {
            return Err(REMOVED_CDP_PORT.into());
        }
        let cdp_loopback = switch(cmd, "cdp-loopback").is_some();
        let cookie_cap_days = match switch(cmd, "cookie-cap-days") {
            Some(v) => v.parse().map_err(|_| format!("invalid --cookie-cap-days: {v}"))?,
            None => 7,
        };
        let keep_sites = switch(cmd, "keep-sites")
            .map(|v| v.split(',').map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase()).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        let test_approval = match switch(cmd, "test-only-approval").as_deref() {
            None => None,
            Some("allow") => Some(true),
            Some("deny") => Some(false),
            Some(v) => return Err(format!("invalid --test-only-approval: {v} (allow or deny)")),
        };
        let test_keep_answer = match switch(cmd, "test-only-keep-answer").as_deref() {
            None => None,
            Some("keep") => Some(true),
            Some("not-now") => Some(false),
            Some(v) => return Err(format!("invalid --test-only-keep-answer: {v} (keep or not-now)")),
        };
        let surface = if as_app || switch(cmd, "headed").is_some() {
            Surface::Native
        } else {
            Surface::Offscreen
        };
        let ask_clients = match switch(cmd, "approve-clients").as_deref() {
            None => surface == Surface::Native,
            Some("ask") => true,
            Some(v) => return Err(format!("invalid --approve-clients: {v} (only \"ask\"; visible windows always ask)")),
        };
        let shutdown_deadline = match switch(cmd, "shutdown-deadline-ms") {
            Some(v) => std::time::Duration::from_millis(v.parse().map_err(|_| format!("invalid --shutdown-deadline-ms: {v}"))?),
            None => std::time::Duration::from_secs(10),
        };
        let stall_shutdown = switch(cmd, "test-only-stall-shutdown").is_some();
        let swept = sweep_stale_profiles();
        let lifeline_fd = match switch(cmd, "lifeline-fd") {
            Some(v) => Some(v.parse::<i32>().map_err(|_| format!("invalid --lifeline-fd: {v}"))?),
            None => None,
        };
        let idle_exit = match switch(cmd, "idle-exit") {
            Some(v) => parse_duration(&v)?,
            None if surface == Surface::Offscreen && lifeline_fd.is_none() => Some(std::time::Duration::from_secs(600)),
            None => None,
        };
        let given = switch(cmd, "profile-dir").filter(|d| !d.is_empty()).map(PathBuf::from);
        let temp = switch(cmd, "temp-profile").is_some();
        let (profile_dir, temp_profile) = match profile::choose(given, temp, surface == Surface::Native, lifeline_fd.is_some())? {
            profile::Choice::Given(d) => (d, false),
            profile::Choice::Kept => (profile::kept()?, false),
            profile::Choice::Temporary => (fresh_temp_profile()?, true),
        };
        let profile_dir = profile::private(&profile_dir)?;
        profile::refuse_borrowing(&profile_dir, surface == Surface::Native, lifeline_fd.is_some())?;
        let handing_over = !temp_profile && profile::in_use(&profile_dir);
        let mock_keychain = temp_profile || switch(cmd, "insecure-mock-keychain").is_some();
        let no_keychain_prompt = switch(cmd, "test-only-no-keychain-prompt").is_some();
        let no_restore = switch(cmd, "no-restore").is_some();
        let themes = switch(cmd, "themes").is_some();
        let import_from = switch(cmd, "import-from").map(PathBuf::from);
        if import_from.is_some() && temp_profile {
            return Err("--import-from needs a profile that's kept: add --headed, or --profile-dir=<dir>".into());
        }
        if import_from.is_some() && handing_over {
            return Err("Morph is running with this profile; quit it before importing".into());
        }
        let test_lists_from = switch(cmd, "test-only-lists-from");
        let test_pick_file = switch(cmd, "test-only-pick-file");
        let test_app_link = match switch(cmd, "test-only-app-link").as_deref() {
            None => None,
            Some("open") => Some(true),
            Some("stay") => Some(false),
            Some(v) => return Err(format!("invalid --test-only-app-link: {v} (open or stay)")),
        };
        let background = switch(cmd, "test-only-background").is_some() || std::env::var_os("MORPH_TEST_BACKGROUND").is_some();
        let quit_signal = switch(cmd, "test-only-quit-signal").is_some();
        let stuck_windows = switch(cmd, "test-only-stuck-windows").is_some();
        Ok(Self { url, cdp_loopback, ask_clients, test_approval, surface, profile_dir, temp_profile, handing_over, mock_keychain, no_keychain_prompt, import_from, no_restore, themes, test_lists_from, test_pick_file, test_app_link, background, quit_signal, stuck_windows, shutdown_deadline, stall_shutdown, swept, lifeline_fd, idle_exit, cookie_cap_days, keep_sites, test_keep_answer })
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
