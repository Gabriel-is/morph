//! Cmd-Q in a window. Pages with unsaved work get to ask "Leave site?" first,
//! and staying calls the quit off. (A signal, or whoever launched Morph going
//! away, is an order: `app::begin_shutdown` closes everything at once.)
//!
//! Windows close one at a time by Chromium's own Close Window, which asks all
//! of a window's pages before it closes any. With the last one Morph ends.

use cef::*;
use std::cell::Cell;
use std::time::{Duration, Instant};

const TICK_MS: i64 = 100;
/// A window that neither closes nor asks by then is stuck: close by force.
const STUCK: Duration = Duration::from_secs(5);

/// The browser whose window is closing, and since when nobody was asked anything.
type Closing = Option<(i32, Instant)>;

thread_local! {
    /// Some while quitting.
    static QUIT: Cell<Option<Closing>> = const { Cell::new(None) };
    /// "Leave site?" questions on show.
    static ASKING: Cell<usize> = const { Cell::new(0) };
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
    // An alert left open would hold its window. (To a "Leave site?" already
    // open this says stay; it's asked again below.)
    answer_all(false);
    QUIT.set(Some(None));
    post_task(ThreadId::UI, Some(&mut QuitTask::new()));
}

/// Answer every page's open dialog. UI thread.
pub fn answer_all(accept: bool) {
    for host in crate::app::browsers().iter().filter_map(|b| b.host()) {
        crate::marks::send(&host, "Page.handleJavaScriptDialog", serde_json::json!({ "accept": accept }));
    }
}

/// The person chose to stay on a page whose window was closing. UI thread.
pub fn stayed() {
    if QUIT.take().is_some() {
        log!("morph: not quitting: you stayed on a page");
        crate::session::resume();
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Wait,
    /// Close this browser's window.
    Close(i32),
    Force,
}

fn step(closing: Closing, first: i32, now: Instant) -> Step {
    match closing {
        Some((id, since)) if id == first => if now - since > STUCK { Step::Force } else { Step::Wait },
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
            let closing = closing.map(|(id, since)| (id, if ASKING.get() > 0 { now } else { since }));
            QUIT.set(Some(closing));
            match step(closing, first.identifier(), now) {
                Step::Wait => {}
                Step::Close(id) => {
                    QUIT.set(Some(Some((id, now))));
                    // SAFETY: the name is a valid C string.
                    let close = unsafe { sys::cef_id_for_command_id_name(c"IDC_CLOSE_WINDOW".as_ptr()) };
                    if let Some(host) = first.host() {
                        host.execute_chrome_command(close, WindowOpenDisposition::CURRENT_TAB);
                    }
                }
                Step::Force => return crate::app::begin_shutdown("a window didn't close"),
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
            ASKING.set(ASKING.get() + 1);
            0 // Chromium asks
        }

        fn on_dialog_closed(&self, _browser: Option<&mut Browser>) {
            ASKING.set(ASKING.get().saturating_sub(1));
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
        assert_eq!(step(Some((1, t)), 1, t + Duration::from_secs(1)), Step::Wait);
        assert_eq!(step(Some((1, t)), 1, t + STUCK * 2), Step::Force);
        assert_eq!(step(Some((1, t)), 2, t + STUCK * 2), Step::Close(2), "on to the next window");
    }
}
