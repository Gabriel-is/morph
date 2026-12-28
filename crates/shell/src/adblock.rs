//! Ad and tracker blocking, ported from Grab (docs/design/adblock.md).
//!
//! Brave's adblock-rust engine checks every subresource request in CEF's
//! `on_before_resource_load` (IO thread) and cancels matches, so blocked
//! requests never leave the browser. Top-level documents are never blocked.
//!
//! Two layers:
//! - the **floor** (`tracker-floor.txt`, tracking design H1): the best-known
//!   trackers, compiled in and always on. It's its own engine, checked first,
//!   so an `@@` exception in a list, or no list at all, can't weaken it;
//! - **lists**: EasyList and EasyPrivacy, compiled into the app bundle and on
//!   by default. `--adblock-lists=<dir>` uses every `*.txt` in that folder
//!   (Adblock Plus syntax) instead; the floor stays either way.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request as AbRequest;
use cef::*;
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};
use std::sync::atomic::{AtomicU64, Ordering};

/// The lists. Newer ones may take their place while Morph runs (lists.rs), so
/// a request takes its own handle and holds the lock only for that.
static ENGINE: RwLock<Option<Arc<Engine>>> = RwLock::new(None);
/// The compiled-in tracker floor.
static FLOOR: OnceLock<Engine> = OnceLock::new();
const FLOOR_LIST: &str = include_str!("tracker-floor.txt");
static BLOCKED: AtomicU64 = AtomicU64::new(0);
static CHECKED: AtomicU64 = AtomicU64::new(0);

pub struct Loaded {
    pub lists: usize,
    pub rules: usize,
    pub millis: u128,
}

fn lists() -> Option<Arc<Engine>> {
    ENGINE.read().unwrap().clone()
}

pub fn replace(engine: Engine) {
    *ENGINE.write().unwrap() = Some(Arc::new(engine));
}

/// Rules in a list: not blank, comments or the `[Adblock Plus]` header.
pub fn count_rules(text: &str) -> usize {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('!') && !l.starts_with('[')).count()
}

/// Turn on the compiled-in tracker floor; returns its rule count.
pub fn init_floor() -> usize {
    let mut set = FilterSet::new(false);
    set.add_filter_list(FLOOR_LIST.to_string(), ParseOptions::default());
    let _ = FLOOR.set(Engine::new_with_filter_set(set));
    count_rules(FLOOR_LIST)
}

/// The app bundle's resources folder.
fn resources() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if cfg!(target_os = "macos") { Some(dir.parent()?.join("Resources")) } else { Some(dir.to_path_buf()) }
}

/// The bundled extension that blocks WebSockets to trackers, which CEF's
/// request hook never sees (made by crates/bundle/src/websockets.rs).
/// Chromium writes a compiled copy of the rules into an extension's folder,
/// so it runs from a copy in the profile: writing into the app would break
/// its signature, and Morph hangs at launch if it can't write there.
pub fn websocket_extension(profile: &Path) -> Result<std::path::PathBuf, String> {
    let from = resources().ok_or("no app folder")?.join("websocket-blocking");
    let to = std::path::absolute(profile).map_err(|e| e.to_string())?.join("morph-websocket-blocking");
    if to.to_string_lossy().contains(',') {
        return Err(format!("{}: a profile path with a comma can't hold an extension", to.display()));
    }
    let fail = |p: &Path| { let p = p.display().to_string(); move |e: std::io::Error| format!("{p}: {e}") };
    let files = ["manifest.json", "rules.json"];
    let new: Vec<Vec<u8>> = files.iter().map(|f| std::fs::read(from.join(f)).map_err(fail(&from.join(f)))).collect::<Result<_, _>>()?;
    // A kept profile usually has this version already, compiled rules and all.
    if !files.iter().zip(&new).all(|(f, n)| std::fs::read(to.join(f)).is_ok_and(|old| old == *n)) {
        if to.exists() {
            std::fs::remove_dir_all(&to).map_err(fail(&to))?;
        }
        std::fs::create_dir_all(&to).map_err(fail(&to))?;
        for (f, n) in files.iter().zip(&new) {
            std::fs::write(to.join(f), n).map_err(fail(&to.join(f)))?;
        }
    }
    // Prove we can write: Chromium must be able to.
    let probe = to.join(".morph-write-test");
    std::fs::write(&probe, "").map_err(fail(&probe))?;
    let _ = std::fs::remove_file(&probe);
    Ok(to)
}

