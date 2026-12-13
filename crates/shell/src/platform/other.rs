use super::ProcessGuard;
use crate::config::Surface;

pub fn load_cef(_helper: bool) -> ProcessGuard {
    ProcessGuard { inner: None }
}

pub fn install_application() {}

pub(super) fn prepare_surface_impl(_surface: Surface) {}
