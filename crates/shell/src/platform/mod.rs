//! Per-OS process setup. Everything OS-specific lives behind these functions so
//! the macOS window, Windows and Linux paths drop in without touching the core.

use crate::config::Surface;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(not(target_os = "macos"))]
mod other;
#[cfg(not(target_os = "macos"))]
pub use other::*;

/// Keeps whatever must outlive the CEF run loop (e.g. the macOS library loader).
pub struct ProcessGuard {
    #[allow(dead_code)]
    inner: Option<Box<dyn std::any::Any>>,
}

/// Called after `cef::initialize`, once the surface is known.
pub fn prepare_surface(surface: Surface, background: bool) {
    prepare_surface_impl(surface, background);
}
