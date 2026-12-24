//! Which profile a launch uses (docs/design/daily-driver.md, decision 1).
//!
//! A window a person opens keeps its profile, in `<config dir>/Profile`.
//! Everything else gets a temporary one, removed on exit: off-screen runs,
//! and windows started by a program holding a lifeline (`morph-mcp --launch`).
//! That program controls its Morph without being asked, so it must not be
//! handed the person's signed-in profile just by asking for a window.

use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    /// `--profile-dir`
    Given(PathBuf),
    /// The person's own profile.
    Kept,
    Temporary,
}

pub fn choose(given: Option<PathBuf>, temp: bool, headed: bool, lifeline: bool) -> Result<Choice, String> {
    match given {
        Some(_) if temp => Err("--profile-dir and --temp-profile can't be used together".into()),
        Some(d) => Ok(Choice::Given(d)),
        None if headed && !lifeline && !temp => Ok(Choice::Kept),
        None => Ok(Choice::Temporary),
    }
}

/// Was Morph opened as an app (Finder, Dock, `open`, a clicked link)? The
/// bundle's Info.plist sets the mark for those launches only. It's cleared
/// here, so nothing Morph starts inherits it.
///
/// Call once, first thing in `main`, before any thread exists.
pub fn opened_as_app() -> bool {
    const MARK: &str = "MORPH_OPENED_AS_APP";
    let marked = std::env::var_os(MARK).is_some();
    // SAFETY: no other thread is running yet, so none can be reading it.
    unsafe { std::env::remove_var(MARK) };
    marked
}

/// `$MORPH_CONFIG_DIR`, or `~/Library/Application Support/Morph`.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("MORPH_CONFIG_DIR") {
        return Some(d.into());
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Morph"))
}

/// The person's own profile folder.
pub fn kept() -> Result<PathBuf, String> {
    config_dir().map(|d| d.join("Profile")).ok_or_else(|| "HOME is not set, so there is nowhere to keep a profile".into())
}

/// Create `dir` for its owner only, or check that it already is. History and
/// site storage are plain text in any profile, so the folder must be private.
/// Returns the real path: CEF resolves root_cache_path but not cache_path, so
/// with /var -> /private/var it would think the cache is outside the root and
/// silently keep everything in memory.
pub fn private(dir: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let shown = dir.display();
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| format!("cannot create profile dir {shown}: {e}"))?;
    let real = std::fs::canonicalize(dir).map_err(|e| format!("cannot resolve profile dir {shown}: {e}"))?;
    let meta = std::fs::metadata(&real).map_err(|e| format!("cannot read profile dir {shown}: {e}"))?;
    // SAFETY: getuid has no preconditions.
    if meta.uid() != unsafe { libc::getuid() } {
        return Err(format!("profile dir {shown} belongs to another user; refusing"));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(format!(
            "other users can open the profile dir {shown} (mode {:o}); refusing. To make it private: chmod 700 '{}'",
            meta.mode() & 0o777,
            real.display()
        ));
    }
    Ok(real)
}

/// The person's own profile opens only in a window they opened. A program that
/// names its folder would otherwise drive it without being asked about: off-screen
/// runs and lifeline holders never are.
pub fn refuse_borrowing(dir: &Path, headed: bool, lifeline: bool) -> Result<(), String> {
    let own = kept().ok().and_then(|k| std::fs::canonicalize(k).ok());
    if own.as_deref() == Some(dir) && (!headed || lifeline) {
        return Err(format!("{} is the profile of the person using Morph; only a window they open can use it", dir.display()));
    }
    Ok(())
}

/// Is a Morph already running on this profile? Then this launch only hands its
/// page over, and must leave the profile alone. Chromium's lock is a link named
/// after the machine and the process: `<host>-<pid>`.
pub fn in_use(dir: &Path) -> bool {
    let Ok(lock) = std::fs::read_link(dir.join("SingletonLock")) else { return false };
    let lock = lock.to_string_lossy();
    let Some(pid) = lock.rsplit('-').next().and_then(|p| p.parse::<i32>().ok()) else { return false };
    // A crash leaves the lock behind, and its number may be another program's now.
    pid != std::process::id() as i32 && crate::approval::exe_path(pid).is_some_and(|exe| exe.ends_with("/MacOS/morph"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_persons_window_keeps_a_profile() {
        assert_eq!(choose(None, false, true, false), Ok(Choice::Kept));
        assert_eq!(choose(None, false, true, true), Ok(Choice::Temporary), "started by a program");
        assert_eq!(choose(None, true, true, false), Ok(Choice::Temporary), "--temp-profile");
        assert_eq!(choose(None, false, false, false), Ok(Choice::Temporary), "off-screen");
        let given = PathBuf::from("/x");
        assert_eq!(choose(Some(given.clone()), false, false, true), Ok(Choice::Given(given.clone())));
        assert!(choose(Some(given), true, true, false).is_err());
    }
}
