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
        let (profile_dir, temp_profile) = match switch(cmd, "profile-dir").filter(|d| !d.is_empty()) {
            Some(d) => (PathBuf::from(d), false),
            None => (std::env::temp_dir().join(format!("morph-profile-{}", std::process::id())), true),
        };
        // CEF canonicalizes root_cache_path but not cache_path; on macOS
        // /var -> /private/var then makes the cache "not a child" of the root
        // and CEF silently falls back to an in-memory profile. Resolve it here.
        std::fs::create_dir_all(&profile_dir)
            .map_err(|e| format!("cannot create profile dir {}: {e}", profile_dir.display()))?;
        let profile_dir = std::fs::canonicalize(&profile_dir)
            .map_err(|e| format!("cannot resolve profile dir {}: {e}", profile_dir.display()))?;
        Ok(Self { url, cdp_port, surface, profile_dir, temp_profile })
    }
}
