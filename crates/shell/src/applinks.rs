//! Links that belong to another app (`mailto:`, `zoommtg:`, `slack:`).
//!
//! CEF's own answer is an error page where the page you were on used to be.
//! Morph stays on the page and offers to open the app: an email link the
//! person clicked opens straight away, like in other browsers; for the rest,
//! which a page can also try by itself (Zoom's "join" page does), it asks.

use cef::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The question stays up for as long as the person needs.
const ASK_TIMEOUT: Duration = Duration::from_secs(7 * 24 * 3600);
/// Chromium counts a page as clicked for 5 s after any click on it, however
/// many links it then follows. So one click opens one email, and "Stay here"
/// holds for as long.
const ONE_CLICK: Duration = Duration::from_secs(6);

/// What Chromium opens itself.
const OURS: [&str; 20] = [
    "http", "https", "ws", "wss", "file", "about", "data", "blob", "filesystem", "javascript", "view-source", "devtools", "chrome",
    "chrome-error", "chrome-extension", "chrome-native", "chrome-search", "chrome-untrusted", "chrome-distiller", "isolated-app",
];
/// Never handed on: these reach files, network shares, a terminal or the
/// system's settings, which no web page has a reason to open.
const NEVER: [&str; 18] = [
    "afp", "smb", "nfs", "cifs", "ftp", "sftp", "disk", "disks", "help", "shell", "vbscript", "ssh", "telnet", "vnc", "x-man-page", "applescript",
    "x-apple.systempreferences", "itms-services",
];

/// `--test-only-app-link=open|stay`: pretend an app takes every link, answer
/// the question, and open nothing.
static TEST: OnceLock<Option<bool>> = OnceLock::new();
/// One question at a time, so a page can't bury the window in them.
/// Its number, and the browser it's on.
static ASKING: Mutex<Option<(u64, i32)>> = Mutex::new(None);
/// Sites told no, and when: they may ask again only when a link is clicked.
static REFUSED: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
/// When an email link last opened without a question.
static OPENED: Mutex<Option<Instant>> = Mutex::new(None);

thread_local! {
    /// The last link on its way to `offer`: browser, address, clicked. UI thread only.
    static GOING: RefCell<Option<(i32, String, bool)>> = const { RefCell::new(None) };
    /// The last links to open in another tab: the tab each was in, its address.
    static OPENING: RefCell<Vec<(i32, String)>> = const { RefCell::new(Vec::new()) };
}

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

/// How long ago the person said no to this site, if they did, and how long
/// ago an email link last opened by itself.
#[derive(Clone, Copy, Default)]
struct Before {
    refused: Option<Duration>,
    opened: Option<Duration>,
}

/// Who wants the link opened, and from where.
#[derive(Clone, Copy)]
struct From {
    /// The page was clicked just before.
    clicked: bool,
    main_frame: bool,
    /// Started by the site whose page the person is looking at.
    own: bool,
}

fn decide(url: &str, from: From, before: Before) -> Next {
    let From { clicked, main_frame, own } = from;
    match scheme(url).as_deref() {
        None => Next::Nothing("not a link"),
        Some(s) if NEVER.contains(&s) => Next::Nothing("that kind is never handed on"),
        _ if !main_frame && !clicked => Next::Nothing("a frame tried it with no click"),
        _ if before.refused.is_some_and(|ago| !clicked || ago < ONE_CLICK) => Next::Nothing("you said no to this site"),
        Some("mailto") if clicked && main_frame && own && before.refused.is_none() && before.opened.is_none_or(|ago| ago > ONE_CLICK) => Next::Open,
        _ => Next::Ask,
    }
}

/// A link in `browser` opens in another tab. UI thread.
pub fn opening(browser: &Browser, url: &str) {
    OPENING.with(|o| {
        let mut o = o.borrow_mut();
        if o.len() == 20 {
            o.remove(0);
        }
        o.push((browser.identifier(), url.to_string()));
    });
}

/// A page is going to `url`, which isn't Chromium's. `offer` comes next. UI thread.
pub fn going(browser: Option<&Browser>, url: &str, clicked: bool) {
    if let Some(b) = browser {
        GOING.with(|g| *g.borrow_mut() = Some((b.identifier(), url.to_string(), clicked)));
    }
}

