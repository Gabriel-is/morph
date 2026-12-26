//! Kept page remixes ("lenses", docs/design/lenses.md, bite L3): applied by
//! Morph itself as each page starts, so no agent is needed and the original
//! never flashes first.
//!
//! Each browser gets one script for new documents, over CEF's own per-page
//! DevTools channel. That's separate from the hub (cdp_socket.rs), so clients
//! can't switch it off by accident and don't see it. The script runs in the
//! isolated world agents use too, so an agent sees a kept lens as a lens.
//!
//! **Only the person keeps a lens.** A client asks with `Morph.keepLens`,
//! which the hub hands to `ask` here; Morph then asks in the window, and
//! only "Keep it" saves the file.

use crate::cookies::Ask;
use crate::marks;
use cef::*;
use morph_lens::{Kept, LENS_JS, THEMES, lens_js_with_themes};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// The question stays up for as long as the person needs.
const ASK_TIMEOUT: Duration = Duration::from_secs(7 * 24 * 3600);
/// How long the client that asked waits for the answer (its own calls time
/// out after 30 s). A later answer still counts.
const REPLY_AFTER: Duration = Duration::from_secs(20);

struct Settings {
    profile: PathBuf,
    ask: Ask,
    /// `--themes`. Without it a kept theme is passed over, and its file left
    /// as it is.
    themes: bool,
}

static SETTINGS: OnceLock<Settings> = OnceLock::new();
/// The script for new documents; empty when no lens is kept.
static SCRIPT: Mutex<String> = Mutex::new(String::new());
/// Site -> the id of the lens kept for it now.
static IDS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

struct Questions {
    open: bool,
    /// Lenses the person said "Not now" to. The same one isn't asked about
    /// again until Morph restarts.
    refused: Vec<Kept>,
}
static QUESTIONS: Mutex<Questions> = Mutex::new(Questions { open: false, refused: Vec::new() });

pub fn configure(profile: PathBuf, ask: Ask, themes: bool) {
    let _ = SETTINGS.set(Settings { profile, ask, themes });
    load();
}

/// Read the kept lenses. They're files anyone could edit, so each is checked
/// like a new lens; one that fails is left out and named in the log.
fn load() {
    let Some(s) = SETTINGS.get() else { return };
    let (kept, wrong) = Kept::load_all(&s.profile);
    for w in wrong {
        log!("morph: kept remix refused: {w}");
    }
    if !kept.is_empty() {
        log!("morph: kept remixes: {}", kept.iter().map(|k| k.site.as_str()).collect::<Vec<_>>().join(", "));
    }
    let kept = if s.themes {
        kept
    } else {
        let off: Vec<&str> = kept.iter().filter(|k| k.themes().next().is_some()).map(|k| k.site.as_str()).collect();
        if !off.is_empty() {
            log!("morph: themes are off, so not worn on: {} (--themes turns them on)", off.join(", "));
        }
        kept.iter().filter_map(Kept::without_themes).collect()
    };
    *IDS.lock().unwrap() = kept.iter().map(|k| (k.site.clone(), id(k))).collect();
    *SCRIPT.lock().unwrap() = script(&kept);
}

/// Names a lens by what it does. A page can still have the one it replaced.
fn id(k: &Kept) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    json!(k.calls).to_string().hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Is this the lens kept for `site` now?
pub fn is_current(site: &str, lens: &str) -> bool {
    IDS.lock().unwrap().get(site).is_some_and(|i| i == lens)
}

fn script(kept: &[Kept]) -> String {
    if kept.is_empty() {
        return String::new();
    }
    let js = if kept.iter().any(|k| k.themes().next().is_some()) { lens_js_with_themes() } else { LENS_JS };
    let sites: Vec<Value> = kept.iter().map(|k| json!([k.site, { "kept": k.calls, "id": id(k) }])).collect();
    format!(
        "(() => {{ if (top !== self || !/^https?:$/.test(location.protocol)) return; \
         const kept = new Map({}).get(location.host); if (kept) ({js})(kept); }})()",
        Value::from(sites)
    )
}

/// Give a browser the current script, replacing the one it had. UI thread.
/// `fresh`: it was just made. Its first page can start before the script is
/// in place, so there it also runs at once. In a window a page opened, that's
/// 2 to 13 ms into the page and about when it first paints (measured).
/// Holding the page back doesn't help: Chromium queues the script until the
/// page's navigation is over.
pub fn install(browser: &Browser, fresh: bool) {
    let source = SCRIPT.lock().unwrap().clone();
    if fresh {
        marks::watch(browser);
    }
    marks::set_script(browser, (!source.is_empty()).then(|| json!({ "source": source, "worldName": "morph", "runImmediately": fresh })));
}

