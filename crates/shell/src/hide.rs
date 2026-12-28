//! Hiding what's left where ads were (docs/design/adblock.md, bite 3): blocked
//! ads leave empty boxes, and the lists say which to hide.
//!
//! Each new page gets a script (hide.js) in a world of its own, over CEF's
//! per-page DevTools channel, like the "Remixed" mark (marks.rs). It hides
//! what the lists name for the site, then says which class names and ids it
//! sees, and Morph answers with the general rules about those. Top page only:
//! ads' own frames don't load at all.

use crate::marks::send;
use cef::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};

const SCRIPT: &str = include_str!("hide.js");
/// Chromium's settings, with a line about the lists at the bottom of its menu.
const SETTINGS: &str = "chrome://settings";
const NOTE: &str = r#"(text) => {
  const note = document.createElement('div');
  note.id = 'morph-lists';
  note.textContent = text;
  note.style = 'position: fixed; bottom: 0; box-sizing: border-box; padding: 16px 24px; font: 12px/1.5 system-ui; color: light-dark(#5f6368, #9aa0a6); pointer-events: none';
  const wide = matchMedia('(min-width: 981px)'); // narrower, the menu isn't there
  const tall = matchMedia('(min-height: 820px)'); // shorter, the menu reaches down here
  const show = () => {
    note.hidden = !wide.matches;
    Object.assign(note.style, tall.matches ? { left: 0, right: 'auto', width: '266px' } : { left: 'auto', right: 0, width: '170px' });
  };
  for (const m of [wide, tall]) m.addEventListener('change', show);
  show();
  const put = () => {
    document.documentElement.style.colorScheme = 'light dark';
    document.body.append(note);
  };
  if (document.body) put(); else document.addEventListener('DOMContentLoaded', put);
}"#;

/// What the lists leave on well-known sites: the site (with any ending, for
/// "amazon."), and a rule. Class names, not words, so any language will do.
const LEFT: [(&str, &str); 2] = [
    // A shelf of sponsored products among the results.
    ("amazon.", ".s-widget-container:has(.s-widget-sponsored-label-text) { display: none !important }"),
    // The top of the page keeps room for an ad that never comes.
    ("cnn.com", ".header__wrapper-outer { min-height: 0 !important }"),
];

/// Morph's own rules for the page at `url`.
fn left(url: &str) -> impl Iterator<Item = String> {
    let site = crate::cookies::site_of(url).unwrap_or_default();
    LEFT.iter().filter(move |(s, _)| if s.ends_with('.') { site.starts_with(s) } else { site == *s }).map(|(_, rule)| rule.to_string())
}

/// The reply a browser's page is waiting for. A newer page replaces it.
enum Expect {
    /// The page's frames (a new browser's first page).
    Frames,
    /// The script's world, in the page at this address.
    World(String),
    /// Names seen on the page. `keep`: what the site's own rules keep.
    Names { context: i64, keep: HashSet<String> },
}

thread_local! {
    static WATCHING: RefCell<BTreeMap<i32, Registration>> = const { RefCell::new(BTreeMap::new()) };
    static EXPECT: RefCell<BTreeMap<i32, (i32, Expect)>> = const { RefCell::new(BTreeMap::new()) };
}

/// Start hiding in a new browser, which `marks` watches already. UI thread.
pub fn watch(browser: &Browser) {
    let Some(host) = browser.host().filter(|_| crate::adblock::has_lists()) else { return };
    if let Some(r) = host.add_dev_tools_message_observer(Some(&mut HideObserver::new())) {
        WATCHING.with(|w| w.borrow_mut().insert(browser.identifier(), r));
    }
    ask(browser, "Page.getFrameTree", json!({}), Expect::Frames);
}

/// The browser is closing. UI thread.
pub fn forget(browser: i32) {
    WATCHING.with(|w| w.borrow_mut().remove(&browser));
    EXPECT.with(|e| e.borrow_mut().remove(&browser));
}

fn ask(browser: &Browser, method: &str, params: Value, then: Expect) {
    let Some(host) = browser.host() else { return };
    let id = send(&host, method, params);
    EXPECT.with(|e| e.borrow_mut().insert(browser.identifier(), (id, then)));
}

