//! CEF application and client handlers for the browser process.

use crate::config::{Config, OFFSCREEN_HEIGHT, OFFSCREEN_WIDTH, Surface};
use cef::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Switches applied to every Chromium process.
fn apply_switches(process_type: Option<&CefString>, cmd: &mut CommandLine, config: &Config) {
    let browser_process = process_type.is_none_or(|t| t.to_string().is_empty());
    if browser_process && crate::cdp_socket::pipe_ready() {
        // Browser-level CDP on fds 3/4, private to this process (cdp_socket.rs).
        cmd.append_switch(Some(&CefString::from("remote-debugging-pipe")));
    }
    for name in [
        "no-first-run",
        "no-default-browser-check",
        "disable-background-networking",
    ] {
        cmd.append_switch(Some(&CefString::from(name)));
    }
    if config.background {
        // A page in a window nobody can see still runs as if they could.
        cmd.append_switch(Some(&CefString::from("disable-backgrounding-occluded-windows")));
    }
    if browser_process {
        no_calls_home(cmd);
        disable_features(cmd, &[APP_COPY]);
        if cmd.has_switch(Some(&CefString::from("test-only-risky-parts"))) == 0 {
            disable_features(cmd, &RISKY_FEATURES);
            add_features(cmd, "disable-blink-features", &RISKY_PAGE_FEATURES);
        } else {
            log!("morph: WARNING: parts of Chromium with known security holes are ON (--test-only-risky-parts)");
        }
    }
    if config.mock_keychain {
        // A public key instead of the real macOS Keychain, so no prompts
        // (security.md, section 5). Never for a profile a person keeps.
        cmd.append_switch(Some(&CefString::from("use-mock-keychain")));
    }
    if browser_process && cmd.has_switch(Some(&CefString::from("test-only-no-tracker-blocking"))) == 0 && !config.handing_over {
        load_websocket_blocking(cmd, &config.profile_dir);
    }
}

/// Chromium's own requests at every launch, which no page asked for (tracking
/// bite H6). `disable-background-networking` doesn't cover these.
const CALLS_HOME: [&str; 3] = [
    "NetworkTimeServiceQuerying", // clients2.google.com/time: compares clocks
    "AimEnabled",                 // www.google.com/async/folae: may this person use Google's AI search?
    "PreconnectToSearch",         // www.google.com: a connection held open for the next search
];

fn no_calls_home(cmd: &mut CommandLine) {
    // update.googleapis.com: component updates. The cost: Chromium's list of
    // revoked certificates is as old as the CEF release Morph is built with.
    cmd.append_switch(Some(&CefString::from("disable-component-update")));
    disable_features(cmd, &CALLS_HOME);
    add_features(cmd, "enable-features", &[STARTUP_DONE]);
}

/// Parts of Chromium that had critical holes, fixed in Chrome 159 but not in
/// the CEF release Morph is built with, and that few pages need
/// (docs/design/security.md, "Behind Chrome's fixes"). Look at the list again
/// at every CEF update.
const RISKY_FEATURES: [&str; 2] = [
    "WebGPUService",    // graphics programs written by pages. WebGL stays
    "BackForwardCache", // keeps the page you left alive, to go back at once. Now Back loads it again
];
const RISKY_PAGE_FEATURES: [&str; 1] = ["BarcodeDetector"];

/// Chromium's copy of the whole app for each running browser (macOS). It keeps
/// a running app's signature valid while an update replaces the app, which
/// Morph never does itself (docs/design/daily-driver.md, decision 2), and it's
/// deleted only at an orderly quit, so each kill or crash left one. Once the
/// app is rebuilt or removed, a copy holds about 390 MB of its own.
const APP_COPY: &str = "MacAppCodeSignClone";