wrap_task! {
    // `site` was just kept or forgotten.
    struct ReinstallTask {
        site: String,
        kept: bool,
    }

    impl Task {
        fn execute(&self) {
            marks::kept_changed(&self.site, self.kept);
            for b in crate::app::browsers() {
                install(&b, false);
                marks::draw(&b);
            }
        }
    }
}

wrap_task! {
    struct PressTask {
        browser: i32,
    }

    impl Task {
        fn execute(&self) {
            marks::press(self.browser);
        }
    }
}

/// Morph's own methods on the CDP hub. `reply` is called once, perhaps later
/// and from another thread.
pub fn call(method: &str, params: &Value, reply: impl FnOnce(Result<Value, String>) + Send + 'static) {
    let Some(s) = SETTINGS.get() else { return reply(Err("not ready".into())) };
    match method {
        "Morph.keepLens" => ask(s, params, reply),
        "Morph.listLenses" => reply(Ok(list(s))),
        "Morph.listThemes" => reply(Ok(json!({ "themes": if s.themes { THEMES } else { &[] } }))),
        "Morph.forgetLens" => reply(forget(s, params["site"].as_str().unwrap_or_default())),
        // Stands in for a click on the mark, which only a window has.
        "Morph.testPressMark" if matches!(s.ask, Ask::Test(_)) => {
            post_task(ThreadId::UI, Some(&mut PressTask::new(params["id"].as_i64().unwrap_or_default() as i32)));
            reply(Ok(json!({})));
        }
        _ => reply(Err(format!("'{method}' wasn't found"))),
    }
}

fn list(s: &Settings) -> Value {
    let (kept, wrong) = Kept::load_all(&s.profile);
    let kept: Vec<Value> = kept
        .iter()
        .map(|k| {
            let fit = marks::fit(&k.site).map(|(total, matched)| json!({ "rules": total, "matched": matched }));
            let mut item = json!({ "site": k.site, "does": summary(k), "last_visit": fit });
            if !s.themes && k.themes().next().is_some() {
                item["themes_off"] = json!(true);
            }
            item
        })
        .collect();
    json!({ "kept": kept, "refused": wrong, "open": marks::open() })
}

/// The file is renamed, not deleted, so a mistake can be undone by hand.
fn forget(s: &Settings, site: &str) -> Result<Value, String> {
    if !Kept::forget(&s.profile, site) {
        return Err(format!("no kept remix for {site:?}; list_lenses shows the sites"));
    }
    log!("morph: the remix on {site} is no longer kept");
    load();
    post_task(ThreadId::UI, Some(&mut ReinstallTask::new(site.to_string(), false)));
    Ok(json!({ "site": site }))
}

/// `Morph.keepLens {site, calls}`: ask the person, save on their click, and
/// call `reply` once with a CDP result or error. Never blocks the caller.
fn ask(s: &'static Settings, params: &Value, reply: impl FnOnce(Result<Value, String>) + Send + 'static) {
    let lens = match Kept::new(params["site"].as_str().unwrap_or_default(), &params["calls"]) {
        Ok(k) => k,
        Err(e) => return reply(Err(format!("{e:#}"))),
    };
    if !s.themes && lens.themes().next().is_some() {
        return reply(Err("this Morph has themes switched off, so it can't keep one; it was started without --themes".into()));
    }
    if matches!(s.ask, Ask::Nobody) {
        return reply(Err("only the person can keep a remix, and this Morph has no window to ask them in".into()));
    }
    {
        let mut q = QUESTIONS.lock().unwrap();
        if q.open {
            return reply(Err("the person is already being asked about a remix; wait for their answer".into()));
        }
        if q.refused.contains(&lens) {
            return reply(Err("the person already said \"Not now\" to this remix; don't ask again unless they bring it up".into()));
        }
        q.open = true;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = decide(s, lens);
        QUESTIONS.lock().unwrap().open = false;
        let _ = tx.send(result);
    });
    std::thread::spawn(move || {
        reply(match rx.recv_timeout(REPLY_AFTER) {
            Ok(r) => r,
            Err(RecvTimeoutError::Timeout) => Ok(json!({ "kept": false, "waiting": true })),
            Err(RecvTimeoutError::Disconnected) => Err("could not ask".into()),
        });
    });
}

