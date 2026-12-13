//! CEF application and client handlers for the browser process.

use crate::config::{Config, OFFSCREEN_HEIGHT, OFFSCREEN_WIDTH, Surface};
use cef::*;
use std::cell::RefCell;

/// Switches applied to every Chromium process.
fn apply_switches(cmd: &mut CommandLine) {
    for name in [
        // Never touch the real macOS Keychain (no permission prompts in tests).
        "use-mock-keychain",
        "no-first-run",
        "no-default-browser-check",
        "disable-background-networking",
    ] {
        cmd.append_switch(Some(&CefString::from(name)));
    }
}

wrap_app! {
    pub struct MorphApp {
        config: Config,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            if let Some(cmd) = command_line {
                apply_switches(cmd);
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(MorphBrowserProcessHandler::new(self.config.clone(), RefCell::new(None)))
        }
    }
}

wrap_browser_process_handler! {
    struct MorphBrowserProcessHandler {
        config: Config,
        client: RefCell<Option<Client>>,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            let mut client = MorphClient::new(
                OffscreenRenderHandler::new(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT),
                MorphLifeSpanHandler::new(),
            );
            crate::surface::create_browser(&self.config, &mut client);
            *self.client.borrow_mut() = Some(client);
        }
    }
}

wrap_client! {
    pub struct MorphClient {
        render_handler: RenderHandler,
        life_span_handler: LifeSpanHandler,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.render_handler.clone())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.life_span_handler.clone())
        }
    }
}

impl MorphClient {
    /// The render handler is only consulted for windowless browsers.
    pub fn uses_render_handler(surface: Surface) -> bool {
        surface == Surface::Offscreen
    }
}

wrap_render_handler! {
    pub struct OffscreenRenderHandler {
        width: i32,
        height: i32,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                rect.x = 0;
                rect.y = 0;
                rect.width = self.width;
                rect.height = self.height;
            }
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            _type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            _buffer: *const u8,
            _width: ::std::os::raw::c_int,
            _height: ::std::os::raw::c_int,
        ) {
            // Frames are discarded for now; agents read the page through CDP.
        }
    }
}

wrap_life_span_handler! {
    pub struct MorphLifeSpanHandler;

    impl LifeSpanHandler {
        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            // Single-browser shell: closing it ends the app.
            quit_message_loop();
        }
    }
}
