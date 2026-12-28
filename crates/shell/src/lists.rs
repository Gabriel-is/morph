//! Keeps the ad and tracker lists fresh (docs/design/adblock.md, bite 2).
//!
//! The app comes with EasyList and EasyPrivacy as they were when it was built.
//! A Morph with a window on a kept profile looks for newer ones every four
//! days, which is how often the lists ask to be fetched, and starts using them
//! at once. Every Morph uses what was fetched, but agents' own never fetch.
//!
//! This is the one thing Morph contacts by itself: easylist.to, for two public
//! files, with no cookies. A bad download changes nothing, and no list can
//! switch off the built-in tracker list (adblock.rs).

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use cef::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FROM: &str = "https://easylist.to/easylist/";
const NAMES: [&str; 2] = ["easylist", "easyprivacy"];
const EVERY: Duration = Duration::from_secs(4 * 24 * 3600);
/// Also after a failure, and how soon a Mac that slept through it notices.
const LOOK_AGAIN_MS: i64 = 3600 * 1000;
/// Not while the first pages load.
const FIRST_LOOK_MS: i64 = 60 * 1000;
/// The lists are about 2 MB and 90,000 rules.
const MOST_BYTES: usize = 30_000_000;
const FEWEST_RULES: usize = 10_000;
/// The same two for a test's own little lists.
const TEST_LIMITS: (usize, usize) = (1_000_000, 1);

/// Where to fetch from; None: this Morph doesn't. (`--test-only-lists-from`)
static SOURCE: OnceLock<Option<(String, bool)>> = OnceLock::new();
/// Each list's version in use, like "EasyList 202612140200, EasyPrivacy ...".
static VERSIONS: Mutex<String> = Mutex::new(String::new());

thread_local! {
    /// The request on its way, to stop it when Morph quits.
    static FETCHING: RefCell<Option<Urlrequest>> = const { RefCell::new(None) };
    static STOPPED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn testing() -> bool {
    matches!(SOURCE.get(), Some(Some((_, true))))
}

/// The most bytes and the fewest rules a list may have.
fn limits() -> (usize, usize) {
    if testing() { TEST_LIMITS } else { (MOST_BYTES, FEWEST_RULES) }
}

fn folder() -> Option<PathBuf> {
    crate::profile::config_dir().map(|d| d.join("Lists"))
}

/// The versions, one list after another: what's compared to see which is newer.
fn numbers(versions: &str) -> Vec<u64> {
    versions.split(", ").filter_map(|v| v.rsplit(' ').next()?.parse().ok()).collect()
}

fn newer(a: &str, b: &str) -> bool {
    let (a, b) = (numbers(a), numbers(b));
    a.len() == NAMES.len() && (b.len() != a.len() || (a != b && a.iter().zip(&b).all(|(a, b)| a >= b)))
}

/// The lists fetched earlier, if they're newer than `bundled`.
pub fn fetched(bundled: &str) -> Option<(Engine, String)> {
    let data = std::fs::read(folder()?.join("latest")).ok()?;
    // Versions on the first line, then the compiled lists.
    let end = data.iter().position(|b| *b == b'\n')?;
    let versions = std::str::from_utf8(&data[..end]).ok()?.to_string();
    if !newer(&versions, bundled) {
        return None;
    }
    let mut engine = Engine::new_with_filter_set(FilterSet::new(false));
    // An update of Morph may read these differently: then it's the bundled ones.
    if engine.deserialize(&data[end + 1..]).is_err() {
        // Fetch again soon, not in 4 days.
        let _ = std::fs::remove_file(folder()?.join("looked"));
        return None;
    }
    Some((engine, versions))
}

pub fn using(versions: &str) {
    *VERSIONS.lock().unwrap() = versions.to_string();
}

/// Days since 1970 of a version like 202612140200.
fn day(version: u64) -> Option<i64> {
    let s = version.to_string();
    if s.len() != 12 {
        return None;
    }
    let part = |r: std::ops::Range<usize>| s[r].parse::<i64>().ok();
    let (y, m, d) = (part(0..4)?, part(4..6)?, part(6..8)?);
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let (era, moved) = (y.div_euclid(400), (m + 9) % 12);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * moved + 2) / 5 + d - 1;
    Some(era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468)
}

fn today() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64 / 86_400)
}

