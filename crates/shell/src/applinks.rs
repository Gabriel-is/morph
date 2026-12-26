//! Links that belong to another app (`mailto:`, `zoommtg:`, `slack:`).
//!
//! CEF's own answer is an error page where the page you were on used to be.
//! Morph stays on the page and offers to open the app: an email link the
//! person clicked opens straight away, like in other browsers; for the rest,
//! which a page can also try by itself (Zoom's "join" page does), it asks.

use cef::*;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

const ASK_TIMEOUT: Duration = Duration::from_secs(120);

/// What Chromium opens itself.
const OURS: [&str; 20] = [
    "http", "https", "ws", "wss", "file", "about", "data", "blob", "filesystem", "javascript", "view-source", "devtools", "chrome",
    "chrome-error", "chrome-extension", "chrome-native", "chrome-search", "chrome-untrusted", "chrome-distiller", "isolated-app",
];
/// Never handed on: these reach files, disks and network shares, not an app.
const NEVER: [&str; 10] = ["afp", "smb", "nfs", "cifs", "ftp", "disk", "disks", "help", "shell", "vbscript"];

/// `--test-only-app-link=open|stay`: pretend an app takes every link, answer
/// the question, and open nothing.
static TEST: OnceLock<Option<bool>> = OnceLock::new();
/// One question at a time, so a page can't bury the window in them.
static ASKING: AtomicBool = AtomicBool::new(false);
/// Sites told no: they may ask again only when a link is clicked.
static REFUSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn configure(test: Option<bool>) {
    let _ = TEST.set(test);
}

fn scheme(url: &str) -> Option<String> {
    let s = url.split_once(':')?.0;
    let ok = s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    ok.then(|| s.to_ascii_lowercase())
}

/// Not a page Chromium can show.
pub fn elsewhere(url: &str) -> bool {
    scheme(url).is_some_and(|s| !OURS.contains(&s.as_str()))
}

#[derive(Debug, PartialEq)]
enum Next {
    Nothing(&'static str),
    Open,
    Ask,
}

fn decide(url: &str, clicked: bool, main_frame: bool, refused: bool) -> Next {
    match scheme(url).as_deref() {
        None => Next::Nothing("not a link"),
        Some(s) if NEVER.contains(&s) => Next::Nothing("that kind is never handed on"),
        _ if !main_frame && !clicked => Next::Nothing("a frame tried it with no click"),
        _ if refused && !clicked => Next::Nothing("you said no to this site"),
        Some("mailto") if clicked => Next::Open,
        _ => Next::Ask,
    }
}

/// A page went to `url`, which isn't Chromium's. The caller stops the
/// navigation, so the page stays. UI thread.
pub fn offer(browser: Option<&Browser>, url: &str, clicked: bool, main_frame: bool) {
    let kind = scheme(url).unwrap_or_default();
    let Some(host) = browser.and_then(|b| b.host()) else { return };
    let page = browser.and_then(|b| b.main_frame()).map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default();
    // A tab opened only for this link has nothing in it.
    if main_frame && page.is_empty() && browser.is_some_and(|b| b.is_popup() != 0) {
        post_task(ThreadId::UI, Some(&mut CloseTask::new(host.clone())));
    }
    if host.is_window_rendering_disabled() != 0 {
        log!("morph: a {kind}: link is for another app; nothing opened (no window)");
        return;
    }
    let site = site(&page);
    let refused = REFUSED.lock().unwrap().contains(&site);
    let next = decide(url, clicked, main_frame, refused);
    if let Next::Nothing(why) = next {
        log!("morph: a {kind}: link was not opened: {why}");
        return;
    }
    let test = TEST.get().copied().flatten();
    let Some(app) = test.map(|_| "Test App".to_string()).or_else(|| crate::platform::app_for(url)) else {
        log!("morph: no app on this computer opens {kind}: links");
        return;
    };
    if next == Next::Open {
        return open(url, &kind, &app);
    }
    if ASKING.swap(true, Ordering::Relaxed) {
        return;
    }
    let url = url.to_string();
    // The dialog waits on its own thread; this one runs the browser.
    std::thread::spawn(move || {
        let yes = test.or_else(|| {
            let who = if site.is_empty() { "This page" } else { site.as_str() };
            crate::platform::ask(&format!("Open this link in {app}?"), &format!("{who} wants to open another app."), &format!("Open {app}"), "Stay here", true, ASK_TIMEOUT)
        });
        ASKING.store(false, Ordering::Relaxed);
        if yes == Some(true) {
            open(&url, &kind, &app);
        } else {
            log!("morph: a {kind}: link was not opened: you stayed on the page");
            REFUSED.lock().unwrap().push(site);
        }
    });
}

fn open(url: &str, kind: &str, app: &str) {
    log!("morph: opening a {kind}: link in {app}");
    if TEST.get().copied().flatten().is_none() {
        crate::platform::open_in_app(url);
    }
}

/// The host of a web page, else nothing.
fn site(page: &str) -> String {
    let Some((_, rest)) = page.split_once("://") else { return String::new() };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host.rsplit('@').next().unwrap_or_default().to_string()
}

wrap_task! {
    struct CloseTask {
        host: BrowserHost,
    }

    impl Task {
        fn execute(&self) {
            self.host.close_browser(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_whose_link_it_is() {
        for theirs in ["mailto:a@example.com", "zoommtg://zoom.us/join", "MAILTO:x", "tel:+1555", "web+thing:x"] {
            assert!(elsewhere(theirs), "{theirs}");
        }
        for ours in ["https://example.com/a:b", "about:blank", "data:text/html,x", "javascript:void(0)", "chrome://settings", "blob:https://x/1", "file:///x", "", "/a:b"] {
            assert!(!elsewhere(ours), "{ours}");
        }
    }

    #[test]
    fn asks_unless_an_email_link_was_clicked() {
        assert_eq!(decide("mailto:a@example.com", true, true, false), Next::Open);
        assert_eq!(decide("mailto:a@example.com", false, true, false), Next::Ask);
        assert_eq!(decide("zoommtg://x", false, true, false), Next::Ask);
        assert_eq!(decide("zoommtg://x", true, false, true), Next::Ask);
        for (url, clicked, main, refused) in [("smb://server/x", true, true, false), ("zoommtg://x", false, false, false), ("zoommtg://x", false, true, true)] {
            assert!(matches!(decide(url, clicked, main, refused), Next::Nothing(_)), "{url} {clicked} {main} {refused}");
        }
    }

    #[test]
    fn names_the_site() {
        assert_eq!(site("https://zoom.us/j/1?x#y"), "zoom.us");
        assert_eq!(site("https://bank.example@evil.example/"), "evil.example");
        assert_eq!(site("about:blank"), "");
    }
}
