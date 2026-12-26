//! Bookmarks and history from another browser's file: Safari's export (the zip
//! an iPhone makes, or a file from it), the bookmarks page every browser can
//! write, and the `Bookmarks` file of Chromium browsers, Morph on the Mac
//! included.
//!
//! Safari's zip also holds passwords and payment cards in plain text. Those
//! files are never unpacked further than it takes to know what they are, and
//! nothing from them is returned.

use serde_json::{Value, json};
use std::path::Path;

// Years of history are about 25 MB. As JSON it takes several times that much
// memory, and iOS ends an app that takes too much.
const MAX_FILE: u64 = 64 << 20;
const MAX_UNPACKED: usize = 64 << 20;
/// Each thing in a file takes some 600 bytes once it's read, however little it
/// says in the file. These are far more than years of browsing.
const MAX_ITEMS: usize = 500_000;
const MAX_PARTS: usize = 5_000_000;
/// Longer than any name; also how far to look for the end of one.
const MAX_NAME: usize = 2048;
/// Folders deeper than this end up in the one above.
const MAX_DEPTH: usize = 40;

#[derive(Default)]
struct Found {
    /// `{name, url}` or `{name, children}`.
    bookmarks: Vec<Value>,
    /// `{url, title, last, count}`, `last` in seconds since 1970.
    history: Vec<Value>,
    /// Bookmarks that aren't web pages, such as scripts.
    skipped: usize,
    items: usize,
    parts: usize,
}

const TOO_BIG: &str = "This file is too big.";

pub fn read(file: &Path) -> Result<Value, String> {
    let size = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE {
        return Err(TOO_BIG.into());
    }
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    let mut found = Found::default();
    if bytes.starts_with(b"PK") {
        for f in unzip(&bytes)? {
            // One damaged file doesn't stop the others.
            if found.add(&f).is_err_and(|e| e == TOO_BIG) {
                return Err(TOO_BIG.into());
            }
        }
        if found.bookmarks.is_empty() && found.history.is_empty() {
            return Err("There are no bookmarks or history in this export.".into());
        }
    } else {
        found.add(&bytes)?;
    }
    Ok(json!({ "bookmarks": found.bookmarks, "history": found.history, "skipped": found.skipped }))
}

impl Found {
    fn add(&mut self, bytes: &[u8]) -> Result<(), String> {
        let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes));
        for b in text.bytes() {
            self.items += usize::from(matches!(b, b'{' | b'<'));
            self.parts += usize::from(matches!(b, b',' | b'['));
        }
        if self.items > MAX_ITEMS || self.parts > MAX_PARTS {
            return Err(TOO_BIG.into());
        }
        let unknown = || "This isn't a bookmarks or history file that Morph can read.".to_string();
        if text.trim_start().starts_with('<') {
            if !starts_with(text.trim_start(), "<!doctype netscape-bookmark-file") {
                return Err(unknown());
            }
            self.page(&text);
            return Ok(());
        }
        let v: Value = serde_json::from_str(&text).map_err(|_| unknown())?;
        if let Some(roots) = v["roots"].as_object() {
            for name in ["bookmark_bar", "other", "synced"] {
                let mut found = vec![];
                roots.get(name).inspect(|r| self.node(r, 0, &mut found));
                self.bookmarks.extend(found.into_iter().filter(|n| n["children"].as_array().is_some_and(|c| !c.is_empty())));
            }
            return Ok(());
        }
        for h in v["history"].as_array().ok_or_else(unknown)? {
            // Pages that only sent Safari on elsewhere, or didn't open, aren't
            // places you've been.
            if h["destination_url"].is_string() || h["latest_visit_was_load_failure"] == true {
                continue;
            }
            let Some(url) = h["url"].as_str().filter(|u| is_web(u)) else { continue };
            let last = h["time_usec"].as_f64().unwrap_or_default() / 1e6;
            self.history.push(json!({ "url": url, "title": short(h["title"].as_str().unwrap_or_default()), "last": last, "count": h["visits_count"].as_u64().unwrap_or(1).clamp(1, 1_000_000) }));
        }
        Ok(())
    }

    /// Chromium's own format.
    fn node(&mut self, n: &Value, depth: usize, out: &mut Vec<Value>) {
        let name = n["name"].as_str().unwrap_or_default();
        if let Some(all) = n["children"].as_array() {
            let mut children = vec![];
            for c in all {
                self.node(c, depth + 1, if depth < MAX_DEPTH { &mut children } else { out });
            }
            if depth < MAX_DEPTH {
                out.push(json!({ "name": short(name), "children": children }));
            }
        } else if let Some(url) = n["url"].as_str() {
            out.extend(self.bookmark(name, url));
        }
    }

    /// Only web pages: a script or a file that opens on a tap is a risk, and
    /// neither would work here.
    fn bookmark(&mut self, name: &str, url: &str) -> Option<Value> {
        if !is_web(url) {
            self.skipped += 1;
            return None;
        }
        Some(json!({ "name": if name.trim().is_empty() { url } else { short(name.trim()) }, "url": url }))
    }

    /// The bookmarks page: `<DL>` holds `<DT><H3>folder</H3><DL>…</DL>` and
    /// `<DT><A HREF="…">name</A>`. It's not quite HTML, and nobody closes DT.
    fn page(&mut self, html: &str) {
        let mut open: Vec<(String, Vec<Value>)> = vec![(String::new(), vec![])];
        let (mut folder, mut extra, mut rest) = (String::new(), 0, html);
        while let Some(i) = rest.find('<') {
            let tag = tag_at(&rest[i..]);
            rest = &rest[i + tag.len()..];
            let name = tag.trim_start_matches('<').split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or_default().to_ascii_lowercase();
            match name.as_str() {
                "h3" => folder = text_until(&mut rest, "</h3"),
                "a" => {
                    let url = attribute(tag, "href").unwrap_or_default();
                    let title = text_until(&mut rest, "</a");
                    if let Some(b) = self.bookmark(&title, url.trim()) {
                        open.last_mut().unwrap().1.push(b);
                    }
                }
                "dl" if open.len() > MAX_DEPTH => extra += 1,
                "dl" => open.push((std::mem::take(&mut folder), vec![])),
                "/dl" if extra > 0 => extra -= 1,
                "/dl" if open.len() > 1 => close(&mut open),
                _ => {}
            }
        }
        while open.len() > 1 {
            close(&mut open);
        }
        self.bookmarks.append(&mut open.pop().unwrap().1);
    }
}

