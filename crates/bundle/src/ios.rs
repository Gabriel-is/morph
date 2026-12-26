//! The tracker lists for the iPhone app (docs/design/iphone.md):
//! `cargo run -p morph-bundle -- --ios-rules <folder>`.
//!
//! Apple's engine doesn't let an app look at each request. It takes lists of
//! rules in its own format instead (`WKContentRuleList`). Each list stays a
//! file of its own: an exception in one can't switch off another.
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use anyhow::{Context, ensure};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// WebKit refuses a list with more rules than this.
const MOST: usize = 150_000;

/// The one built-in rule WebKit's patterns can't say, since they have no "or":
/// Google's ad pixels on the visitor's own country domain. One rule per path
/// and kind of domain says the same.
const GOOGLE_ADS: &str = r"/^https?:\/\/([a-z0-9-]+\.)*google\.(com|[a-z]{2}|com?\.[a-z]{2})\/(ads|pagead|ccm)\//$third-party";

fn is_rule(line: &str) -> bool {
    !line.is_empty() && !line.starts_with('!') && !line.starts_with('[')
}

fn hides(line: &str) -> bool {
    ["##", "#@#", "#?#", "#$#"].iter().any(|m| line.contains(m))
}

/// One list's rules of one kind as WebKit's JSON, and the lines that couldn't
/// be converted.
fn converted(list: &str, kind: RuleTypes) -> anyhow::Result<(Vec<Value>, Vec<&str>)> {
    let cosmetic = matches!(kind, RuleTypes::CosmeticOnly);
    let mut set = FilterSet::new(true); // the converter needs each rule's text
    set.add_filter_list(list.to_owned(), ParseOptions { rule_types: kind, ..ParseOptions::default() });
    let Ok((rules, used)) = set.into_content_blocking() else { anyhow::bail!("the converter needs debug mode") };
    let used: HashSet<&str> = used.iter().map(String::as_str).collect();
    let lost = list.lines().map(str::trim).filter(|l| is_rule(l) && hides(l) == cosmetic && !used.contains(l)).collect();
    Ok((rules.iter().map(serde_json::to_value).collect::<Result<_, _>>()?, lost))
}

/// What to block.
fn blocking(list: &str) -> anyhow::Result<(Vec<Value>, Vec<&str>)> {
    let (rules, mut lost) = converted(list, RuleTypes::NetworkOnly)?;
    let mut rules = with_ends(list, rules);
    // A rule only for pages you go to has no kind the converter knows, and
    // WebKit reads none as all of them. A page you go to opens anyway.
    rules.retain(|r| r["trigger"]["resource-type"].as_array().is_none_or(|t| !t.is_empty()));
    lost.retain(|l| !l.contains(SHOWS_ADS)); // hiding() uses these
    Ok((rules, lost))
}

/// The option for sites where only rules made for that site may hide anything.
const SHOWS_ADS: &str = "$generichide";

/// What to hide. The converter does three things wrong here. It reads "not on
/// this site" as "on every other site", it leaves out the sites where general
/// rules don't hide anything, and it names a site without its subdomains.
fn hiding(list: &str) -> anyhow::Result<(Vec<Value>, Vec<&str>)> {
    let list_of = |keep: fn(&&str) -> bool| list.lines().map(str::trim).filter(|l| is_rule(l)).filter(keep).collect::<Vec<_>>().join("\n");
    let mut not_on: HashMap<&str, Vec<&str>> = HashMap::new();
    for (sites, what) in list.lines().filter(|l| is_rule(l)).filter_map(|l| l.trim().split_once("#@#")) {
        not_on.entry(what).or_default().extend(sites.split(','));
    }
    let used = list_of(|l| !l.contains("#@#"));
    let (rules, lost) = converted(&used, RuleTypes::CosmeticOnly)?;
    let lost: HashSet<String> = lost.into_iter().map(str::to_owned).collect();
    let (mut general, mut own) = (vec![], vec![]);
    for rule in rules {
        let what = rule["action"]["selector"].as_str().context("a hiding rule hides something")?;
        let not = not_on.get(what).map(Vec::as_slice).unwrap_or_default();
        if not.contains(&"") {
            continue; // not on any site
        }
        let sites = |key: &str| rule["trigger"][key].as_array().into_iter().flatten().filter_map(Value::as_str).map(|s| s.trim_start_matches('*').to_owned()).collect::<Vec<_>>();
        let star = |s: &[String]| s.iter().map(|s| format!("*{s}")).collect::<Vec<_>>();
        // Only the page's own address decides. Without "document", its images
        // would each decide again, and WebKit would skip the exceptions.
        let mut trigger = json!({ "url-filter": ".*", "resource-type": ["document"] });
        let to = if rule["trigger"].get("if-domain").is_some() {
            let mut on = sites("if-domain");
            on.retain(|s| !not.iter().any(|n| s == n || s.strip_suffix(n).is_some_and(|r| r.ends_with('.'))));
            if on.is_empty() {
                continue;
            }
            trigger["if-domain"] = star(&on).into();
            &mut own
        } else {
            let mut off = sites("unless-domain");
            off.extend(not.iter().map(|s| (*s).to_owned()));
            if !off.is_empty() {
                trigger["unless-domain"] = star(&off).into();
            }
            &mut general
        };
        to.push(json!({ "action": rule["action"], "trigger": trigger }));
    }
    let shows = list_of(|l| l.starts_with("@@") && l.contains(SHOWS_ADS)).replace("$generichide,", "$").replace(SHOWS_ADS, "");
    let (excepted, _) = blocking(&shows)?;
    for mut rule in excepted.into_iter().filter(|r| r["trigger"]["url-filter"] != ".*") {
        let trigger = rule["trigger"].as_object_mut().context("a rule has a trigger")?;
        trigger.remove("load-type");
        trigger.insert("resource-type".into(), json!(["document"]));
        general.push(rule); // undoes what's before it, and not what's after
    }
    general.append(&mut own);
    Ok((general, list.lines().map(str::trim).filter(|l| lost.contains(*l)).collect()))
}