/// The request for it, which the caller stops, so the page stays. `initiator`:
/// the origin that started it, which needn't be the page's: one page can steer
/// another's window or, from a frame, the page it's in. Any thread.
pub fn offer(browser: &Browser, frame: &Frame, url: &str, initiator: &str) {
    post_task(ThreadId::UI, Some(&mut OfferTask::new(browser.clone(), frame.clone(), url.to_string(), initiator.to_string())));
}

wrap_task! {
    struct OfferTask {
        browser: Browser,
        frame: Frame,
        url: String,
        initiator: String,
    }

    impl Task {
        fn execute(&self) {
            offered(&self.browser, &self.frame, &self.url, &self.initiator);
        }
    }
}

fn offered(browser: &Browser, frame: &Frame, url: &str, initiator: &str) {
    let kind = scheme(url).unwrap_or_default();
    let Some(host) = browser.host() else { return };
    let clicked = GOING.with(|g| g.borrow_mut().take()).is_some_and(|(b, u, clicked)| b == browser.identifier() && u == url && clicked);
    let page_of = |b: &Browser| b.main_frame().map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default();
    let main_frame = frame.is_main() != 0;
    let (mut page, mut over) = (page_of(browser), browser.identifier());
    // A tab opened only for this link has nothing in it: close it, and ask on
    // the page that opened it.
    if main_frame && page.is_empty() {
        let tabs = crate::app::browsers();
        let tab = |id: i32| tabs.iter().find(|b| b.identifier() == id && id != over);
        let same_site = |b: &&Browser| !site(initiator).is_empty() && site(&page_of(b)) == site(initiator);
        // Only popups know their opener. A Cmd-clicked link may have been a web
        // address that led here, so then it's the last one clicked on that site.
        let clicked_in = || {
            OPENING.with(|o| {
                let o = o.borrow();
                let last = |hit: &dyn Fn(&(i32, String)) -> bool| o.iter().rev().find(|e| hit(e)).and_then(|(b, _)| tab(*b));
                last(&|(_, u)| u == url).or_else(|| last(&|(b, _)| tab(*b).is_some_and(|b| same_site(&b))))
            })
        };
        let from = tab(host.opener_identifier()).or_else(clicked_in).or_else(|| tabs.iter().find(|b| b.identifier() != over && same_site(b)));
        if let Some(from) = from {
            (page, over) = (page_of(from), from.identifier());
        }
        if from.is_some() || browser.is_popup() != 0 {
            post_task(ThreadId::UI, Some(&mut CloseTask::new(host.clone())));
        }
    }
    if host.is_window_rendering_disabled() != 0 {
        log!("morph: a {kind}: link is for another app; nothing opened (no window)");
        return;
    }
    let who = site(initiator);
    let from = From { clicked, main_frame, own: !who.is_empty() && who == site(&page) };
    // Refused as a whole: a.example.com can send itself to b.example.com.
    let key = crate::cookies::site_of(initiator).unwrap_or_else(|| who.clone());
    let next = || {
        let refused = REFUSED.lock().unwrap().get(&key).map(Instant::elapsed);
        decide(url, from, Before { refused, opened: OPENED.lock().unwrap().map(|t| t.elapsed()) })
    };
    if let Next::Nothing(why) = next() {
        log!("morph: a {kind}: link was not opened: {why}");
        return;
    }
    let test = TEST.get().copied().flatten();
    let Some(app) = test.map(|_| "Test App".to_string()).or_else(|| crate::platform::app_for(url)) else {
        log!("morph: no app on this computer opens {kind}: links");
        return;
    };
    if next() == Next::Open {
        *OPENED.lock().unwrap() = Some(Instant::now());
        return open(url, &kind, &app);
    }
    static LAST: AtomicU64 = AtomicU64::new(1);
    let question = LAST.fetch_add(1, Ordering::Relaxed);
    {
        let mut asking = ASKING.lock().unwrap();
        // Refused in the meantime?
        if asking.is_some() || next() != Next::Ask {
            log!("morph: a {kind}: link was not opened: another question is still up");
            return;
        }
        *asking = Some((question, over));
    }
    if test.is_some() {
        log!("morph: test: {who} asks, on {} at {page}", site(&page));
    }
    let url = url.to_string();
    // The dialog waits on its own thread; this one runs the browser.
    std::thread::spawn(move || {
        let yes = test.or_else(|| {
            crate::platform::ask_over(
                over,
                &format!("Open this link in {app}?"),
                &format!("{} wants to open another app, with this link:\n{}", if who.is_empty() { "A page" } else { who.as_str() }, short(&url)),
                &format!("Open {app}"),
                "Stay here",
                ASK_TIMEOUT,
            )
        });
        match yes {
            Some(true) => {
                REFUSED.lock().unwrap().remove(&key);
                open(&url, &kind, &app);
            }
            Some(false) => {
                REFUSED.lock().unwrap().insert(key, Instant::now());
                log!("morph: a {kind}: link was not opened: you stayed on the page");
            }
            None => log!("morph: a {kind}: link was not opened: nobody answered"),
        }
        let mut asking = ASKING.lock().unwrap();
        if asking.is_some_and(|(q, _)| q == question) {
            *asking = None;
        }
    });
}

