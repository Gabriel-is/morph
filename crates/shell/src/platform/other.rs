use super::ProcessGuard;
use crate::config::Surface;

pub fn load_cef(_helper: bool) -> ProcessGuard {
    ProcessGuard { inner: None }
}

pub fn install_application() {}

pub(super) fn prepare_surface_impl(_surface: Surface, _background: bool) {}

/// Not yet: test windows show.
pub fn hide_windows() {}

/// No native alert yet; the log has the message.
pub fn tell(_message: &str, _info: &str) {}

/// No native window yet.
pub fn come_forward() {}
pub fn quit_as_person() {}
pub fn end_alert() {}

/// No native prompt yet: refuse (security S1 fails closed).
pub fn ask_allow(_label: &str, _timeout: std::time::Duration) -> Option<bool> {
    None
}

pub fn ask_over(_browser: i32, _message: &str, _info: &str, _yes: &str, _no: &str, _timeout: std::time::Duration) -> Option<bool> {
    None
}

/// Not yet: no app is found, so nothing is opened.
pub fn app_for(_url: &str) -> Option<String> {
    None
}
pub fn open_in_app(_url: &str) {}

/// No native window yet, so nothing to mark.
pub fn show_mark<W>(_browser: i32, _view: W, _say: Option<(&str, &str)>) {}
pub fn drop_mark(_browser: i32) {}

/// No native prompt yet: no answer.
pub fn ask(_message: &str, _info: &str, _yes: &str, _no: &str, _sheet: bool, _timeout: std::time::Duration) -> Option<bool> {
    None
}
