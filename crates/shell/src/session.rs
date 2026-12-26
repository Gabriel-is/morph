//! Bring back last time's tabs (docs/design/daily-driver.md, decision 4).
//!
//! A window on a kept profile writes its open web pages to
//! `<profile>/morph-tabs.json` as they change, so they come back after a quit
//! and after a crash. Chromium's own "reopen closed tab" was tried first: it
//! brings tabs back out of order, reopens ones closed on purpose, and has
//! nothing after a crash.
//!
//! Only `http` and `https` pages, never private windows.
//!
//! The list always holds every tab the person would expect back, also the ones
//! that are still loading or haven't been reopened yet. So it's right at any
//! moment, however slow a page is.
//!
//! If Morph dies while bringing tabs back, one of them may be the cause. An
//! empty `morph-tabs-restoring` marks that it's under way, so the next launch
//! can tell, and asks instead of dying again.

use crate::config::{Config, Surface};
use cef::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TICK_MS: i64 = 1000;
/// A restore worked once every page has loaded and this long has passed...
const SETTLED: Duration = Duration::from_secs(5);
/// ...or this long, whatever some slow page is doing.
const LONG_ENOUGH: Duration = Duration::from_secs(60);
/// More than this many tabs at once would bury the machine. The rest stay on
/// the list for next time.
const MOST: usize = 100;

struct Session {
    file: PathBuf,
    /// Exists while tabs are being brought back.
    marker: PathBuf,
    /// Tabs from last time that have no tab yet.
    owed: Vec<String>,
    /// Pages a tab was opened for and hasn't reached yet, by browser, and for
    /// how many ticks it hasn't even been trying.
    loading: HashMap<i32, (String, u32)>,
    saved: Option<Vec<String>>,
    /// Seen on the last tick. Saved only when seen twice: closing a window
    /// closes its tabs one by one, and a half-closed window isn't the session.
    seen: Option<Vec<String>>,
    /// When a restore began, until it has worked.
    since: Option<Instant>,
    /// The person is quitting: what's saved stays as it is.
    held: bool,
}

thread_local! {
    /// UI thread only. None: this Morph keeps no tabs.
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    static CONFIG: RefCell<Option<Config>> = const { RefCell::new(None) };
}

/// Only a window on a kept profile keeps tabs. UI thread.
pub fn configure(config: &Config) {
    if config.surface == Surface::Native && !config.temp_profile && !config.no_restore {
        CONFIG.with(|c| *c.borrow_mut() = Some(config.clone()));
    }
}

/// Start keeping tabs, and bring back last time's. Call on the UI thread with
/// Morph's first tab.
pub fn start(first: &Browser) {
    let Some(config) = CONFIG.with(|c| c.borrow_mut().take()) else { return };
    let answer = config.test_keep_answer;
    let (file, marker) = (config.profile_dir.join("morph-tabs.json"), config.profile_dir.join("morph-tabs-restoring"));
    let crashed = marker.exists();
    let owed = read(&file);
    SESSION.with(|s| {
        *s.borrow_mut() = Some(Session { file, marker, owed, loading: HashMap::new(), saved: None, seen: None, since: None, held: false });
    });
    // First, so a saved page that's also asked for now opens only once.
    placed(first.identifier(), &config.url);
    let count = SESSION.with(|s| s.borrow().as_ref().map_or(0, |s| s.owed.len()));
    if count == 0 {
        // Nothing to bring back, so nothing to ask about either.
        SESSION.with(|s| if let Some(s) = s.borrow().as_ref() { let _ = std::fs::remove_file(&s.marker); });
    } else if crashed {
        log!("morph: last time Morph stopped while bringing your tabs back; asking before trying again");
        std::thread::spawn(move || ask(count, answer));
    } else {
        bring_back();
    }
    post_delayed_task(ThreadId::UI, Some(&mut Tick::new()), TICK_MS);
}

