use super::ProcessGuard;
use crate::config::Surface;

pub fn load_cef(_helper: bool) -> ProcessGuard {
    ProcessGuard { inner: None }
}

pub fn install_application() {}

pub(super) fn prepare_surface_impl(_surface: Surface, _background: bool) {}

/// No native alert yet; the log has the message.
pub fn tell(_message: &str, _info: &str) {}

/// No native window yet.
pub fn come_forward() {}

/// No native prompt yet: refuse (security S1 fails closed).
pub fn ask_allow(_label: &str, _timeout: std::time::Duration) -> Option<bool> {
    None
}

/// No native window yet.
pub fn place_window<W>(_view: W, _place: crate::popups::Place) -> bool {
    true
}

/// No native window yet, so nothing to mark.
pub fn show_mark<W>(_browser: i32, _view: W, _say: Option<(&str, &str)>) {}
pub fn drop_mark(_browser: i32) {}

/// No native prompt yet: no answer.
pub fn ask(_message: &str, _info: &str, _yes: &str, _no: &str, _sheet: bool, _timeout: std::time::Duration) -> Option<bool> {
    None
}
