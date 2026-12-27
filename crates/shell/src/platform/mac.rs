//! macOS: load the CEF framework from the app bundle and install an
//! `NSApplication` subclass that speaks `CefAppProtocol`, which Chromium requires.

use super::ProcessGuard;
use crate::config::Surface;
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, extern_methods, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObjectProtocol},
    sel,
};
use objc2_app_kit::{
    NSApp, NSApplication, NSApplicationActivationPolicy, NSAutoresizingMaskOptions, NSBezelStyle, NSBox, NSBoxType, NSButton, NSColor, NSControlSize,
    NSEvent, NSFont, NSTextField, NSTitlePosition, NSView, NSWorkspace,
};
use objc2_foundation::{NSArray, NSAppleEventDescriptor, NSAppleEventManager, NSObject, NSPoint, NSRect, NSSize, NSString, NSURL};
use std::cell::Cell;

pub fn load_cef(helper: bool) -> ProcessGuard {
    let exe = std::env::current_exe().expect("current_exe");
    let loader = cef::library_loader::LibraryLoader::new(&exe, helper);
    assert!(loader.load(), "failed to load the CEF framework");
    ProcessGuard { inner: Some(Box::new(loader)) }
}

#[derive(Default)]
pub struct MorphApplicationIvars {
    handling_send_event: Cell<Bool>,
}

define_class!(
    #[unsafe(super(NSApplication))]
    #[ivars = MorphApplicationIvars]
    pub struct MorphApplication;

    impl MorphApplication {
        #[unsafe(method(sendEvent:))]
        unsafe fn send_event(&self, event: &NSEvent) {
            let was = self.is_handling_send_event();
            if !was {
                self.set_handling_send_event(true);
            }
            let _: () = msg_send![super(self), sendEvent: event];
            if !was {
                self.set_handling_send_event(false);
            }
        }

        /// AppKit installs its own open-file handler in here, so Morph's go in
        /// right after, before the event that launched it is delivered.
        #[unsafe(method(finishLaunching))]
        unsafe fn finish_launching(&self) {
            let _: () = msg_send![super(self), finishLaunching];
            take_links(self.mtm());
        }

        /// Chromium needs to leave its run loop to shut down cleanly, so turn
        /// Cocoa's quit (Cmd-Q, Dock > Quit) into an orderly close instead of
        /// calling exit().
        #[unsafe(method(terminate:))]
        unsafe fn terminate(&self, _sender: Option<&AnyObject>) {
            ask::end();
            crate::quit::requested();
        }

        #[unsafe(method(activateIgnoringOtherApps:))]
        unsafe fn activate_ignoring_other_apps(&self, others: Bool) {
            if !hidden::on() {
                let _: () = msg_send![super(self), activateIgnoringOtherApps: others];
            }
        }

        #[unsafe(method(activate))]
        unsafe fn activate(&self) {
            if !hidden::on() {
                let _: () = msg_send![super(self), activate];
            }
        }

        #[unsafe(method(morphTookFocus:))]
        unsafe fn took_focus(&self, _note: Option<&AnyObject>) {
            log!("morph: a hidden test window took the focus");
        }

        #[unsafe(method(morphEndAlert:))]
        unsafe fn end_alert(&self, _sender: Option<&AnyObject>) {
            ask::end();
        }

        /// Chromium calls this on its own application class when the person
        /// chooses to stay in any "Leave site?". Without it, that choice
        /// crashed Morph.
        #[unsafe(method(cancelTerminate:))]
        unsafe fn cancel_terminate(&self, _sender: Option<&AnyObject>) {
            crate::quit::stayed();
        }
    }

    unsafe impl CrAppControlProtocol for MorphApplication {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn _set_handling_send_event(&self, value: Bool) {
            self.ivars().handling_send_event.set(value);
        }
    }

    unsafe impl CrAppProtocol for MorphApplication {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn _is_handling_send_event(&self) -> Bool {
            self.ivars().handling_send_event.get()
        }
    }

    unsafe impl CefAppProtocol for MorphApplication {}
);