/// Chromium puts low-priority jobs off until it decides startup is done. In
/// about one launch in four it never decides, and they wait for its fallback
/// of 3 minutes; quit before that and they never run. One such job deletes the
/// password file after an import when the person ticked the box for it.
const STARTUP_DONE: &str = "ImprovedStartupBestEffortDelay:StartupDelayFailsafeTimeout/10s";

fn disable_features(cmd: &mut CommandLine, features: &[&str]) {
    add_features(cmd, "disable-features", features);
}

/// Added to the list there is; a second switch would replace it.
fn add_features(cmd: &mut CommandLine, switch: &str, features: &[&str]) {
    let name = CefString::from(switch);
    let asked = CefString::from(&cmd.switch_value(Some(&name))).to_string();
    let all: Vec<&str> = asked.split(',').filter(|f| !f.is_empty()).chain(features.iter().copied()).collect();
    cmd.append_switch_with_value(Some(&name), Some(&CefString::from(all.join(",").as_str())));
}

/// Load the bundled WebSocket-blocking extension, next to any the caller asked for.
fn load_websocket_blocking(cmd: &mut CommandLine, profile: &std::path::Path) {
    let dir = match crate::adblock::websocket_extension(profile) {
        Ok(d) => d,
        Err(e) => {
            log!("morph: WARNING: WebSocket connections to trackers are NOT blocked: {e}");
            return;
        }
    };
    let name = CefString::from("load-extension");
    let mut value = dir.to_string_lossy().to_string();
    let asked = CefString::from(&cmd.switch_value(Some(&name))).to_string();
    if !asked.is_empty() {
        value = format!("{asked},{value}");
    }
    cmd.append_switch_with_value(Some(&name), Some(&CefString::from(value.as_str())));
    crate::adblock::check_websocket_extension(dir);
}

wrap_app! {
    pub struct MorphApp {
        config: Config,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            if let Some(cmd) = command_line {
                apply_switches(process_type, cmd, &self.config);
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(MorphBrowserProcessHandler::new(self.config.clone()))
        }
    }
}

wrap_browser_process_handler! {
    struct MorphBrowserProcessHandler {
        config: Config,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            allow_printing(self.config.surface != Surface::Offscreen);
            crate::picker::configure(self.config.test_pick_file.clone());
            crate::quit::configure(self.config.stuck_windows);
            crate::applinks::configure(self.config.test_app_link);
            crate::tabs::configure(&self.config);
            crate::lists::configure(&self.config);
            crate::session::configure(&self.config);
            assert!(crate::surface::start(&self.config, &mut client(None)), "failed to create browser");
        }

        /// Morph was opened again on this profile: show the page here.
        fn on_already_running_app_relaunch(
            &self,
            command_line: Option<&mut CommandLine>,
            _current_directory: Option<&CefString>,
        ) -> ::std::os::raw::c_int {
            let url = command_line.and_then(|c| crate::config::switch(c, "url")).filter(|u| !u.is_empty());
            crate::surface::open_again(url);
            1
        }

        /// A window opened from Chromium's own menu (New Window, New Incognito
        /// Window) gets our handlers as well. Without them it has no tracker
        /// blocking, and Morph can't close it when quitting.
        fn default_client(&self) -> Option<Client> {
            (self.config.surface == Surface::Native).then(|| client(None))
        }

        /// Profiles opened from Chromium's own UI get the worker handler too
        /// (Morph's own window gets it in surface.rs).
        fn default_request_context_handler(&self) -> Option<RequestContextHandler> {
            Some(crate::adblock::WorkerRequestHandler::new())
        }
    }
}

/// Off-screen, the print dialog has no window to open in: `window.print()`
/// waited for it forever, and the page with it. With printing off it returns
/// at once. Saving a page as a PDF over DevTools is separate and still works.
/// Set either way: the profile may remember it from an off-screen run.
fn allow_printing(yes: bool) {
    let mut why = CefString::from(""); // CEF refuses the call without it
    let set = value_create().zip(request_context_get_global_context()).is_some_and(|(mut value, context)| {
        value.set_bool(yes.into());
        context.set_preference(Some(&CefString::from("printing.enabled")), Some(&mut value), Some(&mut why)) != 0
    });
    if !set {
        log!("morph: WARNING: could not turn printing {} ({why})", if yes { "on" } else { "off; a page that prints will hang" });
    }
}