/// Open a tab for everything owed.
fn bring_back() {
    let tabs = SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let Some(s) = s.as_mut() else { return vec![] };
        if s.owed.is_empty() {
            return vec![];
        }
        if let Err(e) = std::fs::write(&s.marker, "") {
            // They come back all the same; only a crash would go unnoticed.
            log!("morph: can't mark that tabs are coming back: {e}");
        }
        s.since = Some(Instant::now());
        s.owed.iter().take(MOST).cloned().collect()
    });
    if tabs.is_empty() {
        return;
    }
    log!("morph: bringing back {} tab{}", tabs.len(), if tabs.len() == 1 { "" } else { "s" });
    for url in tabs {
        crate::surface::open_tab(url);
    }
}

/// A tab was opened for `url`, which it will take a while to reach. UI thread.
pub fn placed(browser: i32, url: &str) {
    SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let Some(s) = s.as_mut() else { return };
        if let Some(at) = s.owed.iter().position(|u| u == url) {
            s.owed.remove(at);
        }
        if crate::surface::is_web(url) {
            s.loading.insert(browser, (url.to_string(), 0));
        }
    });
}

/// Until it's answered the tabs stay owed, so they stay on the list.
fn ask(n: usize, test: Option<bool>) {
    let answer = test.or_else(|| {
        // No window to ask in yet? That comes back at once, so try again.
        for _ in 0..60 {
            let asked = Instant::now();
            let answer = crate::platform::ask(
                &format!("Bring back your {}?", if n == 1 { "tab".to_string() } else { format!("{n} tabs") }),
                "Last time, Morph stopped while it was bringing them back, so one of them may be the cause. \"Don't\" forgets them.",
                "Bring them back",
                "Don't",
                true,
                Duration::from_secs(24 * 3600),
            );
            if answer.is_some() || asked.elapsed() > Duration::from_secs(1) {
                return answer;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        None
    });
    if let Some(yes) = answer {
        post_task(ThreadId::UI, Some(&mut Answered::new(yes)));
    }
}

fn answered(yes: bool) {
    if yes {
        return bring_back();
    }
    SESSION.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.owed.clear();
            let _ = std::fs::remove_file(&s.marker);
        }
    });
}

fn tick() {
    let open: Vec<_> = crate::app::normal_browsers().iter().map(at).collect();
    SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let Some(s) = s.as_mut() else { return };
        s.give_up_on(&open);
        let list = s.list(&open);
        let loaded = s.owed.is_empty() && !open.iter().any(|(id, ..)| s.loading.contains_key(id));
        if s.since.is_some_and(|t| t.elapsed() > if loaded { SETTLED } else { LONG_ENOUGH }) {
            s.worked();
        }
        if s.seen.as_ref() == Some(&list) && s.saved.as_ref() != Some(&list) && !s.held && !open.is_empty() {
            s.save(&list);
        }
        s.seen = Some(list);
    });
    post_delayed_task(ThreadId::UI, Some(&mut Tick::new()), TICK_MS);
}

/// A tab, the address it shows, and whether it's loading.
type Tab = (i32, String, bool);

fn at(b: &Browser) -> Tab {
    (b.identifier(), b.main_frame().map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default(), b.is_loading() != 0)
}

/// Morph is about to close every tab: save them as they are now, and stop. UI thread.
pub fn finish() {
    let open: Vec<_> = crate::app::normal_browsers().iter().map(at).collect();
    if let Some(mut s) = SESSION.with(|s| s.borrow_mut().take()) {
        // With only a private window left, the last list still stands.
        if !open.is_empty() && !s.held {
            let list = s.list(&open);
            s.save(&list);
        }
        s.worked();
    }
}

/// The person is quitting: save the tabs as they are now, and not again while
/// the windows close one by one. UI thread.
pub fn hold() {
    let open: Vec<_> = crate::app::normal_browsers().iter().map(at).collect();
    SESSION.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            if !open.is_empty() {
                let list = s.list(&open);
                s.save(&list);
            }
            s.held = true;
        }
    });
}

