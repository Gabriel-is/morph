//! Ad and tracker blocking, ported from Grab (docs/design/adblock.md).
//!
//! Brave's adblock-rust engine checks every subresource request in CEF's
//! `on_before_resource_load` (IO thread) and cancels matches, so blocked
//! requests never leave the browser. Top-level documents are never blocked.
//! Enabled with `--adblock-lists=<dir>`: every `*.txt` list in the folder
//! (Adblock Plus syntax, e.g. EasyList / EasyPrivacy) is loaded at startup.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request as AbRequest;
use cef::*;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// Read-only after startup; `Engine` is `Send + Sync` with the crate's
/// `single-thread` feature off, so the hot path takes no lock.
static ENGINE: OnceLock<Engine> = OnceLock::new();
static BLOCKED: AtomicU64 = AtomicU64::new(0);
static CHECKED: AtomicU64 = AtomicU64::new(0);

pub struct Loaded {
    pub lists: usize,
    pub rules: usize,
    pub millis: u128,
}

/// Load every `.txt` filter list in `dir`. Errors leave blocking off.
pub fn init(dir: &Path) -> Result<Loaded, String> {
    let started = std::time::Instant::now();
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    entries.sort();
    if entries.is_empty() {
        return Err(format!("no .txt filter lists in {}", dir.display()));
    }
    let mut set = FilterSet::new(false);
    let mut rules = 0;
    for path in &entries {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        rules += text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('!') && !l.starts_with('['))
            .count();
        set.add_filter_list(text, ParseOptions::default());
    }
    ENGINE
        .set(Engine::new_with_filter_set(set))
        .map_err(|_| "adblock already initialised".to_string())?;
    Ok(Loaded { lists: entries.len(), rules, millis: started.elapsed().as_millis() })
}

pub fn enabled() -> bool {
    ENGINE.get().is_some()
}

/// (blocked, checked) so far.
pub fn stats() -> (u64, u64) {
    (BLOCKED.load(Ordering::Relaxed), CHECKED.load(Ordering::Relaxed))
}

/// Map CEF resource types to adblock request types (Adblock Plus `$type`s).
fn request_type(t: ResourceType) -> &'static str {
    match t {
        x if x == ResourceType::MAIN_FRAME => "document",
        x if x == ResourceType::SUB_FRAME => "subdocument",
        x if x == ResourceType::STYLESHEET => "stylesheet",
        x if x == ResourceType::SCRIPT => "script",
        x if x == ResourceType::IMAGE || x == ResourceType::FAVICON => "image",
        x if x == ResourceType::FONT_RESOURCE => "font",
        x if x == ResourceType::OBJECT || x == ResourceType::PLUGIN_RESOURCE => "object",
        x if x == ResourceType::MEDIA => "media",
        x if x == ResourceType::XHR => "xmlhttprequest",
        x if x == ResourceType::PING || x == ResourceType::CSP_REPORT => "ping",
        _ => "other",
    }
}

/// Should this request be cancelled?
pub fn should_block(url: &str, source: &str, kind: &str, method: &str) -> bool {
    if kind == "document" {
        return false; // the user or agent asked for this page
    }
    let Some(engine) = ENGINE.get() else { return false };
    let Ok(req) = AbRequest::new(url, source, kind, method) else { return false };
    CHECKED.fetch_add(1, Ordering::Relaxed);
    let hit = engine.check_network_request(&req).should_block();
    if hit {
        BLOCKED.fetch_add(1, Ordering::Relaxed);
    }
    hit
}

wrap_request_handler! {
    pub struct BlockingRequestHandler;

    impl RequestHandler {
        /// Top-level navigations: a sign-in with "keep me signed in" keeps
        /// the site's cookies (tracking design A1, decision 2).
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            if let (Some(f), Some(r)) = (frame, request) {
                if f.is_main() != 0 {
                    let from = CefString::from(&f.url()).to_string();
                    crate::cookies::on_navigate(r, user_gesture != 0, &from);
                }
            }
            0
        }

        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            // Always: the sign-in check needs a main-frame POST's body, which
            // only this hook sees. Blocking itself still needs the engine.
            Some(BlockingResourceHandler::new())
        }
    }
}

wrap_resource_request_handler! {
    pub struct BlockingResourceHandler;

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let Some(request) = request else { return ReturnValue::CONTINUE };
            let kind = request.resource_type();
            if kind == ResourceType::MAIN_FRAME {
                crate::cookies::on_main_frame_request(request);
            }
            // Link decoration (tracking design A5): pages and frames load
            // without per-click tracking IDs. Setting the URL here makes
            // Chromium redirect internally, so the address bar and page agree.
            if kind == ResourceType::MAIN_FRAME || kind == ResourceType::SUB_FRAME {
                let url = CefString::from(&request.url()).to_string();
                if let Some(clean) = crate::linkparams::strip(&url) {
                    request.set_url(Some(&CefString::from(clean.as_str())));
                    return ReturnValue::CONTINUE;
                }
            }
            let url = CefString::from(&request.url()).to_string();
            // The frame's URL decides first- vs third-party. Requests with no
            // frame (service workers) fall back to the referrer.
            let source = frame
                .map(|f| CefString::from(&f.url()).to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| CefString::from(&request.referrer_url()).to_string());
            let method = CefString::from(&request.method()).to_string();
            if should_block(&url, &source, request_type(request.resource_type()), &method) {
                ReturnValue::CANCEL
            } else {
                ReturnValue::CONTINUE
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_are_never_blocked_even_without_an_engine() {
        assert!(!should_block("https://ads.example/ad.html", "", "document", "GET"));
    }

    #[test]
    fn resource_types_map_to_adblock_types() {
        assert_eq!(request_type(ResourceType::SCRIPT), "script");
        assert_eq!(request_type(ResourceType::SUB_FRAME), "subdocument");
        assert_eq!(request_type(ResourceType::XHR), "xmlhttprequest");
        assert_eq!(request_type(ResourceType::MAIN_FRAME), "document");
    }
}