/// Say so if Chromium didn't take the extension: it writes the compiled
/// rules when it does.
pub fn check_websocket_extension(dir: std::path::PathBuf) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(15));
        if !dir.join("_metadata/generated_indexed_rulesets").is_dir() {
            log!("morph: WARNING: WebSocket connections to trackers are NOT blocked: Chromium didn't load the rules in {}", dir.display());
        }
    });
}

/// Load the newer of the lists compiled into the app bundle and the ones
/// fetched since; returns which, with their versions, and the load time in ms.
/// Errors leave only the floor.
pub fn init_bundled() -> Result<(String, u128), String> {
    let started = std::time::Instant::now();
    let dir = resources().ok_or("no app folder")?.join("filters");
    let versions = std::fs::read_to_string(dir.join("VERSION.txt")).unwrap_or_default().trim().to_string();
    if let Some((engine, versions)) = crate::lists::fetched(&versions) {
        replace(engine);
        crate::lists::using(&versions);
        return Ok((format!("fetched lists ({versions})"), started.elapsed().as_millis()));
    }
    let file = dir.join("filters.dat");
    let data = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut engine = Engine::new_with_filter_set(FilterSet::new(false));
    engine.deserialize(&data).map_err(|e| format!("{}: {e:?}", file.display()))?;
    replace(engine);
    crate::lists::using(&versions);
    Ok((format!("bundled lists ({versions})"), started.elapsed().as_millis()))
}

/// Load every `.txt` filter list in `dir`. Errors leave only the floor.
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
        rules += count_rules(&text);
        set.add_filter_list(text, ParseOptions::default());
    }
    replace(Engine::new_with_filter_set(set));
    Ok(Loaded { lists: entries.len(), rules, millis: started.elapsed().as_millis() })
}

/// Are there lists, not only the built-in one?
pub fn has_lists() -> bool {
    ENGINE.read().unwrap().is_some()
}

/// What to hide on the page at `url`.
pub fn cosmetic(url: &str) -> Option<adblock::cosmetic_filter_cache::UrlSpecificResources> {
    lists().map(|e| e.url_cosmetic_resources(url))
}

/// The lists' general selectors about these class names and ids, but not the
/// ones in `keep`.
pub fn cosmetic_for(classes: &[&str], ids: &[&str], keep: &std::collections::HashSet<String>) -> Vec<String> {
    lists().map(|e| e.hidden_class_id_selectors(classes, ids, keep)).unwrap_or_default()
}

pub fn enabled() -> bool {
    FLOOR.get().is_some() || has_lists()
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
    if !enabled() {
        return false;
    }
    let Ok(req) = AbRequest::new(url, source, kind, method) else { return false };
    CHECKED.fetch_add(1, Ordering::Relaxed);
    // Floor first: a list's exceptions apply only to that list's own rules.
    let blocks = |e: &Engine| e.check_network_request(&req).should_block();
    let hit = FLOOR.get().is_some_and(blocks) || lists().is_some_and(|e| blocks(&e));
    if hit {
        BLOCKED.fetch_add(1, Ordering::Relaxed);
    }
    hit
}