impl MorphApplication {
    extern_methods! {
        #[unsafe(method(sharedApplication))]
        fn shared_application() -> Retained<Self>;

        #[unsafe(method(setHandlingSendEvent:))]
        fn set_handling_send_event(&self, value: bool);

        #[unsafe(method(isHandlingSendEvent))]
        fn is_handling_send_event(&self) -> bool;
    }
}

/// Must run before anything touches `NSApp`.
pub fn install_application() {
    let _ = MorphApplication::shared_application();
    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    assert!(
        NSApp(mtm).isKindOfClass(MorphApplication::class()),
        "NSApp was created before MorphApplication"
    );
}

pub(super) fn prepare_surface_impl(surface: Surface, background: bool) {
    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    let policy = match surface {
        // Off-screen: no Dock icon, no menu bar, never steals focus.
        Surface::Offscreen => NSApplicationActivationPolicy::Prohibited,
        // No Dock icon. (With `Prohibited`, macOS now and then never put the
        // window on screen, so its page got no clicks.)
        Surface::Native if background => NSApplicationActivationPolicy::Accessory,
        Surface::Native => NSApplicationActivationPolicy::Regular,
    };
    NSApp(mtm).setActivationPolicy(policy);
}

/// Tests' windows: nobody sees them, and they never take the focus or a click.
/// Call before there are any. Main thread.
pub fn hide_windows() {
    hidden::start();
}

mod hidden {
    use objc2::runtime::{AnyObject, Bool, Imp, Sel};
    use objc2::{ClassType, MainThreadMarker, msg_send, sel};
    use objc2_app_kit::{NSApp, NSApplication, NSWindow};
    use objc2_foundation::{NSRect, NSString};
    use std::sync::OnceLock;

    type Init = extern "C-unwind" fn(*mut AnyObject, Sel, NSRect, usize, usize, Bool) -> *mut AnyObject;
    type SetAlpha = extern "C-unwind" fn(*mut AnyObject, Sel, f64);
    type SetIgnores = extern "C-unwind" fn(*mut AnyObject, Sel, Bool);

    static THEIRS: OnceLock<(Init, SetAlpha, SetIgnores)> = OnceLock::new();

    pub fn on() -> bool {
        THEIRS.get().is_some()
    }

    // Every kind of window (Chromium's, alerts, menus) is made by this one.
    extern "C-unwind" fn init(this: *mut AnyObject, cmd: Sel, frame: NSRect, style: usize, backing: usize, defer: Bool) -> *mut AnyObject {
        let (make, set_alpha, set_ignores) = THEIRS.get().unwrap();
        let window = make(this, cmd, frame, style, backing, defer);
        if !window.is_null() {
            set_alpha(window, sel!(setAlphaValue:), 0.0);
            set_ignores(window, sel!(setIgnoresMouseEvents:), Bool::YES);
        }
        window
    }

    // Chromium fades some windows in.
    extern "C-unwind" fn alpha(this: *mut AnyObject, cmd: Sel, _: f64) {
        THEIRS.get().unwrap().1(this, cmd, 0.0);
    }

    extern "C-unwind" fn ignores(this: *mut AnyObject, cmd: Sel, _: Bool) {
        THEIRS.get().unwrap().2(this, cmd, Bool::YES);
    }

    // The other ways an app brings itself to the front. macOS only sometimes
    // allows them (it depends on what the person is doing), so refuse always.
    extern "C-unwind" fn stay_back(_: *mut AnyObject, _: Sel, _: usize) -> Bool {
        Bool::NO
    }

    extern "C-unwind" fn stay_back_from(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: usize) -> Bool {
        Bool::NO
    }