/// The age of the older list, in days.
fn age(versions: &str, today: i64) -> Option<i64> {
    numbers(versions).into_iter().map(day).collect::<Option<Vec<_>>>()?.into_iter().min().map(|d| (today - d).max(0))
}

/// For the settings page.
pub fn line() -> String {
    let versions = VERSIONS.lock().unwrap().clone();
    let old = match age(&versions, today()) {
        None => return "Ads and trackers are blocked with your own lists.".into(),
        Some(0) => "from today".to_string(),
        Some(1) => "1 day old".to_string(),
        Some(n) => format!("{n} days old"),
    };
    let next = if matches!(SOURCE.get(), Some(Some(_))) { " Morph looks for newer ones every 4 days." } else { "" };
    format!("Ads and trackers are blocked. The lists are {old}.{next}")
}

/// UI thread, once at launch.
pub fn configure(config: &crate::config::Config) {
    let persons = config.surface == crate::config::Surface::Native && !config.temp_profile && !config.background && config.lifeline_fd.is_none();
    let source = match &config.test_lists_from {
        _ if VERSIONS.lock().unwrap().is_empty() => None, // --adblock-lists, or none at all
        Some(url) => Some((url.clone(), true)),
        None => persons.then(|| (FROM.to_string(), false)),
    };
    let first = if config.test_lists_from.is_some() { 500 } else { FIRST_LOOK_MS };
    if SOURCE.set(source).is_ok() && matches!(SOURCE.get(), Some(Some(_))) {
        post_delayed_task(ThreadId::UI, Some(&mut LookTask::new()), first);
    }
}

/// Morph is quitting. UI thread.
pub fn stop() {
    STOPPED.set(true);
    if let Some(r) = FETCHING.with(|f| f.borrow_mut().take()) {
        r.cancel();
    }
}

fn due() -> bool {
    let looked = folder().and_then(|d| std::fs::metadata(d.join("looked")).ok()?.modified().ok());
    // In the future: the clock was wrong. Look now.
    let recent = looked.is_some_and(|t| t.elapsed().is_ok_and(|e| e < EVERY));
    // A test's lists are fetched however fresh the ones it was built with are.
    let fresh = age(&VERSIONS.lock().unwrap(), today()).is_some_and(|days| days < 4);
    !recent && (!fresh || testing())
}

wrap_task! {
    struct LookTask;

    impl Task {
        fn execute(&self) {
            if STOPPED.get() {
                return;
            }
            if due() && FETCHING.with(|f| f.borrow().is_none()) {
                fetch(Vec::new());
            }
            post_delayed_task(ThreadId::UI, Some(&mut LookTask::new()), LOOK_AGAIN_MS);
        }
    }
}

/// Fetch the next list, after the ones in `have`. UI thread.
fn fetch(have: Vec<String>) {
    let Some(Some((from, _))) = SOURCE.get() else { return };
    let Some(mut request) = request_create() else { return };
    request.set_url(Some(&CefString::from(format!("{from}{}.txt", NAMES[have.len()]).as_str())));
    let mut client = FetchClient::new(Arc::new(Mutex::new((Vec::new(), have))));
    let started = urlrequest_create(Some(&mut request), Some(&mut client), None);
    FETCHING.with(|f| *f.borrow_mut() = started);
}

wrap_urlrequest_client! {
    struct FetchClient {
        // This list so far, and the ones before it.
        got: Arc<Mutex<(Vec<u8>, Vec<String>)>>,
    }

    impl UrlrequestClient {
        fn on_download_data(&self, request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            let mut got = self.got.lock().unwrap();
            if got.0.len() + data_length > limits().0 {
                // Cancelling calls `on_request_complete` right here.
                drop(got);
                if let Some(r) = request {
                    r.cancel();
                }
                return;
            }
            if !data.is_null() {
                // SAFETY: CEF gives `data_length` bytes, good for this call.
                got.0.extend_from_slice(unsafe { std::slice::from_raw_parts(data, data_length) });
            }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            FETCHING.with(|f| f.borrow_mut().take());
            if STOPPED.get() {
                return;
            }
            let ok = request.is_some_and(|r| r.request_status() == UrlrequestStatus::SUCCESS && r.response().is_some_and(|r| r.status() == 200));
            let (text, mut have) = std::mem::take(&mut *self.got.lock().unwrap());
            let Some(text) = String::from_utf8(text).ok().filter(|_| ok) else {
                log!("morph: ad lists not updated: couldn't fetch {}.txt", NAMES[have.len()]);
                return;
            };
            have.push(text);
            if have.len() < NAMES.len() {
                return fetch(have);
            }
            // Seconds of work.
            std::thread::spawn(move || match take(have) {
                Ok(Some(versions)) => log!("morph: ad lists updated: {versions}"),
                Ok(None) => log!("morph: the ad lists are already the newest"),
                Err(e) => log!("morph: ad lists not updated: {e}"),
            });
        }
    }
}

