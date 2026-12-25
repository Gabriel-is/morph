//! `cargo run --release -- <out dir> <list.txt>...`
//! Writes `<list>.json` for each list, in the format WKContentRuleList takes,
//! and says how many rules made it and which kinds didn't.
use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use std::collections::HashSet;
use std::path::Path;

/// WebKit refuses a list with more rules than this.
const MOST: usize = 150_000;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (out, lists) = args.split_first().expect("usage: <out dir> <list.txt>...");
    std::fs::create_dir_all(out).unwrap();
    for list in lists {
        let text = std::fs::read_to_string(list).unwrap();
        let name = Path::new(list).file_stem().unwrap().to_str().unwrap();
        let written: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('!') && !l.starts_with('[')).collect();
        // Requests only first, then with element hiding.
        for (suffix, types) in [("network", RuleTypes::NetworkOnly), ("cosmetic", RuleTypes::CosmeticOnly)] {
            let mut set = FilterSet::new(true);
            set.add_filter_list(text.clone(), ParseOptions { rule_types: types, ..ParseOptions::default() });
            let (mut rules, used) = set.into_content_blocking().expect("debug mode is on");
            let used: HashSet<&str> = used.iter().map(String::as_str).collect();
            let kind = |l: &&&str| ["##", "#@#", "#?#", "#$#"].iter().any(|m| l.contains(m)) == (suffix == "cosmetic");
            let all = written.iter().filter(kind).count();
            let lost: Vec<&&str> = written.iter().filter(kind).filter(|l| !used.contains(**l)).collect();
            if rules.is_empty() { continue }
            // Morph's own list must arrive whole: a rule WebKit's patterns can't
            // say is written out by hand here, or this stops.
            if name == "tracker-floor" {
                for l in &lost {
                    assert!(l.contains("(ads|pagead|ccm)"), "a built-in rule doesn't convert: {l}");
                    for path in ["ads", "pagead", "ccm"] {
                        rules.insert(0, serde_json::from_value(serde_json::json!({
                            "action": { "type": "block" },
                            // No "or" in WebKit's patterns, hence one rule per path and any ending.
                            "trigger": { "url-filter": format!("^https?://([a-z0-9-]+\\.)*google\\.[a-z.]+/{path}/"), "load-type": ["third-party"] },
                        })).unwrap());
                    }
                }
            }
            assert!(rules.len() <= MOST, "{name}: {} rules, WebKit takes {MOST}", rules.len());
            let json = serde_json::to_string(&rules).unwrap();
            println!("{name} {suffix}: {all} rules written, {} lost, {} WebKit rules, {} KB", lost.len(), rules.len(), json.len() / 1024);
            for l in lost.iter().take(if std::env::var_os("ALL").is_some() { usize::MAX } else { 5 }) { println!("    lost: {l}") }
            std::fs::write(Path::new(out).join(format!("{name}-{suffix}.json")), json).unwrap();
        }
    }
}
