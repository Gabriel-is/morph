//! macOS: load the CEF framework from the app bundle and install an
//! `NSApplication` subclass that speaks `CefAppProtocol`, which Chromium requires.

use super::ProcessGuard;
use crate::config::Surface;
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, define_class, extern_methods, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObjectProtocol},
};
use objc2_app_kit::{NSApp, NSApplication, NSApplicationActivationPolicy, NSEvent};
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

        /// Chromium needs to leave its run loop to shut down cleanly, so turn
        /// Cocoa's quit (Cmd-Q, Dock > Quit) into the same orderly close as
        /// SIGTERM instead of calling exit().
        #[unsafe(method(terminate:))]
        unsafe fn terminate(&self, _sender: Option<&AnyObject>) {
            crate::app::begin_shutdown("quit requested (Cmd-Q)");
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

pub(super) fn prepare_surface_impl(surface: Surface) {
    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    let policy = match surface {
        // Off-screen: no Dock icon, no menu bar, never steals focus.
        Surface::Offscreen => NSApplicationActivationPolicy::Prohibited,
        Surface::Native => NSApplicationActivationPolicy::Regular,
    };
    NSApp(mtm).setActivationPolicy(policy);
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
pub fn ask(message: &str, info: &str, yes: &str, no: &str, sheet: bool, timeout: std::time::Duration) -> Option<bool> {
    let (tx, rx) = std::sync::mpsc::channel();
    let text = [message, info, yes, no].map(str::to_string);
    let mut task = ask::AskTask::new(text, sheet, std::sync::Arc::new(std::sync::Mutex::new(Some(tx))));
    cef::post_task(cef::ThreadId::UI, Some(&mut task));
    rx.recv_timeout(timeout).ok()
}

mod ask {
use cef::*;
use objc2::MainThreadMarker;
use objc2_app_kit::NSApp;

wrap_task! {
    pub struct AskTask {
        // Message, informative text, yes button, no button.
        text: [String; 4],
        sheet: bool,
        reply: std::sync::Arc<std::sync::Mutex<Option<std::sync::mpsc::Sender<bool>>>>,
    }

    impl Task {
        fn execute(&self) {
            use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn};
            use objc2_foundation::NSString;
            let Some(mtm) = MainThreadMarker::new() else { return };
            let [message, info, yes, no] = &self.text;
            let alert = NSAlert::new(mtm);
            alert.setMessageText(&NSString::from_str(message));
            alert.setInformativeText(&NSString::from_str(info));
            alert.addButtonWithTitle(&NSString::from_str(yes));
            alert.addButtonWithTitle(&NSString::from_str(no));
            if self.sheet {
                let app = NSApp(mtm);
                let Some(window) = app.keyWindow().or_else(|| app.mainWindow()).or_else(|| app.windows().firstObject()) else {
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
            #[allow(deprecated)]
            NSApp(mtm).activateIgnoringOtherApps(true);
            let answer = alert.runModal() == NSAlertFirstButtonReturn;
            if let Some(tx) = self.reply.lock().unwrap().take() {
                let _ = tx.send(answer);
            }
        }
    }
}
}