/// Called once with the browser a client was made for.
type Opened = Box<dyn FnOnce(&Browser)>;

/// Morph's handlers for a new browser.
pub fn client(opened: Option<Opened>) -> Client {
    let opened = Rc::new(RefCell::new(opened));
    MorphClient::new(
        OffscreenRenderHandler::new(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT),
        MorphLifeSpanHandler::new(opened.clone()),
        MorphLoadHandler::new(opened),
    )
}

wrap_client! {
    pub struct MorphClient {
        render_handler: RenderHandler,
        life_span_handler: LifeSpanHandler,
        load_handler: LoadHandler,
    }

    impl Client {
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(crate::adblock::BlockingRequestHandler::new())
        }

        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.render_handler.clone())
        }

        fn dialog_handler(&self) -> Option<DialogHandler> {
            crate::picker::handler()
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(crate::quit::LeaveHandler::new())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.load_handler.clone())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            hears_life_span().then(|| self.life_span_handler.clone())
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
    /// How many are about to say they closed.
    static LEAVING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

wrap_life_span_handler! {
    pub struct MorphLifeSpanHandler {
        opened: Rc<RefCell<Option<Opened>>>,
    }

    impl LifeSpanHandler {
        /// A tab opened by an off-screen page is off-screen too. Left alone,
        /// CEF gives it a real window, on the screen of whoever is there.
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            _target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let offscreen = browser.and_then(|b| b.host()).is_some_and(|h| h.is_window_rendering_disabled() != 0);
            if let Some(info) = window_info.filter(|_| offscreen) {
                info.windowless_rendering_enabled = true as _;
            }
            0 // let it open
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                arrived(b, &self.opened);
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                LEAVING.set(LEAVING.get().saturating_sub(1));
                left(b.identifier());
            }
        }
    }
}

// How a visible Morph gets Chromium's own tabs.
//
// CEF asks the client for a life-span handler before a page opens a tab, and
// if it gets one, puts the tab in a new window, whatever the page or the
// person asked for (`CefBrowserInfoManager::CanCreateWindow`, CEF 158). With
// none, it leaves the tab to Chromium: a link gets a tab, Cmd-click a tab in
// the background, and a popup a window of the size it wants.
//
// So in a window Morph has no such handler, except to hear of its first
// browser and of ones closing. A new browser shows itself by starting to load,
// which comes before its first request.
wrap_load_handler! {
    struct MorphLoadHandler {
        opened: Rc<RefCell<Option<Opened>>>,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            _is_loading: ::std::os::raw::c_int,
            _can_go_back: ::std::os::raw::c_int,
            _can_go_forward: ::std::os::raw::c_int,
        ) {
            if let Some(b) = browser.filter(|_| !crate::cdp_socket::offscreen()) {
                arrived(b, &self.opened);
            }
        }
    }
}

/// Should CEF have the life-span handler now?
fn hears_life_span() -> bool {
    crate::cdp_socket::offscreen() || LEAVING.get() > 0 || BROWSERS.with(|v| v.borrow().is_empty())
}

/// Browsers that are about to say they closed. UI thread.
pub fn leaving() {
    if !crate::cdp_socket::offscreen() {
        LEAVING.set(LEAVING.get() + 1);
    }
}

