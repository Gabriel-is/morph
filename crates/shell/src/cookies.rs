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
//!
//! **Signing in keeps a site** (bite T1b, decision 2): a top-level form
//! submit, made with a user gesture, whose body has a password field and a
//! ticked "keep me signed in" box adds the site (its registrable domain) to
//! `<profile>/morph-kept-sites.json`. Forms only send a checkbox when it's
//! ticked, so that box is the user's own choice. Sign-ins done by script
//! (`fetch`, most single-page apps) aren't seen: keep those with
//! `--keep-sites`.

use cef::*;
use std::sync::{Mutex, OnceLock};

const SWEEP_MS: i64 = 2000;
/// Basetime counts microseconds.
const DAY_US: i64 = 86_400 * 1_000_000;

struct Settings {
    cap_days: u32,
    /// `--keep-sites` plus sites learned from sign-ins.
    keep: Mutex<Vec<String>>,
    /// Sites learned from sign-ins (saved; `--keep-sites` never is, so
    /// dropping a flag really un-keeps the site).
    learned: Mutex<Vec<String>>,
    /// Where learned sites are saved, so they stay kept across runs.
    file: std::path::PathBuf,
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();
static STARTED: Mutex<bool> = Mutex::new(false);

pub fn configure(cap_days: u32, mut keep: Vec<String>, profile: &std::path::Path) {
    let file = profile.join("morph-kept-sites.json");
    let learned: Vec<String> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    for k in &learned {
        if !keep.contains(k) {
            keep.push(k.clone());
        }
    }
    if cap_days > 0 {
        let kept = if keep.is_empty() { String::new() } else { format!(", kept: {}", keep.join(", ")) };
        eprintln!("morph: cookies capped at {cap_days} days for sites you haven't kept{kept}");
    } else {
        eprintln!("morph: cookie cap off");
    }
    let _ = SETTINGS.set(Settings { cap_days, keep: Mutex::new(keep), learned: Mutex::new(learned), file });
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
        let keep = s.keep.lock().unwrap().clone();
        let mut visitor = sweep::CapVisitor::new(limit, keep, manager.clone());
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

/// A user-gesture POST navigation that may be a sign-in: (url, when).
/// `on_before_browse` knows about the gesture but has no body yet;
/// `on_before_resource_load` has the body but no gesture. This links them.
static PENDING: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);

/// A top-level navigation is about to start (UI thread). `from` is the URL
/// of the page the navigation leaves.
///
/// Only a same-site POST counts: otherwise any page could, on a click,
/// submit a hidden form to a tracker's site and get *it* kept.
pub fn on_navigate(request: &mut Request, user_gesture: bool, from: &str) {
    let Some(s) = SETTINGS.get() else { return };
    // Every navigation replaces the slot, so an old gesture can't be lent
    // to a later request.
    let mut pending = PENDING.lock().unwrap();
    *pending = None;
    if s.cap_days == 0 || !user_gesture || CefString::from(&request.method()).to_string() != "POST" {
        return;
    }
    let url = CefString::from(&request.url()).to_string();
    match (site_of(&url), site_of(from)) {
        (Some(to), Some(here)) if to == here => *pending = Some((url, std::time::Instant::now())),
        _ => {}
    }
}

/// The main-frame request is about to load (IO thread). If it's the
/// gesture POST noted above, check its body for a kept sign-in.
pub fn on_main_frame_request(request: &mut Request) {
    let Some(s) = SETTINGS.get() else { return };
    let url = CefString::from(&request.url()).to_string();
    // Any main-frame request consumes the slot.
    let pending = PENDING.lock().unwrap().take().filter(|(u, at)| *u == url && at.elapsed() < std::time::Duration::from_secs(10));
    if pending.is_none() || CefString::from(&request.method()).to_string() != "POST" {
        return;
    }
    let Some(body) = post_body(request) else { return };
    let content_type = CefString::from(&request.header_by_name(Some(&CefString::from("Content-Type")))).to_string();
    if !keeps_sign_in(&content_type, &body) {
        return;
    }
    let Some(site) = site_of(&url) else { return };
    let mut keep = s.keep.lock().unwrap();
    if kept(&site, &keep) {
        return;
    }
    keep.push(site.clone());
    eprintln!("morph: keeping {site}'s cookies (you signed in with \"keep me signed in\")");
    let mut learned = s.learned.lock().unwrap();
    learned.push(site);
    let tmp = s.file.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_vec(&*learned).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &s.file);
    }
}

fn post_body(request: &mut Request) -> Option<Vec<u8>> {
    let data = request.post_data()?;
    // The bindings fill as many slots as the Vec already has.
    let mut elements = vec![None; data.element_count()];
    data.elements(Some(&mut elements));
    let mut out = Vec::new();
    for e in elements.into_iter().flatten() {
        let n = e.bytes_count();
        if n == 0 || out.len() + n > 1 << 20 {
            continue;
        }
        let mut buf = vec![0u8; n];
        let got = e.bytes(n, buf.as_mut_ptr());
        out.extend_from_slice(&buf[..got.min(n)]);
    }
    Some(out)
}