/// How the converter starts a rule for a host ("||").
const HOST: &str = r"^[^:]+:(//)?([^/]+\.)?";
/// What "^" stands for in these lists: anything that can't be part of a name.
const END: &str = "[^a-z0-9_.%-]";

/// "^" says a name ends there. The converter leaves it out at the end of a
/// rule, so "||memo.co^" would block memo.com too, and takes it literally
/// anywhere else, so those rules would never match. This puts both right.
fn with_ends(list: &str, rules: Vec<Value>) -> Vec<Value> {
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
fn floor(list: &str) -> anyhow::Result<Vec<Value>> {
    let (mut rules, lost) = blocking(list)?;
    for line in lost {
        ensure!(line == GOOGLE_ADS, "a built-in tracker rule can't be converted for the iPhone: {line}");
        for path in ["ads", "pagead", "ccm"] {
            for country in ["com", "[a-z][a-z]", r"com?\.[a-z][a-z]"] {
                rules.push(json!({
                    "action": { "type": "block" },
                    "trigger": { "url-filter": format!(r"^https?://([a-z0-9-]+\.)*google\.{country}/{path}/"), "load-type": ["third-party"] },
                }));
            }
        }
    }
    Ok(rules)
}

fn write(out: &Path, name: &str, rules: &[Value]) -> anyhow::Result<()> {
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
        for (suffix, (rules, lost)) in [("network", blocking(text)?), ("cosmetic", hiding(text)?)] {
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
            assert!(text.contains(&format!("com/{path}/")), "Google's {path} pixels are missing");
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
        let say = |l: &str| blocking(l).unwrap().0.iter().map(|r| r["trigger"]["url-filter"].as_str().unwrap().to_owned()).filter(|p| p != ".*").collect::<Vec<_>>();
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

    /// The iPhone's tests check that WebKit reads this as meant.
    #[test]
    fn hiding_follows_the_lists_exceptions() {
        let list = "##.plain\n##.ad\n##.sponsor\n##.off\nshop.test##.promo\nquiet.test##.own\nshop.test,a.test##.gone\n\
            news.test#@#.ad\nshop.test#@#.sponsor\nelse.test#@#.promo\n#@#.off\nshop.test,a.test#@#.gone\n@@||quiet.test^$generichide";
        let (rules, lost) = hiding(list).unwrap();
        assert!(lost.is_empty(), "{lost:?}");
        let want: Vec<Value> = serde_json::from_str(include_str!("../../../ios/Tests/hiding.json")).unwrap();
        assert_eq!(rules, want, "{}", serde_json::to_string_pretty(&rules).unwrap());
    }

    #[test]
    fn rules_only_for_pages_you_go_to_are_left_out() {
        assert!(blocking("||a.test^$document").unwrap().0.iter().all(|r| r["trigger"]["url-filter"] == ".*"));
    }

    #[test]
    fn no_lists_no_app() {
        assert!(bundle(None, crate::FLOOR, Path::new("/nonexistent")).is_err());
    }
}