fn decide(s: &Settings, lens: Kept) -> Result<Value, String> {
    let answer = match s.ask {
        Ask::Test(a) => Some(a),
        Ask::Nobody => None,
        Ask::Window => crate::platform::ask(
            &format!("Keep this remix on {}?", lens.site),
            &question(&lens),
            "Keep it",
            "Not now",
            true,
            ASK_TIMEOUT,
        ),
    };
    match answer {
        Some(true) => {}
        Some(false) => {
            log!("morph: not keeping the remix on {} (you chose \"Not now\")", lens.site);
            QUESTIONS.lock().unwrap().refused.push(lens);
            return Ok(json!({ "kept": false, "waiting": false }));
        }
        None => return Err("nobody answered: there may be no window open".into()),
    }
    // A theme they can't see now, since themes are off, isn't what they replaced.
    let old = Kept::load_all(&s.profile).0.into_iter().find(|k| !s.themes && k.site == lens.site);
    let lens = match old {
        Some(old) => lens.with_themes_of(&old),
        None => lens,
    };
    lens.save(&s.profile).map_err(|e| format!("could not save it: {e:#}"))?;
    log!("morph: keeping the remix on {} (you chose \"Keep it\")", lens.site);
    load();
    post_task(ThreadId::UI, Some(&mut ReinstallTask::new(lens.site.clone(), true)));
    Ok(json!({ "kept": true, "waiting": false, "file": Kept::file(&s.profile, &lens.site) }))
}

/// What the person is asked to agree to.
fn question(lens: &Kept) -> String {
    let theme = lens.themes().next();
    let safe = match (theme, lens.without_themes()) {
        (Some(t), None) => format!("The {t} theme is part of Morph and sends nothing."),
        (Some(t), Some(_)) => format!("The {t} theme is part of Morph and sends nothing. The other changes can't run scripts or send anything."),
        (None, _) => "A remix can't run scripts or send anything.".into(),
    };
    format!("Morph will change {} this way every time you visit: {}. {safe}", lens.site, summary(lens))
}

/// "new styling, 2 parts hidden, 1 part rewritten"
fn summary(lens: &Kept) -> String {
    let count = |kind: &str| lens.calls.iter().flat_map(|c| c["changes"].as_array().into_iter().flatten()).filter(|c| c["do"] == kind).count();
    let mut parts: Vec<String> = lens.themes().map(|t| format!("the {t} theme")).collect();
    if lens.calls.iter().any(|c| c["css"].is_string()) {
        parts.push("new styling".to_string());
    }
    for (kind, what) in [("hide", "hidden"), ("move", "moved"), ("text", "rewritten")] {
        match count(kind) {
            0 => {}
            1 => parts.push(format!("1 part {what}")),
            n => parts.push(format!("{n} parts {what}")),
        }
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_the_remix_does() {
        let k = Kept::new(
            "a.b",
            &json!([{ "css": "p { color: red }", "changes": [{ "do": "hide", "selector": "a" }, { "do": "hide", "selector": "b" }] }, { "changes": [{ "do": "text", "selector": "h1", "text": "x" }] }]),
        )
        .unwrap();
        assert_eq!(summary(&k), "new styling, 2 parts hidden, 1 part rewritten");
    }

    #[test]
    fn the_question_is_true_of_a_theme() {
        let ask = |calls| question(&Kept::new("a.b", &calls).unwrap());
        let (theme, css) = (json!({ "theme": "sweater" }), json!({ "css": "p { color: red }" }));
        assert_eq!(ask(json!([theme])), "Morph will change a.b this way every time you visit: the sweater theme. The sweater theme is part of Morph and sends nothing.");
        assert_eq!(ask(json!([css])), "Morph will change a.b this way every time you visit: new styling. A remix can't run scripts or send anything.");
        assert!(ask(json!([css, theme])).ends_with("the sweater theme, new styling. The sweater theme is part of Morph and sends nothing. The other changes can't run scripts or send anything."));
    }

    #[test]
    fn only_a_kept_theme_brings_the_themes_along() {
        let of = |calls| script(&[Kept::new("a.b", &calls).unwrap()]);
        assert!(of(json!([{ "theme": "sweater" }])).contains("__morphThemes ??="));
        assert!(!of(json!([{ "css": "p { color: red }" }])).contains("__morphThemes ??="));
    }

    #[test]
    fn no_kept_lens_means_no_script() {
        assert_eq!(script(&[]), "");
    }
}
