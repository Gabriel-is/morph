//! Ships EasyList and EasyPrivacy in the bundle (tracking design H1).
//!
//! The lists aren't in the repo: `scripts/fetch-filters.sh` downloads them to
//! `.cef/lists`. Here they're compiled into one `filters.dat`, which Morph
//! loads at launch in a few ms instead of parsing 140k rules (~440 ms).
use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use std::path::Path;

pub const LISTS: [&str; 2] = ["easylist", "easyprivacy"];

/// Value of a `! Key: value` header line.
fn header<'a>(text: &'a str, key: &str) -> &'a str {
    text.lines()
        .take(30)
        .find_map(|l| l.strip_prefix("! ")?.strip_prefix(key)?.strip_prefix(": "))
        .unwrap_or("unknown")
        .trim()
}

/// The downloaded lists' text, or None (with a warning) if they're missing.
pub fn read(lists: &Path) -> anyhow::Result<Option<Vec<String>>> {
    if LISTS.iter().any(|n| !lists.join(format!("{n}.txt")).is_file()) {
        eprintln!(
            "WARNING: no filter lists in {}; this bundle blocks only the built-in trackers. Run ./scripts/fetch-filters.sh first.",
            lists.display()
        );
        return Ok(None);
    }
    let mut texts = Vec::new();
    for name in LISTS {
        let text = std::fs::read_to_string(lists.join(format!("{name}.txt")))?;
        // A captive portal or error page would otherwise ship as an empty list.
        anyhow::ensure!(text.starts_with("[Adblock Plus") && text.lines().count() > 1000, "{name}.txt doesn't look like a filter list");
        let file = lists.join(format!("{name}.txt"));
        let days = std::fs::metadata(&file)?.modified()?.elapsed().map_or(0, |d| d.as_secs() / 86_400);
        if days > 7 {
            eprintln!("WARNING: {} is {days} days old. Run ./scripts/fetch-filters.sh to update it.", file.display());
        }
        texts.push(text);
    }
    Ok(Some(texts))
}

/// Each list's name and version, and where its text comes from, for the notice.
pub fn versions(lists: &[String]) -> (Vec<String>, String) {
    let mut versions = Vec::new();
    let mut sources = String::new();
    for (name, text) in LISTS.iter().zip(lists) {
        let (title, version, commit) = (header(text, "Title"), header(text, "Version"), header(text, "Commit"));
        versions.push(format!("{title} {version}"));
        sources.push_str(&format!(
            "{title}, version {version}\n  List:   https://easylist.to/easylist/{name}.txt\n  Source: https://github.com/easylist/easylist/tree/{commit}\n\n"
        ));
    }
    (versions, sources)
}

/// Write `filters.dat`, `VERSION.txt` and `NOTICE.txt` to `out`. Without
/// downloaded lists the bundle still blocks, with the built-in list only.
pub fn bundle(lists: Option<&[String]>, out: &Path) -> anyhow::Result<()> {
    if out.exists() {
        std::fs::remove_dir_all(out)?;
    }
    let Some(lists) = lists else { return Ok(()) };
    let mut set = FilterSet::new(false);
    for text in lists {
        set.add_filter_list(text.clone(), ParseOptions::default());
    }
    let (versions, sources) = versions(lists);
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("filters.dat"), Engine::new_with_filter_set(set).serialize())?;
    std::fs::write(out.join("VERSION.txt"), versions.join(", "))?;
    std::fs::write(
        out.join("NOTICE.txt"),
        format!(
            "Morph blocks ads and trackers with these filter lists, by the EasyList authors (https://easylist.to/).\n\
             filters.dat is a compiled form of them, made by Morph's bundler with no rules changed.\n\n{sources}\
             Licence: dual GPL-3.0-or-later / CC BY-SA 3.0-or-later (https://easylist.to/pages/licence.html).\n\
             Morph uses them under the GPL.\n"
        ),
    )?;
    Ok(())
}
