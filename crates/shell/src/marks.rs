//! The "Remixed" mark (docs/design/lenses.md, bite L4): while a page is
//! remixed, by an agent or by a kept lens, the window says so, with "Show
//! original" one click away.
//!
//! The mark is a native view on top of the page (platform/mac.rs), so the
//! page can neither cover nor remove it. What it says comes from the lens
//! script (crates/lens/src/lens.js) in Morph's script world, which the page
//! can't reach. On each new page Morph leaves a promise there that settles
//! when the script has something to say. (A DevTools binding would be simpler,
//! but works only with `Runtime.enable`, which sites can detect and which
//! copies every console message.)

use cef::*;
use morph_lens::LENS_JS;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};

/// Waits for a report newer than number `SEEN`: `{n, last}`.
const WAIT: &str = "new Promise((done) => { const s = (globalThis.__morphSays ??= { n: 0 }); \
    const tell = () => { s.wake = null; done({ n: s.n, last: s.last }); }; if (s.n > SEEN) tell(); else s.wake = tell; })";

/// The one reply a browser's observer is waiting for. A newer page replaces
/// it, so replies about the page before are ignored.
#[derive(Clone, Copy, Debug)]
enum Expect {
    /// The page's frames (only for a new browser's first page).
    Frames(i32),
    /// Morph's script world in the page.
    World(i32),
    /// Something said in that world.
    Said { id: i32, context: i64 },
}

/// What one browser's page last said about itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    site: String,
    on: bool,
    /// By a kept lens (perhaps with an agent's changes on top).
    kept: bool,
    /// "Show original" was pressed, and the remix can come back.
    again: bool,
    /// Rules and changes in a kept lens, and how many found something.
    counts: Option<(u64, u64)>,
    /// Morph's script world in that page.
    context: i64,
}

static MARKS: Mutex<BTreeMap<i32, Mark>> = Mutex::new(BTreeMap::new());
/// Site -> how a kept lens last fitted it: (rules, found something).
static FIT: Mutex<BTreeMap<String, (u64, u64)>> = Mutex::new(BTreeMap::new());

thread_local! {
    /// An observer lives as long as its registration. UI thread only.
    static WATCHING: RefCell<BTreeMap<i32, Registration>> = const { RefCell::new(BTreeMap::new()) };
    static SCRIPTS: RefCell<BTreeMap<i32, Vec<Added>>> = const { RefCell::new(BTreeMap::new()) };
    /// Message id -> the browser asked, and who wants its target's id.
    static TARGETS: RefCell<BTreeMap<i32, (i32, TargetId)>> = const { RefCell::new(BTreeMap::new()) };
    static EXPECT: RefCell<BTreeMap<i32, Expect>> = const { RefCell::new(BTreeMap::new()) };
}

/// Send a command on CEF's own DevTools channel for this browser, and return
/// its id. UI thread.
pub fn send(host: &BrowserHost, method: &str, params: Value) -> i32 {
    let id = message_id();
    send_as(id, host, method, params);
    id
}

fn message_id() -> i32 {
    static ID: AtomicI32 = AtomicI32::new(1);
    ID.fetch_add(1, Ordering::Relaxed)
}

fn send_as(id: i32, host: &BrowserHost, method: &str, params: Value) {
    let msg = json!({ "id": id, "method": method, "params": params });
    host.send_dev_tools_message(Some(msg.to_string().as_bytes()));
}

/// The script a browser runs in new pages: the message that added it, and
/// Chromium's name for it once that's answered.
struct Added {
    message: i32,
    name: Option<Value>,
    /// Replaced before it was answered: remove it when it is.
    stale: bool,
}

