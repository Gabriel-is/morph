//! Test hook (`--test-only-pick-file=<path>`): answer Chromium's "choose a
//! file" panel with this file. The panel belongs to macOS, so a test can't
//! click it. Without the switch Morph leaves the panel alone.

use cef::*;
use std::sync::OnceLock;

static FILE: OnceLock<Option<String>> = OnceLock::new();

pub fn configure(file: Option<String>) {
    let _ = FILE.set(file);
}

/// None, always, without the switch.
pub fn handler() -> Option<DialogHandler> {
    FILE.get()?.clone().map(TestPicker::new)
}

wrap_dialog_handler! {
    pub struct TestPicker {
        file: String,
    }

    impl DialogHandler {
        fn on_file_dialog(
            &self,
            _browser: Option<&mut Browser>,
            _mode: FileDialogMode,
            _title: Option<&CefString>,
            _default_file_path: Option<&CefString>,
            _accept_filters: Option<&mut CefStringList>,
            _accept_extensions: Option<&mut CefStringList>,
            _accept_descriptions: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(callback) = callback else { return 0 };
            log!("morph: picking {} (--test-only-pick-file)", self.file);
            let mut files = CefStringList::new();
            files.append(self.file.as_str());
            callback.cont(Some(&mut files));
            1
        }
    }
}
