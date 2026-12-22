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
//! **Signing in asks to keep a site** (bite T1b; Gabe, 2026-12-22: only an
//! explicit "keep" keeps a site). A top-level form submit, made with a user
//! gesture to the page's own site, whose body has a filled password field,
//! makes Morph ask in the window: "Keep me signed in on <site>?". Only
//! "Keep me signed in" adds the site (its registrable domain) to
//! `<profile>/morph-kept-sites.json`. A page script can trigger the question
//! but can't answer it. "Not now" or no answer is remembered until Morph
//! quits, so a site asks at most once per run. Off-screen (agent) instances
//! have no window, so they never keep a site this way: use `--keep-sites`.
//! Sign-ins done by script (`fetch`, most single-page apps) aren't seen.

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
    ask: Ask,
    /// Sites already asked about this run (whatever the answer).
    asked: Mutex<Vec<String>>,
}

/// Who answers "Keep me signed in?".
#[derive(Clone, Copy, Debug)]
pub enum Ask {
    /// The person, in a native dialog (headed windows).
    Window,
    /// Nobody: off-screen instances never keep a site from a sign-in.
    Nobody,
    /// `--test-only-keep-answer`: keep (true) or not now (false).
    Test(bool),
}

/// How long the question waits. The sheet doesn't block anything, so it can
/// wait for the person for as long as Morph runs.
const ASK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 3600);

static SETTINGS: OnceLock<Settings> = OnceLock::new();
static STARTED: Mutex<bool> = Mutex::new(false);

pub fn configure(cap_days: u32, mut keep: Vec<String>, profile: &std::path::Path, ask: Ask) {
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
    let _ = SETTINGS.set(Settings { cap_days, keep: Mutex::new(keep), learned: Mutex::new(learned), file, ask, asked: Mutex::new(Vec::new()) });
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
    if !signs_in(&content_type, &body) {
        return;
    }
    let Some(site) = site_of(&url) else { return };
    if kept(&site, &s.keep.lock().unwrap()) {
        return;
    }
    {
        let mut asked = s.asked.lock().unwrap();
        if asked.contains(&site) {
            return;
        }
        asked.push(site.clone());
    }
    // Never block the IO thread: the dialog waits on its own thread.
    std::thread::spawn(move || ask_to_keep(site));
}

fn ask_to_keep(site: String) {
    let Some(s) = SETTINGS.get() else { return };
    let answer = match s.ask {
        Ask::Test(a) => Some(a),
        Ask::Nobody => {
            eprintln!("morph: signed in to {site}; not kept (no window to ask in; use --keep-sites)");
            return;
        }
        Ask::Window => crate::platform::ask(
            &format!("Keep me signed in on {site}?"),
            &format!(
                "Morph deletes every site's cookies after {} days, so sites can't follow you with long-lived IDs. \
                 If you keep {site}, its cookies last as long as it sets them (up to 400 days), \
                 and that includes any tracking IDs it stores in them.",
                s.cap_days
            ),
            "Keep me signed in",
            "Not now",
            true,
            ASK_TIMEOUT,
        ),
    };
    if answer != Some(true) {
        eprintln!("morph: not keeping {site} (you chose \"Not now\")");
        return;
    }
    let mut keep = s.keep.lock().unwrap();
    if kept(&site, &keep) {
        return;
    }
    keep.push(site.clone());
    eprintln!("morph: keeping {site}'s cookies (you chose \"Keep me signed in\")");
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
/// A sign-in: the body has a filled password field.
pub fn signs_in(content_type: &str, body: &[u8]) -> bool {
    let f = fields(content_type, body);
    let norm = |k: &str| k.to_ascii_lowercase().replace(['_', '-', '.', ' ', '[', ']'], "");
    f.iter().any(|(k, v)| {
        let k = norm(k);
        !v.is_empty() && (k.contains("password") || k.contains("passwd") || k == "pass" || k == "pwd" || k.ends_with("pwd"))
    })
}

#[cfg(test)]
mod tests {
    use super::{kept, signs_in, site_of};

    #[test]
    fn sign_in_needs_a_filled_password() {
        let form = "application/x-www-form-urlencoded";
        assert!(signs_in(form, b"email=a%40b.c&password=hunter2&remember_me=on"));
        assert!(signs_in(form, b"email=a&password=hunter2"), "the remember box no longer matters");
        assert!(signs_in(form, b"user=a&pwd=x"));
        assert!(!signs_in(form, "x=%é&password=".as_bytes()), "no panic on odd escapes");
        assert!(!signs_in(form, b"email=a&password=&remember=on"), "empty password");
        assert!(!signs_in(form, b"q=remember+password"));
        assert!(signs_in("application/json", br#"{"username":"a","password":"x"}"#));
        assert!(!signs_in("application/json", br#"{"password":""}"#));
        let mp = b"--B\r\nContent-Disposition: form-data; name=\"password\"\r\n\r\nx\r\n--B--\r\n";
        assert!(signs_in("multipart/form-data; boundary=B", mp));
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
