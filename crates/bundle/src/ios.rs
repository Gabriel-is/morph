//! The tracker lists for the iPhone app (docs/design/iphone.md):
//! `cargo run -p morph-bundle -- --ios-rules <folder>`.
//!
//! Apple's engine doesn't let an app look at each request. It takes lists of
//! rules in its own format instead (`WKContentRuleList`). Each list stays a
//! file of its own: an exception in one can't switch off another.
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use anyhow::{Context, ensure};
use std::collections::HashSet;
use std::path::Path;

/// WebKit refuses a list with more rules than this.
const MOST: usize = 150_000;

/// The one built-in rule WebKit's patterns can't say, since they have no "or":
/// Google's ad pixels on the visitor's own country domain. One rule per path
/// says the same.
const GOOGLE_ADS: &str = r"/^https?:\/\/([a-z0-9-]+\.)*google\.(com|[a-z]{2}|com?\.[a-z]{2})\/(ads|pagead|ccm)\//$third-party";

fn is_rule(line: &str) -> bool {
    !line.is_empty() && !line.starts_with('!') && !line.starts_with('[')
}

fn hides(line: &str) -> bool {
    ["##", "#@#", "#?#", "#$#"].iter().any(|m| line.contains(m))
}

/// One list's rules of one kind as WebKit's JSON, and the lines that couldn't
/// be converted.
fn convert(list: &str, kind: RuleTypes) -> anyhow::Result<(Vec<serde_json::Value>, Vec<&str>)> {
    let cosmetic = matches!(kind, RuleTypes::CosmeticOnly);
    let mut set = FilterSet::new(true); // the converter needs each rule's text
    set.add_filter_list(list.to_owned(), ParseOptions { rule_types: kind, ..ParseOptions::default() });
    let Ok((rules, used)) = set.into_content_blocking() else { anyhow::bail!("the converter needs debug mode") };
    let used: HashSet<&str> = used.iter().map(String::as_str).collect();
    let lost = list.lines().map(str::trim).filter(|l| is_rule(l) && hides(l) == cosmetic && !used.contains(l)).collect();
    let mut rules = rules.iter().map(serde_json::to_value).collect::<Result<Vec<_>, _>>()?;
    if !cosmetic {
        rules = with_ends(list, rules);
    }
    Ok((rules, lost))
}

/// How the converter starts a rule for a host ("||").
const HOST: &str = r"^[^:]+:(//)?([^/]+\.)?";
/// What "^" stands for in these lists: anything that can't be part of a name.
const END: &str = "[^a-z0-9_.%-]";

/// "^" says a name ends there. The converter leaves it out at the end of a
/// rule, so "||memo.co^" would block memo.com too, and takes it literally
/// anywhere else, so those rules would never match. This puts both right.
fn with_ends(list: &str, rules: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let (mut ends, mut open) = (HashSet::new(), HashSet::new());
    for line in list.lines().map(str::trim).filter(|l| is_rule(l) && !hides(l)) {
        let line = line.strip_prefix("@@").unwrap_or(line);
        let body = match line.rsplit_once('$') {
            Some((b, options)) if options.starts_with(|c: char| c.is_ascii_alphabetic() || c == '~') => b,
            _ => line,
        };
        let (start, rest) = if let Some(r) = body.strip_prefix("||") { (HOST, r) } else if let Some(r) = body.strip_prefix('|') { ("^", r) } else { ("", body) };
        let (name, set) = match rest.strip_suffix('^') { Some(n) => (n, &mut ends), None => (rest, &mut open) };
        set.insert(format!("{start}{}", pattern(name)));
    }
    let mut out = Vec::with_capacity(rules.len());
    for mut rule in rules {
        let was = rule["trigger"]["url-filter"].as_str().unwrap_or_default().to_owned();
        let now = was.replace(r"\^", END);
        let key = was.to_ascii_lowercase();
        let mut say = |p: String| {
            rule["trigger"]["url-filter"] = p.into();
            out.push(rule.clone());
        };
        if !ends.contains(&key) || open.contains(&key) {
            say(now);
        } else if was.strip_prefix(HOST).is_some_and(|h| !h.contains('/')) {
            say(now + "[/:]"); // a host always has one of these after it
        } else {
            // The end of the address counts too, and WebKit has no "or".
            say(format!("{now}{END}"));
            say(now + "$");
        }
    }
    out
}

/// Part of a rule as the converter writes it.
fn pattern(name: &str) -> String {
    let mut p = String::new();
    for c in name.to_ascii_lowercase().chars() {
        match c {
            '*' => p.push_str(".*"),
            '.' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\' => p.extend(['\\', c]),
            _ => p.push(c),
        }
    }
    p
}