fn close(open: &mut Vec<(String, Vec<Value>)>) {
    let (name, mut children) = open.pop().unwrap();
    let above = &mut open.last_mut().unwrap().1;
    // The outermost list isn't a folder.
    if name.is_empty() {
        above.append(&mut children);
    } else if !children.is_empty() {
        above.push(json!({ "name": name, "children": children }));
    }
}

fn is_web(url: &str) -> bool {
    url.len() < 20_000 && (starts_with(url, "http://") || starts_with(url, "https://"))
}

/// `lower` is in lower case.
fn starts_with(s: &str, lower: &str) -> bool {
    s.get(..lower.len()).is_some_and(|p| p.eq_ignore_ascii_case(lower))
}

/// The tag at the start of `s`, up to its `>`; one inside quotes isn't it.
fn tag_at(s: &str) -> &str {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            (None, '>') => return &s[..=i],
            _ => {}
        }
    }
    s
}

fn short(s: &str) -> &str {
    &s[..s.floor_char_boundary(MAX_NAME)]
}

/// The name of a bookmark or folder, up to the tag that ends it. If that's
/// nowhere near, only as far as the next tag, so a file full of names that
/// never end is still read once.
fn text_until(rest: &mut &str, end: &str) -> String {
    let near = short(rest);
    let next = near.match_indices('<').map(|(i, _)| &near[i..]).find(|t| ["</a", "</h3", "</dl", "<a", "<h3", "<dl", "<dt"].iter().any(|n| starts_with(t, n)));
    let close = next.filter(|t| starts_with(t, end)).map(|t| near.len() - t.len());
    let text = &rest[..close.or_else(|| rest.find('<')).unwrap_or(rest.len())];
    *rest = &rest[text.len()..];
    decode(short(text))
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(i) = rest.find('=') {
        let key = rest[..i].trim_end().rsplit(|c: char| c.is_whitespace() || c == '"' || c == '\'').next().unwrap_or_default();
        let value = rest[i + 1..].trim_start();
        let (value, after) = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split_once(q).unwrap_or((&value[1..], "")),
            _ => value.split_at(value.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(value.len())),
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(decode(value));
        }
        rest = after;
    }
    None
}

fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let c = rest.bytes().take(11).position(|b| b == b';').and_then(|n| {
            let c = match &rest[1..n] {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                e => match e.strip_prefix('#').map(|d| d.strip_prefix(['x', 'X']).map_or_else(|| d.parse(), |h| u32::from_str_radix(h, 16))) {
                    Some(Ok(n)) => char::from_u32(n),
                    _ => None,
                },
            };
            c.map(|c| (c, n + 1))
        });
        let (c, used) = c.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[used..];
    }
    out.push_str(rest);
    out
}

/// The files in a zip that can be bookmarks or history. Their names are in the
/// phone's language, so it's what's in them that counts.
fn unzip(zip: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let bad = || "This export is damaged.".to_string();
    let n16 = |at: usize| zip.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let n32 = |at: usize| zip.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    // The list of files is at the end, before a comment of at most 64 KB.
    let from = zip.len().saturating_sub(22 + 65_535);
    let end = zip[from..].windows(4).rposition(|w| w == b"PK\x05\x06").ok_or_else(bad)? + from;
    let (count, mut at) = (n16(end + 10).ok_or_else(bad)?, n32(end + 16).ok_or_else(bad)?);
    let (mut files, mut left, mut unread) = (vec![], MAX_UNPACKED, zip.len());
    for _ in 0..count {
        if zip.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err(bad());
        }
        let field = |o: usize, long: bool| if long { n32(at + o) } else { n16(at + o) }.ok_or_else(bad);
        let (flags, method, packed, name, start) = (field(8, false)?, field(10, false)?, field(20, true)?, field(28, false)?, field(42, true)?);
        let next = at + 46 + name + field(30, false)? + field(32, false)?;
        let name = String::from_utf8_lossy(zip.get(at + 46..at + 46 + name).ok_or_else(bad)?).to_lowercase();
        at = next;
        let json = name.ends_with(".json");
        if flags & 1 != 0 || !(json || name.ends_with(".html")) || name.contains("__macosx") || name.contains("paymentcards") {
            continue;
        }
        let data = start + 30 + n16(start + 26).ok_or_else(bad)? + n16(start + 28).ok_or_else(bad)?;
        let Some(raw) = zip.get(data..data.saturating_add(packed)) else { return Err(bad()) };
        // Files don't overlap, so together they're no bigger than the zip. One
        // that says otherwise wants the same bytes read over and over.
        unread = unread.checked_sub(packed).ok_or_else(bad)?;
        // The start of a file says what kind it is.
        if json && !is_history(&unpack(raw, method, 1024, true).unwrap_or_default()) {
            continue;
        }
        let Some(f) = unpack(raw, method, left, false) else { return Err("This export is damaged, or too big.".into()) };
        left -= f.len();
        files.push(f);
    }
    Ok(files)
}