/// A browser is gone, and any question on its window with it. UI thread.
pub fn forget(browser: i32) {
    let mut asking = ASKING.lock().unwrap();
    if asking.is_some_and(|(_, b)| b == browser) {
        *asking = None;
    }
}

fn open(url: &str, kind: &str, app: &str) {
    log!("morph: opening a {kind}: link in {app}");
    if TEST.get().copied().flatten().is_none() {
        crate::platform::open_in_app(url);
    }
}

/// Enough of a link to see what it is.
fn short(url: &str) -> String {
    let start: String = url.chars().filter(|c| !c.is_control()).take(120).collect();
    if start.len() < url.len() { format!("{start}…") } else { start }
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

    const SEC: Duration = Duration::from_secs(1);
    /// A click on the page's own link, and variations.
    const CLICK: From = From { clicked: true, main_frame: true, own: true };
    const ALONE: From = From { clicked: false, ..CLICK };
    const IN_A_FRAME: From = From { main_frame: false, ..CLICK };

    #[test]
    fn asks_unless_the_pages_own_email_link_was_clicked() {
        let new = Before::default();
        assert_eq!(decide("mailto:a@example.com", CLICK, new), Next::Open);
        assert_eq!(decide("mailto:a@example.com", ALONE, new), Next::Ask);
        assert_eq!(decide("mailto:a@example.com", IN_A_FRAME, new), Next::Ask, "perhaps an ad's");
        assert_eq!(decide("mailto:a@example.com", From { own: false, ..CLICK }, new), Next::Ask, "an ad steering the page it's on");
        assert_eq!(decide("zoommtg://x", ALONE, new), Next::Ask);
        for (url, from) in [("smb://server/x", CLICK), ("X-Man-Page://ls", CLICK), ("zoommtg://x", From { clicked: false, ..IN_A_FRAME })] {
            assert!(matches!(decide(url, from, new), Next::Nothing(_)), "{url}");
        }
    }

    #[test]
    fn one_click_opens_one_email() {
        let opened = |ago| Before { opened: Some(ago), ..Default::default() };
        assert_eq!(decide("mailto:b@example.com", CLICK, opened(SEC)), Next::Ask);
        assert_eq!(decide("mailto:b@example.com", CLICK, opened(ONE_CLICK * 2)), Next::Open);
    }

    #[test]
    fn no_means_no_until_the_next_click() {
        let refused = |ago| Before { refused: Some(ago), ..Default::default() };
        for url in ["zoommtg://x", "mailto:a@example.com"] {
            assert!(matches!(decide(url, ALONE, refused(ONE_CLICK * 99)), Next::Nothing(_)));
            assert!(matches!(decide(url, CLICK, refused(SEC)), Next::Nothing(_)), "perhaps still the click before");
            assert_eq!(decide(url, CLICK, refused(ONE_CLICK * 2)), Next::Ask);
        }
    }

    #[test]
    fn names_the_site() {
        assert_eq!(site("https://zoom.us/j/1?x#y"), "zoom.us");
        assert_eq!(site("https://bank.example@evil.example/"), "evil.example");
        assert_eq!(site("about:blank"), "");
    }
}