/// Morph's own list has to arrive whole, so a rule that's lost is an error.
fn floor(list: &str) -> anyhow::Result<Vec<serde_json::Value>> {
    let (mut rules, lost) = convert(list, RuleTypes::NetworkOnly)?;
    for line in lost {
        ensure!(line == GOOGLE_ADS, "a built-in tracker rule can't be converted for the iPhone: {line}");
        for path in ["ads", "pagead", "ccm"] {
            rules.push(serde_json::json!({
                "action": { "type": "block" },
                "trigger": { "url-filter": format!(r"^https?://([a-z0-9-]+\.)*google\.[a-z.]+/{path}/"), "load-type": ["third-party"] },
            }));
        }
    }
    Ok(rules)
}

fn write(out: &Path, name: &str, rules: &[serde_json::Value]) -> anyhow::Result<()> {
    ensure!(!rules.is_empty() && rules.len() <= MOST, "{name}: {} rules; WebKit takes 1 to {MOST}", rules.len());
    std::fs::write(out.join(format!("{name}.json")), serde_json::to_vec(rules)?)?;
    Ok(())
}

pub fn bundle(lists: Option<&[String]>, floor_list: &str, out: &Path) -> anyhow::Result<()> {
    let lists = lists.context("the iPhone app isn't built without its tracker lists")?;
    if out.exists() {
        std::fs::remove_dir_all(out)?;
    }
    std::fs::create_dir_all(out)?;
    write(out, "tracker-floor-network", &floor(floor_list)?)?;
    for (name, text) in crate::filters::LISTS.iter().zip(lists) {
        let (mut kept, mut gone) = (0, 0);
        for (suffix, kind) in [("network", RuleTypes::NetworkOnly), ("cosmetic", RuleTypes::CosmeticOnly)] {
            let (rules, lost) = convert(text, kind)?;
            println!("{name} {suffix}: {} rules for WebKit, {} lines couldn't be converted", rules.len(), lost.len());
            (kept, gone) = (kept + rules.len(), gone + lost.len());
            write(out, &format!("{name}-{suffix}"), &rules)?;
        }
        // Pop-up rules never convert (4% of EasyList in 2026). More than twice
        // that means the converter or the list changed.
        ensure!(gone * 10 < kept, "{name}: too many lines couldn't be converted");
    }
    let (_, sources) = crate::filters::versions(lists);
    std::fs::write(
        out.join("NOTICE.txt"),
        format!(
            "Morph blocks ads and trackers with these filter lists, by the EasyList authors (https://easylist.to/).\n\
             The .json files are the same rules in the format Apple's WebKit takes, made by Morph's bundler\n\
             (crates/bundle/src/ios.rs). Rules that format can't say, mostly about pop-ups, are left out.\n\n{sources}\
             Licence: dual GPL-3.0-or-later / CC BY-SA 3.0-or-later (https://easylist.to/pages/licence.html).\n\
             Morph uses them under the GPL.\n"
        ),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_list_arrives_whole() {
        let rules = floor(crate::FLOOR).unwrap();
        let text = serde_json::to_string(&rules).unwrap();
        // Each host the list names is in some rule, as a pattern.
        for host in crate::FLOOR.lines().filter_map(|l| l.strip_prefix("||")).filter_map(|l| l.split(['^', '/', '*', '$']).next()) {
            let host = host.trim_end_matches('.').replace('.', r"\\.");
            assert!(text.contains(&host), "{host} is missing");
        }
        for path in ["ads", "pagead", "ccm"] {
            assert!(text.contains(&format!("+/{path}/")), "Google's {path} pixels are missing");
        }
    }

    #[test]
    fn a_built_in_rule_that_cannot_be_said_stops_the_build() {
        let e = floor("||fine.test^\n/^https?:\\/\\/(a|b)\\.test\\//").unwrap_err().to_string();
        assert!(e.contains("(a|b)"), "{e}");
    }

    #[test]
    fn a_name_ends_where_the_list_says() {
        // The last rule is the converter's own: a page you go to always opens.
        let say = |l: &str| convert(l, RuleTypes::NetworkOnly).unwrap().0.iter().map(|r| r["trigger"]["url-filter"].as_str().unwrap().to_owned()).filter(|p| p != ".*").collect::<Vec<_>>();
        let is = |l: &str, want: &[&str]| assert_eq!(say(l), want.iter().map(|w| w.replace("HOST", HOST).replace("END", END)).collect::<Vec<_>>(), "{l}");
        is("||memo.co^", &[r"HOSTmemo\.co[/:]"]);
        is("||memo.co^$third-party", &[r"HOSTmemo\.co[/:]"]);
        is("@@||memo.co^$script", &[r"HOSTmemo\.co[/:]"]);
        is("||a.test/tr^", &[r"HOSTa\.test/trEND", r"HOSTa\.test/tr$"]);
        is("||a.test^*/ad.js", &[r"HOSTa\.testEND.*/ad\.js"]);
        is("/banner^", &["/bannerEND", "/banner$"]);
        // Nothing says these end.
        is("||a.test/tr", &[r"HOSTa\.test/tr"]);
        is("/banner/x", &["/banner/x"]);
    }

    #[test]
    fn no_lists_no_app() {
        assert!(bundle(None, crate::FLOOR, Path::new("/nonexistent")).is_err());
    }
}
