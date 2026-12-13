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
    let ok = browser_host_create_browser(
        Some(&window_info),
        Some(client),
        Some(&url),
        Some(&settings),
        None,
        None,
    );
    assert_eq!(ok, 1, "failed to create browser");
}
