//! Blocks WebSocket connections to trackers (tracking design H7).
//!
//! CEF's request hook, where Morph does the rest of its blocking, never sees
//! a WebSocket. Chromium's own rule engine for extensions
//! (declarativeNetRequest) does, for pages and workers alike. So the bundle
//! carries a small extension with no code and no access to pages, only rules
//! listing the tracker hosts. Morph loads it at launch (shell/src/app.rs).
use std::collections::BTreeSet;
use std::path::Path;

/// Hosts a list blocks outright for third parties, WebSockets included:
/// `||host^`, with no options other than these.
fn hosts(list: &str) -> impl Iterator<Item = &str> {
    list.lines().filter_map(|l| {
        let (host, rest) = l.trim().strip_prefix("||")?.split_once('^')?;
        let options = match rest {
            "" => return valid(host),
            r => r.strip_prefix('$')?,
        };
        options.split(',').all(|o| matches!(o, "third-party" | "3p" | "websocket")).then(|| valid(host))?
    })
}

/// Exceptions the lists make for a host on certain sites, as (host, sites):
/// `@@||host…$domain=a.com|b.com`, for WebSockets or for every request type.
fn exceptions(list: &str) -> impl Iterator<Item = (&str, Vec<&str>)> {
    list.lines().filter_map(|l| {
        let (pattern, options) = l.trim().strip_prefix("@@||")?.split_once('$')?;
        let end = pattern.find(['^', '/']).unwrap_or(pattern.len());
        let (host, path) = pattern.split_at(end);
        let (mut sites, mut websocket) = (Vec::new(), false);
        for o in options.split(',') {
            match o {
                "third-party" | "3p" => {}
                "websocket" => websocket = true,
                o => sites = o.strip_prefix("domain=")?.split('|').map(valid).collect::<Option<_>>()?,
            }
        }
        // A path rule counts only if it's about WebSockets.
        (!sites.is_empty() && (websocket || path == "^" || path.is_empty())).then_some((valid(host)?, sites))
    })
}

/// requestDomains takes plain lower-case hosts only: no paths or wildcards.
fn valid(host: &str) -> Option<&str> {
    let ok = host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
    ok.then_some(host)
}

fn rule(id: usize, priority: u32, action: &str, domains: impl serde::Serialize) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "priority": priority,
        "action": { "type": action },
        "condition": { "requestDomains": domains, "resourceTypes": ["websocket"], "domainType": "thirdParty" },
    })
}

/// Write the extension to `out`. The lists' own exceptions beat the lists,
/// and `floor` (Morph's built-in trackers) beats both.
pub fn bundle(lists: &[String], floor: &str, out: &Path) -> anyhow::Result<()> {
    let built_in: BTreeSet<&str> = hosts(floor).collect();
    anyhow::ensure!(!built_in.is_empty(), "no built-in tracker hosts found");
    let mut rules = vec![rule(1, 3, "block", built_in)];
    let listed: BTreeSet<&str> = lists.iter().flat_map(|l| hosts(l)).collect();
    if !listed.is_empty() {
        rules.push(rule(2, 1, "block", listed));
    }
    for (host, sites) in lists.iter().flat_map(|l| exceptions(l)) {
        let mut r = rule(rules.len() + 1, 2, "allow", [host]);
        r["condition"]["initiatorDomains"] = serde_json::json!(sites);
        rules.push(r);
    }
    if out.exists() {
        std::fs::remove_dir_all(out)?;
    }
    std::fs::create_dir_all(out)?;
    let manifest = serde_json::json!({
        "manifest_version": 3,
        "name": "Morph tracker blocking (WebSockets)",
        "description": "Part of Morph. Blocks live connections to trackers. It contains no code and can't read pages.",
        "version": env!("CARGO_PKG_VERSION"),
        "permissions": ["declarativeNetRequest"],
        "declarative_net_request": { "rule_resources": [{ "id": "trackers", "enabled": true, "path": "rules.json" }] },
    });
    std::fs::write(out.join("manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    std::fs::write(out.join("rules.json"), serde_json::to_string(&rules)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_whole_host_rules() {
        let list = "||a.com^\n||b.com^$third-party\n||ws.c.com^$websocket,third-party\n\
                    ||d.com^$script\n||e.com/path^\n||f.*^\n||g.com^$domain=x.com\n@@||h.com^\n! ||i.com^\n||j^\n||k.com^path\n";
        assert_eq!(hosts(list).collect::<Vec<_>>(), ["a.com", "b.com", "ws.c.com"]);
    }

    #[test]
    fn takes_exceptions_for_named_sites() {
        let list = "@@||live.a.com/ws$websocket,domain=x.com|y.com\n@@||b.com^$third-party,domain=x.com\n@@||c.com/img$domain=x.com\n\
                    @@||d.com^\n@@||e.com^$domain=~x.com\n@@||f.com^$script,domain=x.com\n||g.com^$domain=x.com\n";
        let got: Vec<_> = exceptions(list).collect();
        assert_eq!(got, [("live.a.com", vec!["x.com", "y.com"]), ("b.com", vec!["x.com"])]);
    }
}