    extern "C-unwind" fn not_now(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {}

    pub fn start() {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        if on() {
            return;
        }
        let method = |s: Sel| NSWindow::class().instance_method(s).expect("NSWindow has this method");
        let (make, set_alpha, set_ignores) =
            (method(sel!(initWithContentRect:styleMask:backing:defer:)), method(sel!(setAlphaValue:)), method(sel!(setIgnoresMouseEvents:)));
        // SAFETY: the types above are these methods' own (NSWindow.h), for the
        // old functions and the new ones. Main thread, before any window.
        unsafe {
            let _ = THEIRS.set((
                std::mem::transmute::<Imp, Init>(make.implementation()),
                std::mem::transmute::<Imp, SetAlpha>(set_alpha.implementation()),
                std::mem::transmute::<Imp, SetIgnores>(set_ignores.implementation()),
            ));
            make.set_implementation(std::mem::transmute::<Init, Imp>(init));
            set_alpha.set_implementation(std::mem::transmute::<SetAlpha, Imp>(alpha));
            set_ignores.set_implementation(std::mem::transmute::<SetIgnores, Imp>(ignores));
            // AppKit brings every app forward soon after it starts, and by its
            // own way in. Should a later macOS rename it, test 46 says so.
            if let Some(m) = NSApplication::class().instance_method(sel!(_activateWithInfo:)) {
                m.set_implementation(std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject), Imp>(not_now));
            }
            let app = objc2::class!(NSRunningApplication);
            if let Some(m) = app.instance_method(sel!(activateWithOptions:)) {
                m.set_implementation(std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel, usize) -> Bool, Imp>(stay_back));
            }
            if let Some(m) = app.instance_method(sel!(activateFromApplication:options:)) {
                m.set_implementation(std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, usize) -> Bool, Imp>(stay_back_from));
            }
            // The harness fails a test whose Morph says it took the focus.
            let center: *mut AnyObject = msg_send![objc2::class!(NSNotificationCenter), defaultCenter];
            let nil: Option<&AnyObject> = None;
            let _: () = msg_send![center, addObserver: &*NSApp(mtm), selector: sel!(morphTookFocus:), name: &*NSString::from_str("NSApplicationDidBecomeActiveNotification"), object: nil];
        }
    }
}

define_class!(
    // Receives the links and files macOS asks Morph to open.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Opener;

    impl Opener {
        #[unsafe(method(openLink:reply:))]
        fn open_link(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            if let Some(url) = subject(event).and_then(|d| d.stringValue()) {
                crate::surface::open_link(&url.to_string());
            }
        }

        #[unsafe(method(openFiles:reply:))]
        fn open_files(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            let Some(files) = subject(event) else { return };
            // One file may come as itself rather than a list of one.
            let one = files.fileURLValue().into_iter();
            let many = (1..=files.numberOfItems()).filter_map(|i| files.descriptorAtIndex(i)?.fileURLValue());
            let mut urls: Vec<String> = one.chain(many).filter_map(|u| Some(u.absoluteString()?.to_string())).collect();
            urls.dedup();
            for url in urls {
                crate::surface::open_file(&url);
            }
        }
    }
);

const fn four(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

/// What the event is about (`keyDirectObject`): a link, or a list of files.
fn subject(event: &NSAppleEventDescriptor) -> Option<Retained<NSAppleEventDescriptor>> {
    // SAFETY: takes a four-character code, returns a descriptor or nil.
    unsafe { msg_send![event, paramDescriptorForKeyword: four(b"----")] }
}

/// Take the links and files macOS sends (a clicked link, `open -a Morph`).
fn take_links(mtm: MainThreadMarker) {
    // SAFETY: a plain init of an NSObject subclass with no state.
    let opener: Retained<Opener> = unsafe { msg_send![Opener::alloc(mtm), init] };
    let manager = NSAppleEventManager::sharedAppleEventManager();
    // SAFETY: both methods exist on Opener and take (event, reply).
    unsafe {
        let _: () = msg_send![&manager, setEventHandler: &*opener, andSelector: sel!(openLink:reply:), forEventClass: four(b"GURL"), andEventID: four(b"GURL")];
        let _: () = msg_send![&manager, setEventHandler: &*opener, andSelector: sel!(openFiles:reply:), forEventClass: four(b"aevt"), andEventID: four(b"odoc")];
    }
    // The manager doesn't keep its handler; this one lives as long as Morph.
    std::mem::forget(opener);
}

/// Say something in an alert before Chromium is running. Main thread.
pub fn tell(message: &str, info: &str) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    NSApp(mtm).setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let alert = objc2_app_kit::NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(message));
    alert.setInformativeText(&NSString::from_str(info));
    #[allow(deprecated)]
    NSApp(mtm).activateIgnoringOtherApps(true);
    alert.runModal();
}