/// A page has begun: `frame` is its main frame.
fn begin(browser: &Browser, frame: &Value) {
    let url = frame["url"].as_str().unwrap_or_default();
    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with(SETTINGS) {
        ask(browser, "Page.createIsolatedWorld", json!({ "frameId": frame["id"], "worldName": "morph-hide" }), Expect::World(url.to_string()));
    } else {
        EXPECT.with(|e| e.borrow_mut().remove(&browser.identifier()));
    }
}

fn evaluate(browser: &Browser, context: i64, expression: String, keep: HashSet<String>) {
    let params = json!({ "expression": expression, "contextId": context, "awaitPromise": true, "returnByValue": true });
    ask(browser, "Runtime.evaluate", params, Expect::Names { context, keep });
}

/// One rule each: a selector Chromium doesn't know must spoil no other.
fn rules(selectors: impl IntoIterator<Item = String>) -> Vec<String> {
    selectors.into_iter().filter(|s| !s.contains(['{', '}'])).map(|s| format!("{s} {{ display: none !important }}")).collect()
}

fn names(v: &Value) -> Vec<&str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

fn answered(browser: &Browser, expect: Expect, v: &Value) {
    match expect {
        Expect::Frames => begin(browser, &v["frameTree"]["frame"]),
        Expect::World(url) if url.starts_with(SETTINGS) => {
            let (Some(context), Some(host)) = (v["executionContextId"].as_i64(), browser.host()) else { return };
            send(&host, "Runtime.evaluate", json!({ "expression": format!("({NOTE})({})", json!(crate::lists::line())), "contextId": context }));
        }
        Expect::World(url) => {
            let (Some(context), Some(found)) = (v["executionContextId"].as_i64(), crate::adblock::cosmetic(&url)) else { return };
            let css = json!(rules(found.hide_selectors).into_iter().chain(left(&url)).collect::<Vec<_>>());
            evaluate(browser, context, format!("({SCRIPT})({css}, {})", !found.generichide), found.exceptions);
        }
        Expect::Names { context, keep } => {
            // No answer: the page went away, or wants no general rules.
            let seen = &v["result"]["value"];
            if seen.is_object() {
                let css = json!(rules(crate::adblock::cosmetic_for(&names(&seen["classes"]), &names(&seen["ids"]), &keep)));
                evaluate(browser, context, format!("__morphHide.add({css})"), keep);
            }
        }
    }
}

wrap_dev_tools_message_observer! {
    struct HideObserver;

    impl DevToolsMessageObserver {
        fn on_dev_tools_event(&self, browser: Option<&mut Browser>, method: Option<&CefString>, params: Option<&[u8]>) {
            let (Some(browser), Some(method)) = (browser, method) else { return };
            if method.to_string() != "Page.frameNavigated" {
                return;
            }
            let Ok(params) = serde_json::from_slice::<Value>(params.unwrap_or_default()) else { return };
            if params["frame"]["parentId"].is_null() {
                begin(browser, &params["frame"]);
            }
        }

        fn on_dev_tools_method_result(
            &self,
            browser: Option<&mut Browser>,
            message_id: ::std::os::raw::c_int,
            success: ::std::os::raw::c_int,
            result: Option<&[u8]>,
        ) {
            let Some(browser) = browser else { return };
            let expect = EXPECT.with(|e| {
                let mut e = e.borrow_mut();
                let ours = e.get(&browser.identifier()).is_some_and(|(id, _)| *id == message_id);
                if ours { e.remove(&browser.identifier()) } else { None }
            });
            if let Some((_, expect)) = expect.filter(|_| success != 0) {
                answered(browser, expect, &serde_json::from_slice(result.unwrap_or_default()).unwrap_or_default());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_rules_go_only_where_they_belong() {
        let count = |url| left(url).count();
        for yes in ["https://www.amazon.com/s?k=shoes", "https://www.amazon.co.uk/", "https://edition.cnn.com/world"] {
            assert_eq!(count(yes), 1, "{yes}");
        }
        for no in ["https://amazon.example.com/", "https://notcnn.com/", "https://cnn.com.example.org/", "https://example.com/?cnn.com", ""] {
            assert_eq!(count(no), 0, "{no}");
        }
    }

    #[test]
    fn a_selector_cant_become_more_than_one_rule() {
        let css = rules([".ad".to_string(), ".x { color: red } .y".to_string()]);
        assert_eq!(css, [".ad { display: none !important }"]);
    }
}
