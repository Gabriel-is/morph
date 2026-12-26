//! Cmd-Q in a window. Pages with unsaved work get to ask "Leave site?" first,
//! and staying calls the quit off. (A signal, or whoever launched Morph going
//! away, is an order: `app::begin_shutdown` closes everything at once.)
//!
//! Windows close one at a time by Chromium's own Close Window, which asks all
//! of a window's pages before it closes any. With the last one Morph ends.

use cef::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

const TICK_MS: i64 = 100;
/// Long enough for a page to hear the answer to a question that was open.
const SETTLE_MS: i64 = 500;
/// A window that neither closes nor asks by then is stuck. (Chromium's own
/// questions, like the one about a private window's downloads, don't count.)
const STUCK: Duration = Duration::from_secs(5);

/// The tab whose window is closing, since when nobody was asked anything, and
/// whether that tab is being closed by itself.
type Closing = Option<(i32, Instant, bool)>;

thread_local! {
    /// Some while quitting.
    static QUIT: Cell<Option<Closing>> = const { Cell::new(None) };
    /// Test hook: windows ignore being closed.
    static STUCK_TEST: Cell<bool> = const { Cell::new(false) };
    /// Tabs with a question or an alert open.
    static ASKING: RefCell<BTreeSet<i32>> = const { RefCell::new(BTreeSet::new()) };
}

/// Test hook (`--test-only-stuck-windows`). UI thread.
pub fn configure(stuck: bool) {
    STUCK_TEST.set(stuck);
}

/// The person wants to quit. UI thread.
pub fn requested() {
    if crate::cdp_socket::offscreen() || crate::app::browsers().is_empty() {
        return crate::app::begin_shutdown("quit requested (Cmd-Q)");
    }
    if crate::app::shutting_down() || QUIT.get().is_some() {
        return;
    }
    log!("morph: quit requested (Cmd-Q)");
    crate::session::hold();
    QUIT.set(Some(None));
    // An alert left open would hold its window. (To a "Leave site?" already
    // open this says stay; it's asked again below.)
    let settle = if asking() { SETTLE_MS } else { 0 };
    answer_all(false);
    post_delayed_task(ThreadId::UI, Some(&mut QuitTask::new()), settle);
}

/// Cmd-Q was pressed, and nobody has called it off. UI thread.
pub fn underway() -> bool {
    QUIT.get().is_some()
}

fn asking() -> bool {
    ASKING.with(|a| !a.borrow().is_empty())
}

/// A tab's question opened or closed, or the tab is gone. UI thread.
pub fn question(browser: i32, open: bool) {
    ASKING.with(|a| if open { a.borrow_mut().insert(browser) } else { a.borrow_mut().remove(&browser) });
}

/// Answer every page's open dialog. UI thread.
pub fn answer_all(accept: bool) {
    for host in crate::app::browsers().iter().filter_map(|b| b.host()) {
        crate::marks::send(&host, "Page.handleJavaScriptDialog", serde_json::json!({ "accept": accept }));
    }
}

/// The person chose to stay on a page. UI thread.
pub fn stayed() {
    // Before the first window closes, it's the answer to an older question.
    if let Some(Some(_)) = QUIT.get() {
        QUIT.set(None);
        log!("morph: not quitting: you stayed on a page");
        crate::session::resume();
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Wait,
    /// Close this browser's window.
    Close(i32),
    /// It's stuck: close this one tab. (Unsaved work still gets its question.)
    Tab(i32),
    /// Not even that worked.
    End,
}

fn step(closing: Closing, first: i32, now: Instant) -> Step {
    match closing {
        Some((id, since, _)) if id == first && now - since <= STUCK => Step::Wait,
        Some((id, _, forced)) if id == first => if forced { Step::End } else { Step::Tab(id) },
        _ => Step::Close(first),
    }
}

wrap_task! {
    struct QuitTask;

    impl Task {
        fn execute(&self) {
            let open = crate::app::browsers();
            let (Some(first), Some(closing)) = (open.first(), QUIT.get()) else { return };
            let now = Instant::now();
            // The person has all the time they need.
            let closing = closing.map(|(id, since, forced)| (id, if asking() { now } else { since }, forced));
            QUIT.set(Some(closing));
            match step(closing, first.identifier(), now) {
                Step::Wait => {}
                Step::Close(id) => {
                    QUIT.set(Some(Some((id, now, false))));
                    // SAFETY: the name is a valid C string.
                    let close = unsafe { sys::cef_id_for_command_id_name(c"IDC_CLOSE_WINDOW".as_ptr()) };
                    if let Some(host) = first.host().filter(|_| !STUCK_TEST.get()) {
                        host.execute_chrome_command(close, WindowOpenDisposition::CURRENT_TAB);
                    }
                }
                Step::Tab(id) => {
                    log!("morph: a window didn't close; closing its tab by itself");
                    QUIT.set(Some(Some((id, now, true))));
                    if let Some(host) = first.host() {
                        host.close_browser(1);
                    }
                }
                Step::End => return crate::app::begin_shutdown("a window didn't close"),
            }
            post_delayed_task(ThreadId::UI, Some(&mut QuitTask::new()), TICK_MS);
        }
    }
}

wrap_jsdialog_handler! {
    pub struct LeaveHandler;

    impl JsdialogHandler {
        fn on_before_unload_dialog(
            &self,
            _browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            _is_reload: ::std::os::raw::c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> ::std::os::raw::c_int {
            if crate::app::shutting_down()
                && let Some(callback) = callback
            {
                callback.cont(1, None);
                return 1;
            }
            0 // Chromium asks
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closes_window_after_window_and_never_waits_on_a_stuck_one() {
        let t = Instant::now();
        assert_eq!(step(None, 1, t), Step::Close(1));
        assert_eq!(step(Some((1, t, false)), 1, t + Duration::from_secs(1)), Step::Wait);
        assert_eq!(step(Some((1, t, false)), 1, t + STUCK * 2), Step::Tab(1));
        assert_eq!(step(Some((1, t, true)), 1, t + STUCK * 2), Step::End);
        assert_eq!(step(Some((1, t, true)), 2, t + STUCK * 2), Step::Close(2), "on to the next window");
    }
}
