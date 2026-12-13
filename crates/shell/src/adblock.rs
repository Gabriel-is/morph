//! LAB (lab/adblock-rust): network-level ad/tracker blocking with Brave's
//! adblock-rust engine, run inside the shell's CEF request handler so blocked
//! requests never leave the browser. Enabled with `--adblock=<dir of .txt lists>`.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request as AbRequest;
use cef::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

static ENGINE: OnceLock<Mutex<Engine>> = OnceLock::new();
pub static BLOCKED: AtomicU64 = AtomicU64::new(0);
pub static CHECKED: AtomicU64 = AtomicU64::new(0);

/// Load every `.txt` filter list in `dir` into one engine.
pub fn init(dir: &std::path::Path) -> Result<usize, String> {
    let started = std::time::Instant::now();
    let mut set = FilterSet::new(false);
    let mut lists = 0;
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|x| x == "txt") {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            set.add_filter_list(text, ParseOptions::default());
            lists += 1;
        }
    }
    let engine = Engine::new_with_filter_set(set);
    let _ = ENGINE.set(Mutex::new(engine));
    eprintln!("morph: adblock loaded {lists} lists in {} ms", started.elapsed().as_millis());
    Ok(lists)
}

pub fn enabled() -> bool {
    ENGINE.get().is_some()
}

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

/// Should this request be blocked? Never blocks top-level documents.
fn should_block(url: &str, source: &str, kind: &str, method: &str) -> bool {
    if kind == "document" {
        return false;
    }
    let Some(engine) = ENGINE.get() else { return false };
    let Ok(req) = AbRequest::new(url, source, kind, method) else { return false };
    CHECKED.fetch_add(1, Ordering::Relaxed);
    let hit = engine.lock().map(|e| e.check_network_request(&req).should_block()).unwrap_or(false);
    if hit {
        BLOCKED.fetch_add(1, Ordering::Relaxed);
    }
    hit
}

wrap_request_handler! {
    pub struct BlockingRequestHandler;

    impl RequestHandler {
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
            let url = CefString::from(&request.url()).to_string();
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
