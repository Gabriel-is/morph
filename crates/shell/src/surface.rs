//! Creates the browser on the configured surface.

use crate::app::MorphClient;
use crate::config::{Config, Surface};
use cef::*;

pub fn create_browser(config: &Config, client: &mut Client) {
    let url = CefString::from(config.url.as_str());
    let settings = BrowserSettings {
        windowless_frame_rate: 30,
        ..Default::default()
    };
    let window_info = match config.surface {
        Surface::Offscreen => WindowInfo {
            windowless_rendering_enabled: true as _,
            ..Default::default()
        },
        Surface::Native => WindowInfo::default(),
    };
    debug_assert_eq!(
        MorphClient::uses_render_handler(config.surface),
        window_info.windowless_rendering_enabled != 0
    );
    // The global context (same profile, cookies and cache) with our handler
    // attached: worker requests belong to no browser, so CEF asks a context
    // sharing their storage. Without this, trackers get through from workers.
    let mut context = request_context_cef_create_context_shared(
        request_context_get_global_context().as_mut(),
        Some(&mut crate::adblock::WorkerRequestHandler::new()),
    )
    .expect("failed to create the request context");
    let ok = browser_host_create_browser(
        Some(&window_info),
        Some(client),
        Some(&url),
        Some(&settings),
        None,
        Some(&mut context),
    );
    assert_eq!(ok, 1, "failed to create browser");
}

thread_local! {
    /// Pages waiting for the tab we asked Chromium to open. UI thread only.
    static WAITING: std::cell::RefCell<std::collections::VecDeque<String>> = const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

/// Morph was opened again while running: open `url` in a new tab and come to
/// the front. An off-screen Morph has no tabs to add to and ignores it. UI thread.
pub fn open_again(url: Option<String>) {
    let windows = crate::app::browsers().into_iter().filter_map(|b| b.host()).filter(|h| h.is_window_rendering_disabled() == 0);
    let Some(host) = windows.last() else {
        log!("morph: opened again on this profile, but this Morph has no window; ignored");
        return;
    };
    log!("morph: opened again on this profile; using this window");
    crate::platform::come_forward();
    let Some(url) = url else { return };
    WAITING.with(|w| w.borrow_mut().push_back(url));
    // Command numbers change between Chromium versions; names don't.
    // SAFETY: the name is a valid C string.
    let new_tab = unsafe { sys::cef_id_for_command_id_name(c"IDC_NEW_TAB".as_ptr()) };
    host.execute_chrome_command(new_tab, WindowOpenDisposition::NEW_FOREGROUND_TAB);
}

/// A browser (tab) was created: give it the page it was opened for, if any.
pub fn opened(browser: &Browser) {
    let Some(url) = WAITING.with(|w| w.borrow_mut().pop_front()) else { return };
    if let Some(frame) = browser.main_frame() {
        frame.load_url(Some(&CefString::from(url.as_str())));
    }
}