/// Tell the application something, on the main thread, also while an alert is
/// up. Any thread.
fn tell_app(what: objc2::runtime::Sel) {
    let modes = NSArray::from_slice(&[&*NSString::from_str("kCFRunLoopDefaultMode"), &*NSString::from_str("NSEventTrackingRunLoopMode"), &*NSString::from_str("NSModalPanelRunLoopMode")]);
    // SAFETY: Morph's application exists from the start, and takes `what` with
    // one argument, which may be nil.
    unsafe {
        let app: *mut AnyObject = msg_send![NSApplication::class(), sharedApplication];
        let nil: Option<&AnyObject> = None;
        let _: () = msg_send![app, performSelectorOnMainThread: what, withObject: nil, waitUntilDone: false, modes: &*modes];
    }
}

/// What Cmd-Q and Dock > Quit do. Any thread.
pub fn quit_as_person() {
    tell_app(sel!(terminate:));
}

/// Take down the question that stops everything else, if one is up: nobody
/// answered. Any thread.
pub fn end_alert() {
    tell_app(sel!(morphEndAlert:));
}

/// Bring Morph's windows to the front (not in tests' background mode).
pub fn come_forward() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApp(mtm);
    if app.activationPolicy() == NSApplicationActivationPolicy::Regular {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

/// The app that opens this kind of link ("Mail"), unless it's Morph.
pub fn app_for(url: &str) -> Option<String> {
    let url = NSURL::URLWithString(&NSString::from_str(url))?;
    let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url)?.path()?.to_string();
    let me = std::env::current_exe().ok()?;
    let name = app.trim_end_matches('/').rsplit('/').next()?.trim_end_matches(".app").to_string();
    (!me.starts_with(&app) && !name.is_empty()).then_some(name)
}

