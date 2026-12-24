//! Creates the browser on the configured surface.

use crate::app::MorphClient;
use crate::config::{Config, Surface};
use cef::*;

/// False if CEF refused.
#[must_use]
pub fn create_browser(config: &Config, client: &mut Client) -> bool {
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
    let Some(mut context) = request_context_cef_create_context_shared(
        request_context_get_global_context().as_mut(),
        Some(&mut crate::adblock::WorkerRequestHandler::new()),
    ) else {
        log!("morph: CEF would not make a request context");
        return false;
    };
    browser_host_create_browser(
        Some(&window_info),
        Some(client),
        Some(&url),
        Some(&settings),
        None,
        Some(&mut context),
    ) != 0
}

thread_local! {
    /// Pages waiting for the tab we asked Chromium to open. UI thread only.
    static WAITING: std::cell::RefCell<std::collections::VecDeque<(String, std::time::Instant)>> = const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

/// Morph was opened again while running: open `url` in a new tab and come to
/// the front. An off-screen Morph has no tabs to add to and ignores it. UI thread.
pub fn open_again(url: Option<String>) {
    let open = crate::app::browsers();
    if open.is_empty() {
        // Still starting: the first tab takes it.
        WAITING.with(|w| w.borrow_mut().extend(url.map(|u| (u, std::time::Instant::now()))));
        return;
    }
    let windows = open.iter().filter_map(|b| b.host()).filter(|h| h.is_window_rendering_disabled() == 0);
    let Some(host) = windows.last() else {
        log!("morph: opened again on this profile, but this Morph has no window; ignored");
        return;
    };
    log!("morph: opened again on this profile; using this window");
    crate::platform::come_forward();
    let Some(url) = url else { return };
    // Opened by a link: use the empty tab Morph started with, don't leave it.
    if let [only] = open.as_slice()
        && let Some(frame) = only.main_frame()
        && ["", "about:blank"].contains(&CefString::from(&frame.url()).to_string().as_str())
    {
        frame.load_url(Some(&CefString::from(url.as_str())));
        return;
    }
    WAITING.with(|w| w.borrow_mut().push_back((url, std::time::Instant::now())));
    // Command numbers change between Chromium versions; names don't.
    // SAFETY: the name is a valid C string.
    let new_tab = unsafe { sys::cef_id_for_command_id_name(c"IDC_NEW_TAB".as_ptr()) };
    host.execute_chrome_command(new_tab, WindowOpenDisposition::NEW_FOREGROUND_TAB);
}

/// macOS asks Morph to open a link. Only web pages: any app or page can send
/// these, so nothing local (`file:`) or built in (`chrome:`, `javascript:`).
pub fn open_link(url: &str) {
    if is_web(url) {
        open_again(Some(url.to_string()));
    } else {
        log!("morph: ignored a link that isn't a web page");
    }
}

/// macOS asks Morph to open a file the person picked.
pub fn open_file(url: &str) {
    if url.starts_with("file:///") {
        open_again(Some(url.to_string()));
    }
}

pub fn is_web(url: &str) -> bool {
    let scheme = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("http" | "https"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_web_links() {
        for ok in ["https://example.com/", "HTTP://example.com"] {
            assert!(super::is_web(ok), "{ok}");
        }
        for no in ["file:///etc/passwd", "javascript:alert(1)//://", "chrome://settings", "data:text/html,x", "about:blank", ""] {
            assert!(!super::is_web(no), "{no}");
        }
    }
}

/// A browser (tab) was created: give it the page it was opened for, if any.
pub fn opened(browser: &Browser) {
    // A page's popup isn't the tab we asked for. And if ours never came, don't
    // take over some later tab.
    if browser.is_popup() != 0 {
        return;
    }
    let url = WAITING.with(|w| {
        let mut w = w.borrow_mut();
        w.retain(|(_, at)| at.elapsed() < std::time::Duration::from_secs(10));
        w.pop_front()
    });
    let Some((url, _)) = url else { return };
    if let Some(frame) = browser.main_frame() {
        frame.load_url(Some(&CefString::from(url.as_str())));
    }
}
