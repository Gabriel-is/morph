//! Windows a page opens at a size of its own (`window.open` with
//! `width=500,height=600`), as sign-in windows are.
//!
//! CEF leaves placing them to the app: without this they came up as big as
//! the main window, and `resizeTo` and `moveTo` did nothing.

use cef::*;
use std::cell::RefCell;
use std::collections::BTreeSet;

thread_local! {
    /// Browsers in a window of their own. UI thread only.
    static POPUPS: RefCell<BTreeSet<i32>> = const { RefCell::new(BTreeSet::new()) };
}

/// Smaller than this and a window can hide what it is (Chromium's limit too).
const SMALLEST: i32 = 100;

/// Where a page wants its window, in points from the top left of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub at: Option<(i32, i32)>,
    pub size: Option<(i32, i32)>,
    /// The size is the page's own, without the window's bars (`window.open`),
    /// not the whole window's (`resizeTo`).
    pub inside: bool,
}

impl Place {
    fn asked(f: &PopupFeatures) -> Self {
        let both = |x_set: i32, x: i32, y_set: i32, y: i32| (x_set != 0 && y_set != 0).then_some((x, y));
        Place { at: both(f.x_set, f.x, f.y_set, f.y), size: both(f.width_set, f.width, f.height_set, f.height), inside: true }
    }
}

/// The client for a popup, if it gets a window of its own.
pub fn client(features: &PopupFeatures) -> Option<Client> {
    let place = Place::asked(features);
    (features.is_popup != 0).then(|| {
        crate::app::client(Some(Box::new(move |browser| {
            POPUPS.with(|p| p.borrow_mut().insert(browser.identifier()));
            put(browser, place, TRIES);
        })))
    })
}

/// A page moves or resizes its window. True if it's a popup, and done.
pub fn moved(browser: &Browser, to: &Rect) -> bool {
    let ours = POPUPS.with(|p| p.borrow().contains(&browser.identifier()));
    if ours {
        put(browser, Place { at: Some((to.x, to.y)), size: Some((to.width, to.height)), inside: false }, 0);
    }
    ours
}

/// A new browser's window comes a moment later: try every 10 ms, for 2 s.
const TRIES: u32 = 200;

fn put(browser: &Browser, place: Place, tries: u32) {
    if (place.at, place.size) == (None, None) {
        return;
    }
    let Some(host) = browser.host().filter(|h| h.is_window_rendering_disabled() == 0) else { return };
    if !crate::platform::place_window(host.window_handle(), place) && tries > 0 {
        post_delayed_task(ThreadId::UI, Some(&mut PutTask::new(browser.clone(), place, tries - 1)), 10);
    }
}

wrap_task! {
    struct PutTask {
        browser: Browser,
        place: Place,
        tries: u32,
    }

    impl Task {
        fn execute(&self) {
            // Not if it has closed since.
            if POPUPS.with(|p| p.borrow().contains(&self.browser.identifier())) {
                put(&self.browser, self.place, self.tries);
            }
        }
    }
}

pub fn forget(browser: i32) {
    POPUPS.with(|p| p.borrow_mut().remove(&browser));
}

/// Fit a wish on a screen, all from the same corner: `area` is what's free on
/// it, `frame` the room the window's own frame takes, `now` where it is.
/// Returns the whole window's rectangle.
pub fn fit(place: Place, area: Rect, frame: (i32, i32), now: Rect) -> Rect {
    let (w, h) = place.size.map_or((now.width, now.height), |(w, h)| (w.max(SMALLEST).saturating_add(frame.0), h.max(SMALLEST).saturating_add(frame.1)));
    let (width, height) = (w.min(area.width), h.min(area.height));
    let (x, y) = place.at.unwrap_or((now.x, now.y));
    Rect { x: x.min(area.x + area.width - width).max(area.x), y: y.min(area.y + area.height - height).max(area.y), width, height }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn r(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect { x, y, width, height }
    }
    const SCREEN: Rect = r(0, 30, 1440, 870);
    const NOW: Rect = r(40, 60, 1200, 800);

    fn fitted(at: Option<(i32, i32)>, size: Option<(i32, i32)>) -> (i32, i32, i32, i32) {
        let f = fit(Place { at, size, inside: true }, SCREEN, (0, 60), NOW);
        (f.x, f.y, f.width, f.height)
    }

    #[test]
    fn stays_on_the_screen() {
        assert_eq!(fitted(None, Some((500, 600))), (40, 60, 500, 660));
        assert_eq!(fitted(Some((100, 100)), Some((500, 600))), (100, 100, 500, 660));
        assert_eq!(fitted(Some((5000, -5000)), Some((500, 600))), (940, 30, 500, 660), "never off the edge");
        assert_eq!(fitted(None, Some((9999, i32::MAX))), (0, 30, 1440, 870));
        assert_eq!(fitted(None, Some((1, -4))), (40, 60, 100, 160), "never too small to see");
        assert_eq!(fitted(Some((10, 50)), None), (10, 50, 1200, 800));
    }

    #[test]
    fn reads_what_the_page_asked_for() {
        let f = PopupFeatures { is_popup: 1, width: 500, width_set: 1, height: 600, height_set: 1, x: 7, x_set: 1, ..Default::default() };
        assert_eq!(Place::asked(&f), Place { at: None, size: Some((500, 600)), inside: true });
    }
}
