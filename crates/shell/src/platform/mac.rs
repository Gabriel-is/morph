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