/// Replace the browser's script for new pages (`None`: have none). UI thread.
pub fn set_script(browser: &Browser, params: Option<Value>) {
    let Some(host) = browser.host() else { return };
    let mut old = SCRIPTS.with(|s| s.borrow_mut().remove(&browser.identifier())).unwrap_or_default();
    old.retain_mut(|a| {
        a.stale = true;
        if let Some(name) = &a.name {
            remove_script(&host, name);
        }
        a.name.is_none()
    });
    if let Some(p) = params {
        old.push(Added { message: send(&host, "Page.addScriptToEvaluateOnNewDocument", p), name: None, stale: false });
    }
    SCRIPTS.with(|s| s.borrow_mut().insert(browser.identifier(), old));
}

fn remove_script(host: &BrowserHost, name: &Value) {
    send(host, "Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": name }));
}

fn script_added(browser: &Browser, message: i32, name: &Value) {
    let stale = SCRIPTS.with(|s| {
        let mut s = s.borrow_mut();
        let list = s.get_mut(&browser.identifier())?;
        let i = list.iter().position(|a| a.message == message)?;
        list[i].name = Some(name.clone());
        list[i].stale.then(|| list.remove(i))
    });
    if let (Some(_), Some(host)) = (stale, browser.host()) {
        remove_script(&host, name);
    }
}

type TargetId = Box<dyn FnOnce(Option<String>)>;

/// Ask which DevTools target a browser is. It must be watched. UI thread.
pub fn target_id(browser: &Browser, then: impl FnOnce(Option<String>) + 'static) {
    let Some(host) = browser.host() else { return then(None) };
    let message = message_id();
    // First: the answer can come before `send_as` returns.
    TARGETS.with(|t| t.borrow_mut().insert(message, (browser.identifier(), Box::new(then))));
    send_as(message, &host, "Target.getTargetInfo", json!({}));
}

fn expect(browser: &Browser, next: Expect) {
    EXPECT.with(|e| e.borrow_mut().insert(browser.identifier(), next));
}

fn enter(browser: &Browser, frame: &Value) {
    let Some(host) = browser.host() else { return };
    let id = send(&host, "Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": "morph" }));
    expect(browser, Expect::World(id));
}

fn wait(browser: &Browser, context: i64, seen: u64) {
    let Some(host) = browser.host() else { return };
    let expression = WAIT.replace("SEEN", &seen.to_string());
    let id = send(&host, "Runtime.evaluate", json!({ "expression": expression, "contextId": context, "awaitPromise": true, "returnByValue": true }));
    expect(browser, Expect::Said { id, context });
}

/// Start listening to a new browser. UI thread.
pub fn watch(browser: &Browser) {
    let Some(host) = browser.host() else { return };
    if let Some(r) = host.add_dev_tools_message_observer(Some(&mut MarkObserver::new())) {
        WATCHING.with(|w| w.borrow_mut().insert(browser.identifier(), r));
    }
    // Later pages announce themselves.
    send(&host, "Page.enable", json!({}));
    expect(browser, Expect::Frames(send(&host, "Page.getFrameTree", json!({}))));
}

/// The browser is closing. UI thread.
pub fn forget(browser: i32) {
    WATCHING.with(|w| w.borrow_mut().remove(&browser));
    EXPECT.with(|e| e.borrow_mut().remove(&browser));
    SCRIPTS.with(|s| s.borrow_mut().remove(&browser));
    let asked: Vec<TargetId> = TARGETS.with(|t| t.borrow_mut().extract_if(.., |_, (b, _)| *b == browser).map(|(_, (_, then))| then).collect());
    asked.into_iter().for_each(|then| then(None));
    MARKS.lock().unwrap().remove(&browser);
    crate::platform::drop_mark(browser);
    crate::quit::question(browser, false);
}

