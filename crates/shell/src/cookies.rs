//! Cookie lifetime cap (tracking design A1, bite T1).
//!
//! A site can give your browser an ID cookie that lives for years (login.gov
//! used Rails `cookies.permanent`, ~20 years; Chromium already caps that at
//! 400 days). Morph caps every cookie on a site you haven't kept at
//! `--cookie-cap-days` (default 7). An ID then fades within a week unless
//! you keep coming back, and a site you keep (`--keep-sites`) is unaffected.
//!
//! CEF has no hook that can rewrite a cookie as it's set (by header or by
//! `document.cookie`), so a sweep visits every cookie on the UI thread every
//! `SWEEP` and rewrites long-lived ones with the capped expiry. A cookie can
//! therefore carry its original expiry for at most one sweep interval.
//! The first sweep runs at startup, so a crash can't leave one uncapped.

use cef::*;
use std::sync::{Mutex, OnceLock};

const SWEEP_MS: i64 = 2000;
/// Basetime counts microseconds.
const DAY_US: i64 = 86_400 * 1_000_000;

struct Settings {
    cap_days: u32,
    keep: Vec<String>,
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();
static STARTED: Mutex<bool> = Mutex::new(false);

pub fn configure(cap_days: u32, keep: Vec<String>) {
    if cap_days > 0 {
        let kept = if keep.is_empty() { String::new() } else { format!(", kept: {}", keep.join(", ")) };
        eprintln!("morph: cookies capped at {cap_days} days for sites you haven't kept{kept}");
    } else {
        eprintln!("morph: cookie cap off");
    }
    let _ = SETTINGS.set(Settings { cap_days, keep });
}

/// Start the sweep (once). Called on the UI thread after the first browser.
pub fn start() {
    let Some(s) = SETTINGS.get() else { return };
    if s.cap_days == 0 {
        return;
    }
    let mut started = STARTED.lock().unwrap();
    if !*started {
        *started = true;
        sweep();
    }
}

/// True if `domain` (a cookie's domain, maybe with a leading dot) is one of
/// the kept sites or a subdomain of one.
pub fn kept(domain: &str, keep: &[String]) -> bool {
    let d = domain.trim_start_matches('.').to_ascii_lowercase();
    keep.iter().any(|k| d == *k || d.ends_with(&format!(".{k}")))
}

fn sweep() {
    let Some(s) = SETTINGS.get() else { return };
    if let Some(manager) = cookie_manager_get_global_manager(None) {
        let limit = basetime_now().val + i64::from(s.cap_days) * DAY_US;
        let mut visitor = sweep::CapVisitor::new(limit, s.keep.clone(), manager.clone());
        manager.visit_all_cookies(Some(&mut visitor));
    }
    let mut again = sweep::SweepTask::new();
    post_delayed_task(ThreadId::UI, Some(&mut again), SWEEP_MS);
}

mod sweep {
    use cef::*;

    wrap_task! {
        pub struct SweepTask;
        impl Task {
            fn execute(&self) {
                super::sweep();
            }
        }
    }

    wrap_cookie_visitor! {
        pub struct CapVisitor {
            limit: i64,
            keep: Vec<String>,
            manager: CookieManager,
        }
        impl CookieVisitor {
            fn visit(
                &self,
                cookie: Option<&Cookie>,
                _count: ::std::os::raw::c_int,
                _total: ::std::os::raw::c_int,
                _delete: Option<&mut ::std::os::raw::c_int>,
            ) -> ::std::os::raw::c_int {
                let Some(c) = cookie else { return 1 };
                if c.has_expires == 0 || c.expires.val <= self.limit {
                    return 1;
                }
                let domain = c.domain.to_string();
                if super::kept(&domain, &self.keep) {
                    return 1;
                }
                let mut capped = c.clone();
                capped.expires = Basetime { val: self.limit };
                // A host-only cookie must be re-set with an empty domain, or
                // it would become a domain cookie.
                let host = domain.trim_start_matches('.');
                if !domain.starts_with('.') {
                    capped.domain = CefString::from("");
                }
                let scheme = if c.secure != 0 { "https" } else { "http" };
                let path = c.path.to_string();
                let url = CefString::from(format!("{scheme}://{host}{path}").as_str());
                self.manager.set_cookie(Some(&url), Some(&capped), None);
                1
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::kept;

    #[test]
    fn kept_matches_site_and_subdomains_only() {
        let keep = vec!["example.com".to_string()];
        assert!(kept("example.com", &keep));
        assert!(kept(".example.com", &keep));
        assert!(kept("www.example.com", &keep));
        assert!(!kept("badexample.com", &keep));
        assert!(!kept("example.com.evil.test", &keep));
    }
}