/// A browser is there. Does nothing if we knew. UI thread.
fn arrived(b: &Browser, opened: &RefCell<Option<Opened>>) {
    if BROWSERS.with(|v| v.borrow().iter().any(|k| k.identifier() == b.identifier())) {
        return;
    }
    let first = BROWSERS.with(|v| v.borrow().is_empty());
    BROWSERS.with(|v| v.borrow_mut().push(b.clone()));
    crate::lenses::install(b, true);
    // The first is the one asked for; a tab it opens shares this handler.
    let opened = opened.borrow_mut().take();
    if let Some(f) = opened {
        f(b);
    }
    // Not from in here: this may be Chromium saying it has begun to load.
    post_task(ThreadId::UI, Some(&mut OpenedTask::new(b.clone())));
    // Too late for `close_all_browsers`, which would wait for it.
    if closing() {
        if let Some(host) = b.host() {
            host.close_browser(1);
        }
    }
    if first {
        crate::cookies::start();
        crate::session::start(b);
        post_delayed_task(ThreadId::UI, Some(&mut ReapTask::new()), REAP_MS);
    }
    if first && crate::cdp_socket::enabled() {
        crate::cdp_socket::start();
    }
    OPEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// A browser is gone. UI thread.
fn left(id: i32) {
    crate::marks::forget(id);
    crate::hide::forget(id);
    crate::applinks::forget(id);
    let (known, empty) = BROWSERS.with(|v| {
        let mut v = v.borrow_mut();
        let had = v.len();
        v.retain(|b| b.identifier() != id);
        (v.len() < had, v.is_empty())
    });
    if known {
        OPEN.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
    // Last browser gone: the app is done.
    if empty {
        crate::lists::stop();
        quit_message_loop();
    }
}

const REAP_MS: i64 = 1000;

wrap_task! {
    struct OpenedTask {
        browser: Browser,
    }

    impl Task {
        fn execute(&self) {
            crate::surface::opened(&self.browser);
        }
    }
}

wrap_task! {
    // In case one closed without a word: Morph mustn't wait for it to quit.
    struct ReapTask;

    impl Task {
        fn execute(&self) {
            // Whoever was leaving has left: that's one call after the other.
            LEAVING.set(0);
            for b in browsers().iter().filter(|b| b.is_valid() == 0) {
                log!("morph: a tab closed without saying so");
                left(b.identifier());
            }
            post_delayed_task(ThreadId::UI, Some(&mut ReapTask::new()), REAP_MS);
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

/// The open browsers. UI thread only.
pub fn browsers() -> Vec<Browser> {
    BROWSERS.with(|v| v.borrow().clone())
}

/// How many browsers are open, for any thread.
static OPEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static CLOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `close_all_browsers` has run.
pub fn closing() -> bool {
    CLOSING.load(std::sync::atomic::Ordering::Relaxed)
}

/// The ones that keep what they do: not in a private window. UI thread only.
pub fn normal_browsers() -> Vec<Browser> {
    browsers().into_iter().filter(|b| !private(b)).collect()
}

/// A private window keeps nothing on disk, so neither does Morph.
pub fn private(b: &Browser) -> bool {
    let context = b.host().and_then(|h| h.request_context());
    context.is_none_or(|c| CefString::from(&c.cache_path()).to_string().is_empty())
}

/// Orderly shutdown, UI thread only: close every browser; the last
/// `on_before_close` quits the run loop. With none open, quit directly.
pub fn close_all_browsers() {
    CLOSING.store(true, std::sync::atomic::Ordering::Relaxed);
    let open = browsers();
    crate::session::finish();
    // "Leave site?" may already be on show.
    crate::quit::answer_all(true);
    if open.is_empty() {
        crate::lists::stop();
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

static POLICY: std::sync::OnceLock<ShutdownPolicy> = std::sync::OnceLock::new();
static SHUTTING_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_shutdown_policy(policy: ShutdownPolicy) {
    let _ = POLICY.set(policy);
}

/// `begin_shutdown` has run: nothing gets to ask any more.
pub fn shutting_down() -> bool {
    SHUTTING_DOWN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Start an orderly shutdown (signal, lifeline EOF, idle timeout): close
/// the browsers and arm the deadline. Safe from any thread; only the first
/// call does anything.
pub fn begin_shutdown(reason: &str) {
    use std::sync::atomic::Ordering;
    if SHUTTING_DOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    log!("morph: {reason}, shutting down");
    // One left open would hold the UI thread.
    crate::platform::end_alert();
    if !arm_deadline().stall {
        let mut task = ShutdownTask::new();
        post_task(ThreadId::UI, Some(&mut task));
    }
}

/// The last window has closed, and only CEF's own shutdown is left. That gets
/// the deadline too, however the windows were closed.
pub fn loop_ended() {
    if arm_deadline().stall {
        std::thread::sleep(std::time::Duration::MAX);
    }
}

/// From the first call on, Morph ends within the deadline.
fn arm_deadline() -> ShutdownPolicy {
    static ARMED: std::sync::Once = std::sync::Once::new();
    let policy = POLICY.get().cloned().unwrap_or(ShutdownPolicy {
        scratch: None,
        deadline: std::time::Duration::from_secs(10),
        stall: false,
    });
    let scratch = policy.scratch.clone();
    let deadline = policy.deadline;
    ARMED.call_once(|| {
        std::thread::spawn(move || {
            std::thread::sleep(deadline);
            log!("morph: shutdown did not finish in {} ms; exiting with {} still open", deadline.as_millis(), OPEN.load(std::sync::atomic::Ordering::Relaxed));
            hard_exit(1, &scratch);
        });
    });
    policy
}

/// Turn termination signals into an orderly CEF shutdown, so `main` gets to
/// clean up. A second signal exits immediately; the deadline covers hangs.
/// `quit_on_usr2` (`--test-only-quit-signal`): SIGUSR2 stands in for Cmd-Q.
pub fn install_signal_shutdown(quit_on_usr2: bool) {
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
    if quit_on_usr2 {
        signals.add_signal(signal_hook::consts::SIGUSR2).expect("install the test signal");
    }
    std::thread::spawn(move || {
        let mut seen = 0;
        for sig in signals.forever() {
            if sig == signal_hook::consts::SIGUSR2 {
                crate::platform::quit_as_person();
                continue;
            }
            seen += 1;
            if seen > 1 {
                log!("morph: second signal {sig}, exiting now");
                let scratch = POLICY.get().and_then(|p| p.scratch.clone());
                hard_exit(130, &scratch);
            }
            begin_shutdown(&format!("signal {sig}"));
        }
    });
}

/// Move the lifeline to a high fd, close-on-exec, and return it. Must run
/// before CEF spawns its helper processes, so they never inherit (and keep
/// open) the pipe, and before the CDP pipe takes fds 3 and 4 (callers pass
/// the lifeline on fd 3).
pub fn protect_lifeline(fd: i32) -> i32 {
    // SAFETY: fcntl/close on an fd we were handed. If the move fails, keep
    // the original, at least marked close-on-exec.
    unsafe {
        let moved = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 10);
        if moved < 0 {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            return fd;
        }
        libc::close(fd);
        moved
    }
}

/// Lifeline (security design decision 7): `fd` is the read end of a pipe from
/// whoever launched us. When it hits EOF, our controller is gone, so shut down.
/// Start after CEF is initialised, so the shutdown task can be posted.
pub fn watch_lifeline(fd: i32) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        loop {
            // SAFETY: reading into a local buffer from an fd we own.
            let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n == 0 || (n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted) {
                break; // EOF or a hard error: the parent is gone
            }
        }
        begin_shutdown("lifeline closed");
    });
}

/// Idle exit (decision S3): quit after `idle` with no client on the CDP socket.
pub fn watch_idle(idle: std::time::Duration) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if let Some(since) = crate::cdp_socket::idle_since() {
            if since.elapsed() >= idle {
                begin_shutdown(&format!("idle for {} with no client", crate::config::human(idle)));
                return;
            }
        }
    });
}