wrap_dev_tools_message_observer! {
    struct MarkObserver;

    impl DevToolsMessageObserver {
        /// The page is going away for good, just before its browser does.
        fn on_dev_tools_agent_detached(&self, _browser: Option<&mut Browser>) {
            crate::app::leaving();
        }

        fn on_dev_tools_event(&self, browser: Option<&mut Browser>, method: Option<&CefString>, params: Option<&[u8]>) {
            let (Some(browser), Some(method)) = (browser, method) else { return };
            let method = method.to_string();
            if method == "Page.javascriptDialogClosed" {
                return crate::quit::question(browser.identifier(), false);
            }
            if method == "Page.javascriptDialogOpening" {
                crate::quit::question(browser.identifier(), true);
                let kind = serde_json::from_slice::<Value>(params.unwrap_or_default()).unwrap_or_default();
                return dialog(browser, kind["type"].as_str().unwrap_or_default());
            }
            if method != "Page.frameNavigated" {
                return;
            }
            let Ok(params) = serde_json::from_slice::<Value>(params.unwrap_or_default()) else { return };
            if params["frame"]["parentId"].is_null() {
                set(browser, None); // a new page: nothing is remixed until it says so
                enter(browser, &params["frame"]["id"]);
            }
        }

        fn on_dev_tools_method_result(
            &self,
            browser: Option<&mut Browser>,
            message_id: ::std::os::raw::c_int,
            success: ::std::os::raw::c_int,
            result: Option<&[u8]>,
        ) {
            let Some(browser) = browser else { return };
            let expected = EXPECT.with(|e| e.borrow().get(&browser.identifier()).copied());
            let v = || serde_json::from_slice::<Value>(result.unwrap_or_default()).ok().filter(|_| success != 0).unwrap_or_default();
            if let Some((_, then)) = TARGETS.with(|t| t.borrow_mut().remove(&message_id)) {
                return then(v()["targetInfo"]["targetId"].as_str().map(str::to_string));
            }
            match expected {
                Some(Expect::Frames(id)) if id == message_id => enter(browser, &v()["frameTree"]["frame"]["id"]),
                Some(Expect::World(id)) if id == message_id => {
                    if let Some(context) = v()["executionContextId"].as_i64() {
                        wait(browser, context, 0);
                    }
                }
                Some(Expect::Said { id, context }) if id == message_id => {
                    let v = v();
                    let said = &v["result"]["value"];
                    // Nothing: the page went away, and the next one announces itself.
                    let Some(n) = said["n"].as_u64() else { return };
                    wait(browser, context, n);
                    let last = &said["last"];
                    let site = last["site"].as_str().unwrap_or_default();
                    set(browser, Some(read(last, context, |lens| crate::lenses::is_current(site, lens))));
                }
                _ => {
                    let v = v();
                    if v["identifier"].is_string() {
                        script_added(browser, message_id, &v["identifier"]);
                    }
                }
            }
        }
    }
}

/// Off-screen there's nobody to show a dialog to, and Chromium leaves it to
/// DevTools, where `watch` makes us a listener: unanswered, it holds the page
/// for good. A client that listens to the page itself decides. Otherwise it's
/// OK for an alert, leave for "leave this page?", and no to everything else.
fn dialog(browser: &Browser, kind: &str) {
    if !crate::cdp_socket::offscreen() {
        return; // the person answers
    }
    // Not from in here: Chromium is still telling the other listeners, and
    // answered now, the dialog would be over before they'd heard of it.
    post_task(ThreadId::UI, Some(&mut AnswerTask::new(browser.clone(), matches!(kind, "alert" | "beforeunload"))));
}

wrap_task! {
    struct AnswerTask {
        browser: Browser,
        accept: bool,
    }

    impl Task {
        fn execute(&self) {
            let (browser, accept) = (self.browser.clone(), self.accept);
            target_id(&self.browser, move |id| {
                if id.is_some_and(|id| crate::cdp_socket::answers_dialogs(&id)) {
                    return;
                }
                if let Some(host) = browser.host() {
                    send(&host, "Page.handleJavaScriptDialog", json!({ "accept": accept }));
                }
            });
        }
    }
}

fn read(v: &Value, context: i64, current: impl Fn(&str) -> bool) -> Mark {
    Mark {
        site: v["site"].as_str().unwrap_or_default().to_string(),
        on: v["on"] == true,
        kept: v["kept"] == true,
        again: v["again"] == true,
        // Only about the lens kept now: this page may have one since replaced.
        counts: v["total"].as_u64().zip(v["matched"].as_u64()).filter(|_| current(v["lens"].as_str().unwrap_or_default())),
        context,
    }
}

