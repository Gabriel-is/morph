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
        fn request_handler(&self) -> Option<RequestHandler> {
            crate::adblock::enabled().then(crate::adblock::BlockingRequestHandler::new)
        }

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

thread_local! {
    /// Open browsers, touched only on the UI thread.
    static BROWSERS: RefCell<Vec<Browser>> = const { RefCell::new(Vec::new()) };
}

wrap_life_span_handler! {
    pub struct MorphLifeSpanHandler;

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                let first = BROWSERS.with(|v| v.borrow().is_empty());
                BROWSERS.with(|v| v.borrow_mut().push(b.clone()));
                if first && crate::cdp_socket::enabled() {
                    if let Some(host) = b.host() {
                        crate::cdp_socket::start(&host);
                    }
                }
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let id = browser.map(|b| b.identifier());
            let empty = BROWSERS.with(|v| {
                let mut v = v.borrow_mut();
                v.retain(|b| Some(b.identifier()) != id);
                v.is_empty()
            });
            // Last browser gone: the app is done.
            if empty {
                quit_message_loop();
            }
        }
    }
}

wrap_task! {
    // Posted to the UI thread on SIGTERM/SIGINT/SIGHUP.
    pub struct ShutdownTask;

    impl Task {
        fn execute(&self) {
            close_all_browsers();
        }
    }
}

/// UI thread only: the first open browser's host.
pub fn first_browser_host() -> Option<BrowserHost> {
    BROWSERS.with(|v| v.borrow().first().and_then(|b| b.host()))
}

/// Orderly shutdown, UI thread only: close every browser; the last
/// `on_before_close` quits the run loop. With none open, quit directly.
pub fn close_all_browsers() {
    let open: Vec<Browser> = BROWSERS.with(|v| v.borrow().clone());
    if open.is_empty() {
        quit_message_loop();
    }
    for b in open {
        if let Some(host) = b.host() {
            host.close_browser(1);
        }
    }
}

/// How shutdown behaves; from the command line (see config.rs).
#[derive(Clone)]
pub struct ShutdownPolicy {
    /// Our own temp profile, removed on every exit path.
    pub scratch: Option<std::path::PathBuf>,
    /// After the first signal, force-exit if orderly shutdown takes longer.
    pub deadline: std::time::Duration,
    /// Test hook: make the orderly close never finish (to test the deadline
    /// and the second-signal path). `--test-only-stall-shutdown`.
    pub stall: bool,
}

/// Exit right now without running atexit handlers or CEF/C++ destructors,
/// which can deadlock in a hung process (seen 2026-12-13: a wedged instance
/// ignored two SIGTERMs and held 3.7 GB). Removes our temp profile first.
pub fn hard_exit(code: i32, scratch: &Option<std::path::PathBuf>) -> ! {
    if let Some(dir) = scratch {
        let _ = std::fs::remove_dir_all(dir);
    }
    crate::cdp_socket::cleanup();
    // SAFETY: _exit is async-signal-safe and never returns.
    unsafe { libc::_exit(code) }
}

/// Turn termination signals into an orderly CEF shutdown, so `main` gets to
/// clean up. A second signal, or the deadline expiring, exits immediately.
pub fn install_signal_shutdown(policy: ShutdownPolicy) {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    // Chromium installs its own handlers during initialize, which exit the
    // process without returning from the run loop. signal-hook would chain to
    // them, so drop them first and own these signals outright.
    for sig in [SIGTERM, SIGINT, SIGHUP] {
        // SAFETY: resetting a disposition to SIG_DFL before any handler of ours exists.
        unsafe { libc::signal(sig, libc::SIG_DFL) };
    }
    let mut signals = signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP])
        .expect("install signal handlers");
    std::thread::spawn(move || {
        let mut seen = 0;
        for sig in signals.forever() {
            seen += 1;
            if seen > 1 {
                eprintln!("morph: second signal {sig}, exiting now");
                hard_exit(130, &policy.scratch);
            }
            eprintln!("morph: signal {sig}, closing browsers");
            // Deadline: orderly shutdown must finish in time, or we cut it off.
            let deadline = policy.deadline;
            let scratch = policy.scratch.clone();
            std::thread::spawn(move || {
                std::thread::sleep(deadline);
                eprintln!("morph: shutdown did not finish in {} ms; exiting", deadline.as_millis());
                hard_exit(1, &scratch);
            });
            if !policy.stall {
                let mut task = ShutdownTask::new();
                post_task(ThreadId::UI, Some(&mut task));
            }
        }
    });
}
