//! The key for a kept profile's saved cookies and passwords (security.md,
//! section 5; daily-driver.md, decision 3).
//!
//! Chromium makes the key and keeps it in the login Keychain, in an item the
//! bundler names for Morph (crates/bundle/src/keychain.rs). Morph only checks,
//! before Chromium starts, that it can be read. If the person says "Deny",
//! Chromium would run on without it and lose the saved sign-ins, so Morph
//! stops instead, with the profile untouched.
//!
//! `<profile>/morph-key` says which key a profile uses, so a profile with a
//! real key is never opened, and its cookies dropped, with the public one.

use crate::config::Config;
use std::path::Path;

const MARK: &str = "morph-key";
const REAL: &str = "keychain";
const PUBLIC: &str = "public";

pub fn prepare(config: &Config) -> Result<(), String> {
    if config.temp_profile || !cfg!(target_os = "macos") {
        return Ok(());
    }
    let mark = config.profile_dir.join(MARK);
    let before = std::fs::read_to_string(&mark).ok();
    if config.mock_keychain {
        if before.as_deref() == Some(REAL) {
            return Err(format!(
                "{} is protected by a key in the Keychain; opening it with --insecure-mock-keychain would lose its saved cookies and passwords. Refusing",
                config.profile_dir.display()
            ));
        }
        log!("morph: WARNING: saved cookies and passwords can be read by anyone who gets this profile's files (--insecure-mock-keychain)");
        return write(&mark, PUBLIC);
    }
    if before.as_deref() != Some(REAL) && config.profile_dir.join("default/Cookies").exists() {
        log!("morph: this profile's cookies and passwords were saved with a public key; you'll need to sign in again, once");
    }
    check(config.no_keychain_prompt)?;
    write(&mark, REAL)
}

fn write(mark: &Path, what: &str) -> Result<(), String> {
    std::fs::write(mark, what).map_err(|e| format!("cannot write {}: {e}", mark.display()))
}

#[cfg(not(target_os = "macos"))]
fn check(_no_prompt: bool) -> Result<(), String> {
    Ok(())
}

/// Read the key, which is when macOS asks the person. No key yet is fine:
/// Chromium makes one. The key is wiped and forgotten.
#[cfg(target_os = "macos")]
fn check(no_prompt: bool) -> Result<(), String> {
    use std::ffi::{c_char, c_void};
    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecKeychainFindGenericPassword(
            keychain: *const c_void,
            service_len: u32,
            service: *const c_char,
            account_len: u32,
            account: *const c_char,
            len: *mut u32,
            data: *mut *mut c_void,
            item: *mut *const c_void,
        ) -> i32;
        fn SecKeychainSetUserInteractionAllowed(state: u8) -> i32;
        fn SecKeychainItemFreeContent(attributes: *const c_void, data: *mut c_void) -> i32;
    }
    /// As in crates/bundle/src/keychain.rs.
    const SERVICE: &str = "MorphApp Safe Storage";
    const ACCOUNT: &str = "Chromium";
    const NOT_FOUND: i32 = -25300;
    if no_prompt {
        // SAFETY: a process-wide setting; no preconditions.
        unsafe { SecKeychainSetUserInteractionAllowed(0) };
    }
    let (mut len, mut data) = (0u32, std::ptr::null_mut::<c_void>());
    // SAFETY: the names are valid for their lengths; null means the default
    // keychains and "no item reference wanted".
    let status = unsafe {
        SecKeychainFindGenericPassword(
            std::ptr::null(),
            SERVICE.len() as u32,
            SERVICE.as_ptr().cast(),
            ACCOUNT.len() as u32,
            ACCOUNT.as_ptr().cast(),
            &mut len,
            &mut data,
            std::ptr::null_mut(),
        )
    };
    if !data.is_null() {
        // SAFETY: Security gave us `len` bytes at `data`, freed right after.
        unsafe {
            libc::memset_s(data, len as usize, 0, len as usize);
            SecKeychainItemFreeContent(std::ptr::null(), data);
        }
    }
    match status {
        0 | NOT_FOUND => Ok(()),
        s => Err(format!(
            "Morph couldn't read \"{SERVICE}\" from your Keychain (error {s}). It holds the key to your saved sign-ins, \
             so Morph didn't open your profile and changed nothing. Open Morph again and choose \"Always Allow\"."
        )),
    }
}