fn set(browser: &Browser, next: Option<Mark>) {
    let id = browser.identifier();
    {
        let mut marks = MARKS.lock().unwrap();
        match next {
            Some(mut m) => {
                if let Some(c) = m.counts.filter(|_| m.kept) {
                    FIT.lock().unwrap().insert(m.site.clone(), c);
                }
                // An agent changing a kept page doesn't count again.
                m.counts = m.counts.or(marks.get(&id).filter(|old| old.context == m.context).and_then(|old| old.counts));
                marks.insert(id, m);
            }
            None => {
                marks.remove(&id);
            }
        }
    }
    draw(browser);
}

/// The words and the button, if there's anything to say.
fn words(m: &Mark) -> Option<(&'static str, &'static str)> {
    match m {
        Mark { on: true, kept: true, counts: Some((total, 0)), .. } if *total > 0 => Some(("Remixed, but nothing here matches", "Show original")),
        Mark { on: true, .. } => Some(("Remixed", "Show original")),
        Mark { again: true, .. } => Some(("Original", "Show remix")),
        _ => None,
    }
}

/// Make the window say what the page's mark says. UI thread.
pub fn draw(browser: &Browser) {
    let Some(host) = browser.host() else { return };
    let say = MARKS.lock().unwrap().get(&browser.identifier()).and_then(words);
    crate::platform::show_mark(browser.identifier(), host.window_handle(), say);
}

/// The person pressed the mark's button. UI thread.
pub fn press(browser: i32) {
    let Some(m) = MARKS.lock().unwrap().get(&browser).cloned() else { return };
    let payload = if m.on { json!({ "remove": true, "shelve": true }) } else { json!({ "again": true }) };
    for b in crate::app::browsers().iter().filter(|b| b.identifier() == browser) {
        let Some(host) = b.host() else { continue };
        send(&host, "Runtime.evaluate", json!({ "expression": format!("({LENS_JS})({payload}), 0"), "contextId": m.context }));
    }
}

/// A lens was kept or forgotten: open pages it's on say so. UI thread.
pub fn kept_changed(site: &str, kept: bool) {
    // How the old one fitted says nothing about a new one.
    for m in MARKS.lock().unwrap().values_mut().filter(|m| m.site == site) {
        m.counts = None;
        if m.on || m.again {
            m.kept = kept;
        }
    }
    FIT.lock().unwrap().remove(site);
}

pub fn fit(site: &str) -> Option<(u64, u64)> {
    FIT.lock().unwrap().get(site).copied()
}

/// Open pages with something to say, for `list_lenses`: (browser, site, words).
pub fn open() -> Vec<Value> {
    MARKS
        .lock()
        .unwrap()
        .iter()
        .filter_map(|(id, m)| words(m).map(|(says, _)| json!({ "id": id, "site": m.site, "says": says, "kept": m.kept })))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_the_page_is() {
        let says = |v: Value| words(&read(&v, 1, |lens| lens == "now")).map(|w| w.0);
        assert_eq!(says(json!({ "on": true, "kept": false })), Some("Remixed"));
        assert_eq!(says(json!({ "on": true, "kept": true, "total": 3, "matched": 1, "lens": "now" })), Some("Remixed"));
        assert_eq!(says(json!({ "on": true, "kept": true, "total": 3, "matched": 0, "lens": "now" })), Some("Remixed, but nothing here matches"));
        assert_eq!(says(json!({ "on": true, "kept": true, "total": 3, "matched": 0, "lens": "before" })), Some("Remixed"), "about a lens since replaced");
        assert_eq!(says(json!({ "on": false, "again": true })), Some("Original"));
        assert_eq!(says(json!({ "on": false, "again": false })), None);
        assert_eq!(says(Value::Null), None);
    }
}
