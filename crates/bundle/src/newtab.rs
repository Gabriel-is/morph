//! New tabs open Morph's own page, a placeholder until "to be you" can be it.
//!
//! Chromium's new-tab page is Google's: its logo, its search box, its
//! requests. The bundler puts Morph's in its place in Morph's copy of
//! Chromium's built-in pages, before signing. The address stays Chromium's, so
//! a new tab still starts with an empty address bar, ready for typing. The
//! page has no code and asks for nothing.

use crate::pak::Pak;
use std::io::{Read, Write};
use std::path::Path;

const PAGE: &str = include_str!("newtab.html");
/// What only the page itself has in it: the one with Google's search, and the
/// one for any other search engine.
const THEIRS: [&str; 2] = ["<ntp-app></ntp-app>", "<cr-most-visited></cr-most-visited>"];

fn unzipped(data: &[u8]) -> Option<String> {
    if !data.starts_with(&[0x1f, 0x8b]) {
        return None;
    }
    let mut text = String::new();
    flate2::read::GzDecoder::new(data).read_to_string(&mut text).ok()?;
    Some(text)
}

fn zipped(text: &str) -> std::io::Result<Vec<u8>> {
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(text.as_bytes())?;
    z.finish()
}

/// Anything but one of each means Chromium changed, and a person has to look:
/// a miss would quietly bring Google's page back.
fn replace(pak: &mut Pak) -> anyhow::Result<()> {
    let mut at = [const { Vec::new() }; THEIRS.len()];
    for (i, (_, data)) in pak.texts.iter().enumerate() {
        let Some(html) = unzipped(data) else { continue };
        for (found, mark) in at.iter_mut().zip(THEIRS) {
            if html.starts_with("<!doctype html>") && html.contains(mark) {
                found.push(i);
            }
        }
    }
    for (found, mark) in at.iter().zip(THEIRS) {
        let [i] = found[..] else {
            anyhow::bail!("{} built-in pages have {mark}, not one; see crates/bundle/src/newtab.rs", found.len());
        };
        pak.texts[i].1 = zipped(PAGE)?;
    }
    Ok(())
}

pub fn ours(resources: &Path) -> anyhow::Result<()> {
    let path = resources.join("resources.pak");
    let mut pak = Pak::open(&path)?;
    replace(&mut pak)?;
    std::fs::write(&path, pak.write())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pak::tests::pak;

    #[test]
    fn puts_ours_in_place_of_both_or_says_why_not() {
        let mut p = pak(&[(1, ""), (2, "plain"), (3, "")]);
        assert!(replace(&mut p).is_err());
        for (i, mark) in [(0, THEIRS[0]), (2, THEIRS[1])] {
            p.texts[i].1 = zipped(&format!("<!doctype html>{mark}")).unwrap();
        }
        replace(&mut p).unwrap();
        assert_eq!(unzipped(&p.texts[0].1).unwrap(), PAGE);
        assert_eq!(p.texts[1].1, b"plain");
        assert_eq!(unzipped(&p.texts[2].1).unwrap(), PAGE);
    }

    #[test]
    fn asks_for_nothing() {
        for no in ["<script", "src=", "href=", "url(", "@import"] {
            assert!(!PAGE.contains(no), "{no}");
        }
    }
}