/// The site a URL belongs to: its registrable domain (`accounts.example.com`
/// → `example.com`), or the host itself for IPs and single labels.
pub fn site_of(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host.starts_with('[') { host } else { host.rsplit_once(':').map_or(host, |(h, _)| h) };
    let host = host.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') || !host.contains('.') {
        return Some(host);
    }
    // A host that is itself a public suffix (github.io) has no site: keeping
    // it would keep every site under it.
    psl::domain_str(&host).map(str::to_string)
}

/// Form fields from a urlencoded, multipart or flat JSON body.
fn fields(content_type: &str, body: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(body);
    let ct = content_type.to_ascii_lowercase();
    if ct.starts_with("multipart/form-data") {
        let mut out = Vec::new();
        for part in text.split("Content-Disposition:").skip(1) {
            let Some(start) = part.find("name=\"") else { continue };
            let after = &part[start + 6..];
            let Some(end) = after.find('"') else { continue };
            let name = after[..end].to_string();
            let value = after.split_once("\r\n\r\n").map(|(_, v)| v.split("\r\n--").next().unwrap_or("").to_string()).unwrap_or_default();
            out.push((name, value));
        }
        return out;
    }
    if ct.contains("json") {
        if let Ok(serde_json::Value::Object(m)) = serde_json::from_str::<serde_json::Value>(&text) {
            return m
                .into_iter()
                .map(|(k, v)| (k, match v { serde_json::Value::String(s) => s, other => other.to_string() }))
                .collect();
        }
        return vec![];
    }
    text.split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            Some((decode(k), decode(v)))
        })
        .collect()
}

fn decode(s: &str) -> String {
    let s = s.replace('+', " ");
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A sign-in that asked to stay signed in: a non-empty password-like field
/// and a truthy remember-me-like field.
pub fn keeps_sign_in(content_type: &str, body: &[u8]) -> bool {
    let f = fields(content_type, body);
    let norm = |k: &str| k.to_ascii_lowercase().replace(['_', '-', '.', ' ', '[', ']'], "");
    let password = f.iter().any(|(k, v)| {
        let k = norm(k);
        !v.is_empty() && (k.contains("password") || k.contains("passwd") || k == "pass" || k == "pwd" || k.ends_with("pwd"))
    });
    let remember = f.iter().any(|(k, v)| {
        let k = norm(k);
        let truthy = !matches!(v.trim().to_ascii_lowercase().as_str(), "" | "0" | "false" | "off" | "no");
        truthy
            && ["remember", "keepme", "keepsignedin", "keeploggedin", "staysignedin", "staylogged", "persist", "trustdevice", "trustthisdevice"]
                .iter()
                .any(|w| k.contains(w))
    });
    password && remember
}

#[cfg(test)]
mod tests {
    use super::{kept, keeps_sign_in, site_of};

    #[test]
    fn sign_in_needs_password_and_remember() {
        let form = "application/x-www-form-urlencoded";
        assert!(keeps_sign_in(form, b"email=a%40b.c&password=hunter2&remember_me=on"));
        assert!(keeps_sign_in(form, b"user=a&pwd=x&keepMeSignedIn=1"));
        assert!(!keeps_sign_in(form, "x=%é&password=p".as_bytes()), "no panic on odd escapes");
        assert!(!keeps_sign_in(form, b"email=a&password=hunter2"), "no remember box");
        assert!(!keeps_sign_in(form, b"email=a&password=&remember=on"), "empty password");
        assert!(!keeps_sign_in(form, b"q=remember+password&remember=0"));
        assert!(keeps_sign_in("application/json", br#"{"username":"a","password":"x","rememberMe":true}"#));
        assert!(!keeps_sign_in("application/json", br#"{"password":"x","rememberMe":false}"#));
        let mp = b"--B\r\nContent-Disposition: form-data; name=\"password\"\r\n\r\nx\r\n--B\r\nContent-Disposition: form-data; name=\"stay_signed_in\"\r\n\r\non\r\n--B--\r\n";
        assert!(keeps_sign_in("multipart/form-data; boundary=B", mp));
    }

    #[test]
    fn site_is_the_registrable_domain() {
        assert_eq!(site_of("https://accounts.example.com/login").as_deref(), Some("example.com"));
        assert_eq!(site_of("https://a.b.example.co.uk/x").as_deref(), Some("example.co.uk"));
        assert_eq!(site_of("http://127.0.0.1:8080/x").as_deref(), Some("127.0.0.1"));
        assert_eq!(site_of("http://localhost:9/x").as_deref(), Some("localhost"));
        assert_eq!(site_of("https://github.io/x"), None, "a public suffix is no site");
        assert_eq!(site_of("https://me.github.io/x").as_deref(), Some("me.github.io"));
    }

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