/// A list's name and version, if it's whole and really a list.
fn version(text: &str, fewest: usize) -> Result<String, String> {
    let header = |key: &str| text.lines().take(20).find_map(|l| l.strip_prefix("! ")?.strip_prefix(key)?.strip_prefix(": ")).map(str::trim);
    let title = header("Title").filter(|_| text.starts_with("[Adblock Plus")).ok_or("that isn't a filter list")?;
    let number = header("Version").and_then(|v| v.parse::<u64>().ok()).filter(|v| day(*v).is_some()).ok_or(format!("{title} has no version"))?;
    let rules = crate::adblock::count_rules(text);
    if rules < fewest {
        return Err(format!("{title} has only {rules} rules"));
    }
    Ok(format!("{title} {number}"))
}

/// Start using these lists, and keep them for next time. None: they are the
/// ones in use.
fn take(lists: Vec<String>) -> Result<Option<String>, String> {
    let versions = lists.iter().map(|l| version(l, limits().1)).collect::<Result<Vec<_>, _>>()?.join(", ");
    let now = VERSIONS.lock().unwrap().clone();
    if versions != now && !newer(&versions, &now) {
        return Err(format!("the ones in use are newer than {versions}"));
    }
    // Taken, these would look new, and the newest, for years.
    if !numbers(&versions).into_iter().all(|v| day(v).is_some_and(|d| d <= today() + 2)) {
        return Err(format!("the date is wrong in {versions}"));
    }
    let dir = folder().ok_or("nowhere to keep them")?;
    crate::profile::private(&dir)?;
    if versions != now {
        let mut set = FilterSet::new(false);
        for text in lists {
            set.add_filter_list(text, ParseOptions::default());
        }
        let engine = Engine::new_with_filter_set(set);
        write(&dir.join("latest"), &[versions.as_bytes(), b"\n", &engine.serialize()].concat())?;
        crate::adblock::replace(engine);
        using(&versions);
    }
    write(&dir.join("looked"), b"")?;
    Ok((versions != now).then_some(versions))
}

/// All of it or none of it.
fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    let part = path.with_extension("part");
    std::fs::write(&part, data).and_then(|()| std::fs::rename(&part, path)).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_is_newer() {
        let (old, new) = ("EasyList 202612140200, EasyPrivacy 202612140200", "EasyList 202612250200, EasyPrivacy 202612140200");
        assert!(newer(new, old));
        assert!(newer(old, ""));
        assert!(!newer(old, new) && !newer(old, old) && !newer("", old));
        // One older: whoever serves it is behind.
        assert!(!newer("EasyList 202612250200, EasyPrivacy 202612130200", old));
    }

    #[test]
    fn tells_the_age() {
        assert_eq!(day(197001010000), Some(0));
        assert_eq!(day(202403010000).zip(day(202402290000)).map(|(a, b)| a - b), Some(1));
        assert_eq!(day(202612260000), Some(20_813));
        assert_eq!(age("EasyList 202612250200, EasyPrivacy 202612140200", 20_813), Some(12));
        assert_eq!(age("EasyList 202612270200", 20_813), Some(0));
        assert_eq!(age("mine", 20_813), None);
    }

    #[test]
    fn takes_only_whole_lists() {
        let list = "[Adblock Plus 2.0]\n! Version: 202612250200\n! Title: EasyList\n||ads.test^\n";
        assert_eq!(version(list, 1).unwrap(), "EasyList 202612250200");
        assert!(version(list, 2).unwrap_err().contains("only 1 rules"));
        assert!(version("<html>! Title: EasyList", 1).is_err());
        assert!(version("[Adblock Plus 2.0]\n! Title: EasyList\n||a.test^", 1).is_err());
    }
}
