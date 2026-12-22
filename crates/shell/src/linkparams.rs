//! Link decoration (tracking design A5, bite T3): ad and email platforms add
//! a per-click ID to links (`gclid`, `fbclid`, ...), so the site you land on
//! can tie the visit to the click, and to you, across sites. Morph removes
//! known tracking parameters from every page and frame navigation before the
//! request leaves the browser. Other parameters, their order, and the
//! fragment are kept.
//!
//! The list follows Brave's and Firefox's query-stripping lists (per-click
//! and per-recipient IDs), plus the `utm_*` campaign tags per the design.

/// Parameters removed by exact name (compared case-insensitively).
const EXACT: &[&str] = &[
    // ad platforms
    "gclid", "gclsrc", "gbraid", "wbraid", "dclid", "gad_source", "fbclid", "msclkid", "twclid", "ttclid",
    "yclid", "li_fat_id", "epik", "igshid", "igsh", "srsltid", "rdt_cid", "sccid", "irclid", "ndclid",
    // email and marketing platforms
    "mc_eid", "_hsenc", "_hsmi", "__hssc", "__hstc", "__hsfp", "hsctatracking", "oly_anon_id", "oly_enc_id",
    "vero_id", "vero_conv", "mkt_tok", "_kx", "wickedid", "ml_subscriber", "ml_subscriber_hash", "s_cid",
    "_openstat", "rb_clickid", "ss_email_id", "bsft_uid", "bsft_clkid", "ef_id", "spm",
];

/// Parameter name prefixes removed (case-insensitively).
const PREFIXES: &[&str] = &["utm_"];

fn tracking(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    EXACT.contains(&n.as_str()) || PREFIXES.iter().any(|p| n.starts_with(p))
}

/// The URL without tracking parameters, or None if there was nothing to
/// remove (so callers leave the request alone).
pub fn strip(url: &str) -> Option<String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    let (before_frag, frag) = match url.find('#') {
        Some(i) => (&url[..i], &url[i..]),
        None => (url, ""),
    };
    let (base, query) = before_frag.split_once('?')?;
    let parts: Vec<&str> = query.split('&').collect();
    let kept: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|p| {
            let name = p.split('=').next().unwrap_or("");
            !tracking(&percent_decode_name(name))
        })
        .collect();
    if kept.len() == parts.len() {
        return None;
    }
    let mut out = base.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    out.push_str(frag);
    Some(out)
}

/// Names are compared decoded, so `%67clid` can't slip past.
fn percent_decode_name(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::strip;

    #[test]
    fn strips_trackers_and_keeps_the_rest() {
        assert_eq!(strip("https://a.test/p?fbclid=X&id=7&gclid=Y#top").as_deref(), Some("https://a.test/p?id=7#top"));
        assert_eq!(strip("https://a.test/p?utm_source=x&utm_medium=y").as_deref(), Some("https://a.test/p"));
        assert_eq!(strip("https://a.test/p?UTM_Source=x&q=1").as_deref(), Some("https://a.test/p?q=1"));
        assert_eq!(strip("https://a.test/p?%67clid=1&q=1").as_deref(), Some("https://a.test/p?q=1"));
        assert_eq!(strip("https://a.test/p?q=1&page=2"), None);
        assert_eq!(strip("https://a.test/p"), None);
        assert_eq!(strip("https://a.test/p#x?gclid=1"), None, "a fragment isn't a query");
        assert_eq!(strip("data:text/html,?gclid=1"), None);
        assert_eq!(strip("https://a.test/p?myfbclid=1"), None, "exact names only");
    }
}
