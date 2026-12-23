//! Blocks WebSocket connections to trackers (tracking design H7).
//!
//! CEF's request hook, where Morph does the rest of its blocking, never sees
//! a WebSocket. Chromium's own rule engine for extensions
//! (declarativeNetRequest) does, for pages and workers alike. So the bundle
//! carries a small extension, with no code and no access to pages: one rule
//! that lists the tracker hosts. Morph loads it at launch (shell/src/app.rs).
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

/// requestDomains takes plain lower-case hosts only: no paths or wildcards.
fn valid(host: &str) -> Option<&str> {
    let ok = host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
    ok.then_some(host)
}

/// Write the extension to `out`; returns how many hosts it blocks.
pub fn bundle(lists: &[String], out: &Path) -> anyhow::Result<usize> {
    let domains: BTreeSet<&str> = lists.iter().flat_map(|l| hosts(l)).collect();
    anyhow::ensure!(!domains.is_empty(), "no tracker hosts found");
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
    let rules = serde_json::json!([{
        "id": 1,
        "action": { "type": "block" },
        "condition": { "requestDomains": domains, "resourceTypes": ["websocket"], "domainType": "thirdParty" },
    }]);
    std::fs::write(out.join("manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    std::fs::write(out.join("rules.json"), serde_json::to_string(&rules)?)?;
    Ok(domains.len())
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
}