wrap_request_handler! {
    pub struct BlockingRequestHandler;

    impl RequestHandler {
        /// A link is about to open in another tab: Cmd-click, middle click.
        fn on_open_urlfrom_tab(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            if let (Some(b), Some(url)) = (browser, target_url) {
                crate::applinks::opening(b, &url.to_string());
            }
            0
        }

        /// Top-level navigations: a sign-in with "keep me signed in" keeps
        /// the site's cookies (tracking design A1, decision 2).
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // A private window forgets every cookie anyway, so nothing to keep.
            let private = browser.as_deref().is_some_and(crate::app::private);
            if let (Some(f), Some(r)) = (frame, request) {
                let url = CefString::from(&r.url()).to_string();
                if crate::applinks::elsewhere(&url) {
                    crate::applinks::going(browser.as_deref(), &url, user_gesture != 0);
                    // The request is cancelled below, not here: only there
                    // does CEF say who started it, and that way agents are
                    // told the navigation ended.
                    return 0;
                }
                if f.is_main() != 0 && !private {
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
            request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            // Always: the sign-in check needs a main-frame POST's body, which
            // only this hook sees. Blocking itself still needs the engine.
            Some(BlockingResourceHandler::new(origin(request_initiator)))
        }
    }
}

fn origin(initiator: Option<&CefString>) -> String {
    initiator.map(|i| i.to_string()).unwrap_or_default()
}

wrap_request_context_handler! {
    // Requests that belong to no browser: shared and service workers. CEF
    // asks the browser's own handler first, so page requests don't come here.
    pub struct WorkerRequestHandler;

    impl RequestContextHandler {
        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(BlockingResourceHandler::new(origin(request_initiator)))
        }
    }
}

wrap_resource_request_handler! {
    pub struct BlockingResourceHandler {
        // The origin that made the request (empty if CEF doesn't say).
        initiator: String,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            browser: Option<&mut Browser>,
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
            let mut url = CefString::from(&request.url()).to_string();
            if crate::applinks::elsewhere(&url) {
                if let (Some(b), Some(f), true) = (browser, frame, kind == ResourceType::MAIN_FRAME || kind == ResourceType::SUB_FRAME) {
                    crate::applinks::offer(b, f, &url, &self.initiator);
                }
                return ReturnValue::CANCEL; // stay on the page
            }
            if kind == ResourceType::MAIN_FRAME || kind == ResourceType::SUB_FRAME {
                if let Some(clean) = crate::linkparams::strip(&url) {
                    request.set_url(Some(&CefString::from(clean.as_str())));
                    // Still checked below: a decorated ad frame stays blocked.
                    url = clean;
                }
            }
            // The frame's URL decides first- vs third-party. Requests with no
            // frame (shared and service workers) use the origin that made them.
            let source = frame
                .map(|f| CefString::from(&f.url()).to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.initiator.clone());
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
    fn the_floor_blocks_third_party_trackers_only() {
        init_floor();
        let site = "https://news.example/story";
        for url in [
            "https://www.google-analytics.com/g/collect?v=2",
            "https://region1.google-analytics.com/g/collect",
            "https://www.googletagmanager.com/gtm.js?id=GTM-X",
            "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
            "https://www.google.com/pagead/1p-user-list/1/",
            "https://connect.facebook.net/en_US/fbevents.js",
            "https://www.facebook.com/tr?id=1&ev=PageView",
            "https://www.facebook.com/tr/?id=1",
            "https://px.ads.linkedin.com/collect",
            "https://www.google.de/pagead/1p-user-list/1/",
            "https://www.google.co.uk/ads/ga-audiences",
            "https://www.google.com.au/ccm/collect",
            "https://www.linkedin.com/px/li_sync",
            "https://www.facebook.com/privacy_sandbox/pixel/register/trigger/",
        ] {
            assert!(should_block(url, site, "script", "GET"), "{url}");
        }
        for url in [
            "https://news.example/app.js",
            "https://connect.facebook.net/en_US/sdk.js",
            "https://www.facebook.com/translate/x.js",
            "https://www.google.com/recaptcha/api.js",
            "https://notdoubleclick.net/a.js",
            "https://www.google.de/maps/x.js",
            // Only at the start of a real Google path, not anywhere in the URL.
            "https://www.google.com/recaptcha/api2/anchor?x=/ads/y",
            "https://accounts.google.com/o/oauth2/iframe?u=https://a.example/ads/",
            "https://google.news.example/ads/a.js",
            "https://www.google.com/x/ads/a.js",
        ] {
            assert!(!should_block(url, site, "script", "GET"), "{url}");
        }
        // A vendor's own site keeps working.
        assert!(!should_block("https://www.facebook.com/tr?id=1", "https://www.facebook.com/", "image", "GET"));
        assert!(!should_block("https://www.google-analytics.com/", "", "document", "GET"));
    }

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