/// They stayed after all. UI thread.
pub fn resume() {
    SESSION.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.held = false;
        }
    });
}

/// Morph quit normally, maybe because the last tab was closed. UI thread.
pub fn ended() {
    if let Some(mut s) = SESSION.with(|s| s.borrow_mut().take()) {
        s.worked();
    }
}

impl Session {
    /// What to come back to: the open pages in the order they were opened,
    /// then whatever is still owed.
    fn list(&mut self, open: &[Tab]) -> Vec<String> {
        let mut list = vec![];
        for (id, url, _) in open {
            if crate::surface::is_web(url) {
                self.loading.remove(id);
                list.push(url.clone());
            } else if let Some((url, _)) = self.loading.get(id) {
                list.push(url.clone());
            }
        }
        list.extend(self.owed.iter().cloned());
        list
    }

    /// A link to a download never becomes a page. Once its tab has stopped
    /// trying for a while, there's nothing to come back to.
    fn give_up_on(&mut self, open: &[Tab]) {
        for (id, _, busy) in open {
            if let Some((_, idle)) = self.loading.get_mut(id) {
                *idle = if *busy { 0 } else { *idle + 1 };
                if *idle >= 5 {
                    self.loading.remove(id);
                }
            }
        }
    }

    /// The restore didn't crash Morph. An unanswered question stays open.
    fn worked(&mut self) {
        if self.since.take().is_some() {
            let _ = std::fs::remove_file(&self.marker);
        }
    }

    fn save(&mut self, list: &[String]) {
        match write(&self.file, list) {
            Ok(()) => self.saved = Some(list.to_vec()),
            Err(e) => log!("morph: can't save the open tabs: {e}"),
        }
    }
}

fn read(file: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read(file) else { return vec![] };
    let mut tabs: Vec<String> = serde_json::from_slice(&text).unwrap_or_default();
    tabs.retain(|u| crate::surface::is_web(u));
    tabs
}

/// All or nothing, so a crash can't leave half a list.
fn write(file: &Path, tabs: &[String]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let new = file.with_extension("new");
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
    f.write_all(&serde_json::to_vec(tabs)?)?;
    std::fs::rename(&new, file)
}

wrap_task! {
    struct Tick;
    impl Task {
        fn execute(&self) {
            tick();
        }
    }
}

wrap_task! {
    struct Answered {
        yes: bool,
    }
    impl Task {
        fn execute(&self) {
            answered(self.yes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_web_pages_and_survives_a_damaged_file() {
        let dir = std::env::temp_dir().join(format!("morph-session-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.json");
        let tabs = ["https://a.test/", "file:///etc/passwd", "chrome://settings", "http://b.test/"].map(String::from);
        write(&file, &tabs).unwrap();
        assert_eq!(read(&file), ["https://a.test/", "http://b.test/"]);
        std::fs::write(&file, "[\"https://a").unwrap();
        assert!(read(&file).is_empty());
        assert!(read(&dir.join("none")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_list_is_complete_while_tabs_are_still_coming_back() {
        let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut s = Session {
            file: PathBuf::new(),
            marker: PathBuf::new(),
            owed: strings(&["https://not-yet.test/"]),
            loading: HashMap::from([(1, ("https://slow.test/".into(), 0)), (2, ("https://old.test/".into(), 0))]),
            saved: None,
            seen: None,
            since: None,
            held: false,
        };
        let mut open = vec![(1, "about:blank".to_string(), true), (2, "https://new.test/".into(), false), (3, "chrome://settings".into(), false)];
        let all = strings(&["https://slow.test/", "https://new.test/", "https://not-yet.test/"]);
        assert_eq!(s.list(&open), all);
        for _ in 0..9 {
            s.give_up_on(&open);
        }
        assert_eq!(s.list(&open), all, "slow isn't stopped");
        open.remove(0); // closed before it loaded
        open[0].1 = "chrome://history".into(); // it arrived earlier, and has moved on
        assert_eq!(s.list(&open), strings(&["https://not-yet.test/"]));
    }
}