fn is_history(start: &[u8]) -> bool {
    let plain: String = String::from_utf8_lossy(start).chars().filter(|c| !c.is_whitespace()).collect();
    plain.contains(r#""data_type":"history""#) || plain.starts_with(r#"{"history":["#)
}

/// `part`: the first `limit` bytes will do. Otherwise it's all or nothing.
fn unpack(raw: &[u8], method: usize, limit: usize, part: bool) -> Option<Vec<u8>> {
    match method {
        0 if raw.len() <= limit => Some(raw.to_vec()),
        0 if part => Some(raw[..limit].to_vec()),
        8 => match miniz_oxide::inflate::decompress_to_vec_with_limit(raw, limit) {
            Ok(v) => Some(v),
            Err(e) if part => Some(e.output),
            Err(_) => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<HTML><META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8"><Title>Bookmarks</Title><H1>Bookmarks</H1>
<DT><H3 FOLDED>Favorites</H3>
<DL><p>
    <DT><A HREF="https://a.test/?x=1&amp;y=2" ADD_DATE="1">Caf&#233; &amp; &lt;bar></A>
    <DT><H3>Empty</H3><DL><p></DL><p>
    <DT><H3>Deep "one"</H3><DL><p>
        <DT><a add_date=2 href='HTTP://b.test/a>b'>b</a>
        <DT><A HREF="javascript:alert(1)">Script</A>
    </DL><p>
</DL><p>
<DT><A HREF="https://c.test/"></A>
</HTML>"#;

    fn from(bytes: &[u8]) -> Result<Value, String> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let f = std::env::temp_dir().join(format!("morph-import-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&f, bytes).unwrap();
        let r = read(&f);
        std::fs::remove_file(&f).unwrap();
        r
    }

    /// Files as (name, contents, packed).
    fn zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let (mut out, mut list) = (vec![], vec![]);
        let n2 = |n: usize| (n as u16).to_le_bytes();
        let n4 = |n: usize| (n as u32).to_le_bytes();
        for (name, body, pack) in files {
            let data = if *pack { miniz_oxide::deflate::compress_to_vec(body, 6) } else { body.to_vec() };
            let at = out.len();
            let both = [&n2(if *pack { 8 } else { 0 })[..], &[0; 8], &n4(data.len()), &n4(body.len()), &n2(name.len()), &n2(0)].concat();
            out.extend([b"PK\x03\x04\x14\0\0\0", &both[..], name.as_bytes(), &data].concat());
            list.extend([b"PK\x01\x02\x14\0\x14\0\0\0", &both[..], &[0; 10], &n4(at), name.as_bytes()].concat());
        }
        let at = out.len();
        out.extend(&list);
        out.extend([b"PK\x05\x06\0\0\0\0", &n2(files.len())[..], &n2(files.len()), &n4(list.len()), &n4(at), &n2(0)].concat());
        out
    }

    fn history(kind: &str) -> String {
        json!({ "metadata": { "browser_name": "Safari", "data_type": kind }, "history": [
            { "url": "https://a.test/", "title": "A", "time_usec": 1_700_000_000_500_000u64, "visits_count": 3 },
            { "url": "https://hop.test/", "time_usec": 1, "visits_count": 1, "destination_url": "https://a.test/", "destination_time_usec": 2 },
            { "url": "https://down.test/", "time_usec": 1, "visits_count": 1, "latest_visit_was_load_failure": true },
            { "url": "file:///etc/passwd", "time_usec": 1, "visits_count": 1 },
        ] }).to_string()
    }

    #[test]
    fn the_bookmarks_page() {
        let got = from(PAGE.as_bytes()).unwrap();
        assert_eq!(got["skipped"], 1);
        assert_eq!(
            got["bookmarks"],
            json!([
                { "name": "Favorites", "children": [
                    { "name": "Café & <bar>", "url": "https://a.test/?x=1&y=2" },
                    { "name": "Deep \"one\"", "children": [{ "name": "b", "url": "HTTP://b.test/a>b" }] },
                ] },
                { "name": "https://c.test/", "url": "https://c.test/" },
            ])
        );
    }

    #[test]
    fn chromiums_own_file() {
        let v = json!({ "roots": { "bookmark_bar": { "name": "Bar", "children": [{ "name": "A", "url": "https://a.test/", "type": "url" }, { "name": "S", "url": "javascript:1" }] }, "other": { "name": "Other", "children": [] } } });
        let got = from(v.to_string().as_bytes()).unwrap();
        assert_eq!(got["bookmarks"], json!([{ "name": "Bar", "children": [{ "name": "A", "url": "https://a.test/" }] }]));
        assert_eq!(got["skipped"], 1);
    }

    #[test]
    fn safaris_export_without_its_secrets() {
        let cards = r#"{"metadata":{"data_type":"payment_cards"},"payment_cards":[{"card_number":"4111"}],"history":[{"url":"https://4111.test/"}]}"#;
        let h = history("history");
        let z = zip(&[
            ("Lesezeichen.html", PAGE.as_bytes(), true),
            ("Verlauf - Arbeit.json", h.as_bytes(), true),
            ("Zahlungskarten.json", cards.as_bytes(), true),
            ("PaymentCards.json", cards.as_bytes(), false),
            ("Passwörter.csv", b"https://a.test,me,hunter2", false),
        ]);
        let got = from(&z).unwrap();
        assert_eq!(got["history"], json!([{ "url": "https://a.test/", "title": "A", "last": 1_700_000_000.5, "count": 3 }]));
        assert_eq!(got["bookmarks"].as_array().unwrap().len(), 2);
        assert!(!got.to_string().contains("4111") && !got.to_string().contains("hunter2"));
    }

    #[test]
    fn what_it_cannot_read_gets_a_reason() {
        for b in [&b""[..], b"hello", b"{}", b"[1]", b"<html><a href='https://a.test'>x</a>", b"PK\x03\x04", b"url,username,password\n", &zip(&[("a.csv", b"x", false)])] {
            assert!(from(b).is_err(), "{b:?}");
        }
        // A small zip that unpacks to more than there's room for.
        let bomb = zip(&[("b.html", &vec![b' '; MAX_UNPACKED + 1], true)]);
        assert!(from(&bomb).unwrap_err().contains("too big"));
    }

    #[test]
    fn folders_can_be_very_deep() {
        let n = 50_000;
        let page = format!("<!DOCTYPE NETSCAPE-Bookmark-file-1>{}<A HREF=https://a.test/>x</A>{}<A HREF=https://b.test/>y</A>", "<DT><H3>f</H3><DL>".repeat(n), "</DL>".repeat(n));
        let got = from(page.as_bytes()).unwrap();
        let s = got.to_string();
        assert!(s.contains("a.test") && s.contains("b.test"));
        assert!(serde_json::from_str::<Value>(&s).is_ok());
    }

    #[test]
    fn too_deep_in_chromiums_file_moves_up() {
        let mut v = json!({ "name": "A", "url": "https://a.test/" });
        for _ in 0..60 {
            v = json!({ "name": "f", "children": [v, { "name": "S", "url": "javascript:1" }] });
        }
        let got = from(json!({ "roots": { "other": v } }).to_string().as_bytes()).unwrap();
        assert_eq!(got["skipped"], 60);
        assert_eq!(got.to_string().matches("https://a.test/").count(), 1);
        assert_eq!(got.to_string().matches("children").count(), MAX_DEPTH);
    }

    /// Files made to waste time: each takes seconds at most, not hours.
    #[test]
    fn floods_end_soon() {
        for flood in ["<a>", "<h3>", "<a href=http://a.test/>", "&", "<a href='", "<a =", "<b", "<dl>", "<a>&&&&&&&&&&&&&&&&"] {
            let times = (3_000_000 / flood.len()).min((MAX_ITEMS - 1) / flood.matches('<').count().max(1));
            let page = format!("<!DOCTYPE NETSCAPE-Bookmark-file-1>{}", flood.repeat(times));
            let began = std::time::Instant::now();
            assert_ne!(from(page.as_bytes()).err().as_deref(), Some(TOO_BIG));
            let took = began.elapsed();
            println!("{flood}: {took:?}");
            assert!(took.as_secs() < 10, "{flood}: {took:?}");
        }
    }

    #[test]
    fn a_zip_with_the_same_file_many_times() {
        let z = zip(&[("a.html", PAGE.as_bytes(), true)]);
        let end = z.len() - 22;
        let list = u32::from_le_bytes(z[end + 16..end + 20].try_into().unwrap()) as usize;
        let mut b = [&z[..list], &z[list..end].repeat(1000), &z[end..]].concat();
        let end = b.len() - 22;
        b[end + 8..end + 12].copy_from_slice(&[0xe8, 3, 0xe8, 3]);
        assert_eq!(from(&b).unwrap_err(), "This export is damaged.");
    }

    /// Little in the file, a lot in memory.
    #[test]
    fn too_many_tiny_things() {
        for (start, one) in [("<!DOCTYPE NETSCAPE-Bookmark-file-1>", "<a>"), ("{\"history\":[", "{},"), ("{\"history\":[", "1,"), ("", "[")] {
            assert_eq!(from(format!("{start}{}", one.repeat(6_000_000)).as_bytes()).unwrap_err(), TOO_BIG);
        }
    }

    #[test]
    fn a_count_too_big_to_be_true() {
        let h = history("history").replace("\"visits_count\":3", "\"visits_count\":9223372036854775807");
        assert_eq!(from(h.as_bytes()).unwrap()["history"][0]["count"], 1_000_000);
    }

    /// Any damage at all: an answer or a reason, never a panic.
    #[test]
    fn damaged_files_never_panic() {
        let h = history("history");
        let z = zip(&[("a.html", PAGE.as_bytes(), true), ("b.json", h.as_bytes(), true), ("c.json", h.as_bytes(), false)]);
        let mut seed = 7u64;
        let mut below = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for n in 0..30_000 {
            let mut b = if n % 3 == 0 { PAGE.as_bytes().to_vec() } else { z.clone() };
            for _ in 0..1 + below(4) {
                let i = below(b.len());
                match below(4) {
                    0 => b.truncate(i.max(1)),
                    1 => b[i] = [0, 255, b'<', b'>', b'"', b'&', b';', 0x80][below(8)],
                    2 => b[i] ^= 1 << below(8),
                    _ => {
                        b.remove(i);
                    }
                }
                if b.is_empty() {
                    b.push(b'<');
                }
            }
            let mut found = Found::default();
            if n % 3 == 0 {
                let _ = found.add(&b);
            } else {
                for f in unzip(&b).unwrap_or_default() {
                    let _ = found.add(&f);
                }
            }
        }
    }
}
