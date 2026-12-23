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