pub fn open_in_app(url: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

thread_local! {
    /// The mark on each browser's page, by browser id. UI thread only.
    static SHOWN: std::cell::RefCell<std::collections::BTreeMap<i32, Retained<NSBox>>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

define_class!(
    // The mark's button. Its tag is the browser id.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    struct MarkButton;

    impl MarkButton {
        #[unsafe(method(pressMark:))]
        fn press_mark(&self, _sender: Option<&AnyObject>) {
            crate::marks::press(self.tag() as i32);
        }
    }
);

/// Show `say` (words, button) over the bottom right of a browser's page, or
/// nothing. It's part of the page's own native view, so it moves and hides
/// with its tab, but it sits above everything the page draws. UI thread.
pub fn show_mark(browser: i32, view: *mut std::ffi::c_void, say: Option<(&str, &str)>) {
    drop_mark(browser);
    let (Some(mtm), Some((words, action))) = (MainThreadMarker::new(), say) else { return };
    // SAFETY: CEF gives the browser's NSView, or null off-screen; the view
    // outlives this call, which runs on the UI thread like CEF's own.
    let Some(page) = (unsafe { view.cast::<NSView>().as_ref() }) else { return };

    let label = NSTextField::labelWithString(&NSString::from_str(words), mtm);
    label.setFont(Some(&NSFont::boldSystemFontOfSize(12.0)));
    label.sizeToFit();
    // SAFETY: a plain init of an NSButton subclass that adds no state.
    let button: Retained<MarkButton> = unsafe { msg_send![MarkButton::alloc(mtm), initWithFrame: NSRect::ZERO] };
    button.setTitle(&NSString::from_str(action));
    button.setBezelStyle(NSBezelStyle::Push);
    button.setControlSize(NSControlSize::Small);
    button.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    button.setTag(browser as isize);
    // SAFETY: the target is the button itself, which has this method.
    unsafe {
        button.setTarget(Some(&button));
        button.setAction(Some(sel!(pressMark:)));
    }
    button.sizeToFit();

    let (text, press) = (label.frame().size, button.frame().size);
    let (pad, gap) = (12.0, 10.0);
    let size = NSSize::new(pad + text.width + gap + press.width + pad, 34.0);
    label.setFrameOrigin(NSPoint::new(pad, ((size.height - text.height) / 2.0).round()));
    button.setFrameOrigin(NSPoint::new(pad + text.width + gap, ((size.height - press.height) / 2.0).round()));

    let area = page.bounds().size;
    let y = if page.isFlipped() { area.height - size.height - 16.0 } else { 16.0 };
    let pill = NSBox::initWithFrame(NSBox::alloc(mtm), NSRect::new(NSPoint::new(area.width - size.width - 20.0, y), size));
    pill.setBoxType(NSBoxType::Custom);
    pill.setTitlePosition(NSTitlePosition::NoTitle);
    pill.setCornerRadius(size.height / 2.0);
    pill.setBorderWidth(1.0);
    pill.setBorderColor(&NSColor::separatorColor());
    pill.setFillColor(&NSColor::windowBackgroundColor());
    pill.setContentViewMargins(NSSize::new(0.0, 0.0));
    if let Some(content) = pill.contentView() {
        content.addSubview(&label);
        content.addSubview(&button);
    }
    // Stay in that corner when the window is resized.
    let below = if page.isFlipped() { NSAutoresizingMaskOptions::ViewMinYMargin } else { NSAutoresizingMaskOptions::ViewMaxYMargin };
    pill.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin | below);
    page.addSubview(&pill);
    SHOWN.with(|s| s.borrow_mut().insert(browser, pill));
}

pub fn drop_mark(browser: i32) {
    if let Some(pill) = SHOWN.with(|s| s.borrow_mut().remove(&browser)) {
        pill.removeFromSuperview();
    }
}

/// Security S1: "<label> wants to control Morph. Allow?" as a native alert
/// on the main (CEF UI) thread. Returns None if nobody answers in `timeout`.
pub fn ask_allow(label: &str, timeout: std::time::Duration) -> Option<bool> {
    ask(
        &format!("{label} wants to control Morph."),
        "It will be able to read every page and act as you: click, type, and use your logged-in sites. \
         \"Allow\" is remembered for this program.",
        "Allow",
        "Don't Allow",
        false,
        timeout,
    )
}

/// A native two-button alert on the main (CEF UI) thread: Some(true) for
/// `yes`, Some(false) for `no`, None if nobody answers in `timeout`.
/// Call from any thread but the UI thread.
///
/// `sheet`: show it attached to the front Morph window, without blocking
/// the browser (pages and agents keep running while the person decides).
/// No window means no answer. Otherwise it's app-modal, which stops the UI
/// thread until answered (fine before anything runs, as for S1).
///
/// On a sheet, Return doesn't press `yes`: a page can bring one up while the
/// person is typing.
pub fn ask(message: &str, info: &str, yes: &str, no: &str, sheet: bool, timeout: std::time::Duration) -> Option<bool> {
    ask_on(sheet.then_some(0), message, info, yes, no, timeout)
}

/// `ask` with a sheet on this browser's own window (no window, no answer), and
/// Escape for `no`.
pub fn ask_over(browser: i32, message: &str, info: &str, yes: &str, no: &str, timeout: std::time::Duration) -> Option<bool> {
    ask_on(Some(browser), message, info, yes, no, timeout)
}

fn ask_on(sheet: Option<i32>, message: &str, info: &str, yes: &str, no: &str, timeout: std::time::Duration) -> Option<bool> {
    let (tx, rx) = std::sync::mpsc::channel();
    let text = [message, info, yes, no].map(str::to_string);
    let reply = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
    // Only for the kind that's taken back below. The task holds the sender:
    // with no window to ask on, that ends the wait.
    let taken_back = sheet.is_none().then(|| reply.clone());
    let mut task = ask::AskTask::new(text, sheet, reply);
    cef::post_task(cef::ThreadId::UI, Some(&mut task));
    drop(task);
    let answer = rx.recv_timeout(timeout).ok();
    if let (None, Some(reply)) = (answer, taken_back) {
        reply.lock().unwrap().take(); // not up yet: it stays away
        end_alert();
    }
    answer
}

mod ask {
use cef::*;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApp, NSView, NSWindow};

fn window_of(browser: i32) -> Option<objc2::rc::Retained<NSWindow>> {
    let host = crate::app::browsers().iter().find(|b| b.identifier() == browser)?.host()?;
    // SAFETY: as in show_mark.
    unsafe { host.window_handle().cast::<NSView>().as_ref() }?.window()
}

thread_local! {
    /// An app-modal question is up. Main thread.
    static UP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// End it, unanswered. Main thread.
pub fn end() {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSModalResponseAbort};
    let Some(mtm) = MainThreadMarker::new().filter(|_| UP.get()) else { return };
    let app = NSApp(mtm);
    app.stopModalWithCode(NSModalResponseAbort);
    // It only looks up from its wait at the next event.
    let none: Option<&objc2::runtime::AnyObject> = None;
    // SAFETY: AppKit's own signature; an application event may have no context.
    let event: Option<objc2::rc::Retained<NSEvent>> = unsafe {
        objc2::msg_send![objc2::class!(NSEvent), otherEventWithType: NSEventType::ApplicationDefined, location: objc2_foundation::NSPoint::new(0.0, 0.0),
            modifierFlags: NSEventModifierFlags::empty(), timestamp: 0f64, windowNumber: 0isize, context: none, subtype: 0i16, data1: 0isize, data2: 0isize]
    };
    if let Some(event) = event {
        app.postEvent_atStart(&event, true);
    }
}

wrap_task! {
    pub struct AskTask {
        // Message, informative text, yes button, no button.
        text: [String; 4],
        // The browser to attach to, or 0 for the front window.
        sheet: Option<i32>,
        reply: std::sync::Arc<std::sync::Mutex<Option<std::sync::mpsc::Sender<bool>>>>,
    }

    impl Task {
        fn execute(&self) {
            use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSModalResponseAbort};
            use objc2_foundation::NSString;
            let Some(mtm) = MainThreadMarker::new() else { return };
            let [message, info, yes, no] = &self.text;
            let alert = NSAlert::new(mtm);
            alert.setMessageText(&NSString::from_str(message));
            alert.setInformativeText(&NSString::from_str(info));
            let yes = alert.addButtonWithTitle(&NSString::from_str(yes));
            let no = alert.addButtonWithTitle(&NSString::from_str(no));
            if let Some(browser) = self.sheet {
                yes.setKeyEquivalent(&NSString::from_str(""));
                // Nor Space, where the keyboard moves between buttons.
                alert.window().setInitialFirstResponder(Some(&no));
                if browser != 0 {
                    no.setKeyEquivalent(&NSString::from_str("\u{1b}")); // Escape
                }
                let app = NSApp(mtm);
                let front = || app.keyWindow().or_else(|| app.mainWindow()).or_else(|| app.windows().firstObject());
                let Some(window) = (if browser == 0 { front() } else { window_of(browser) }) else {
                    return; // no window: the reply is dropped, so no answer
                };
                let reply = self.reply.clone();
                let done = block2::RcBlock::new(move |code: objc2_app_kit::NSModalResponse| {
                    if let Some(tx) = reply.lock().unwrap().take() {
                        let _ = tx.send(code == NSAlertFirstButtonReturn);
                    }
                });
                alert.beginSheetModalForWindow_completionHandler(&window, Some(&done));
                return;
            }
            if self.reply.lock().unwrap().is_none() || crate::app::shutting_down() || crate::quit::underway() {
                // Too late, or it would hold up the quit: nobody answers.
                self.reply.lock().unwrap().take();
                return;
            }
            // Or macOS turns Cmd-Q and Dock > Quit away while it's up.
            alert.window().setPreventsApplicationTerminationWhenModal(false);
            #[allow(deprecated)]
            NSApp(mtm).activateIgnoringOtherApps(true);
            UP.set(true);
            let answer = alert.runModal();
            UP.set(false);
            if let Some(tx) = self.reply.lock().unwrap().take()
                && answer != NSModalResponseAbort
            {
                let _ = tx.send(answer == NSAlertFirstButtonReturn);
            }
        }
    }
}
}
