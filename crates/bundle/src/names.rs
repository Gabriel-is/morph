//! Built-in pages and menus say Morph, not Chromium.
//!
//! Chromium keeps every text it shows in one `locale.pak` per language, and
//! CEF has no setting for the name. So the bundler changes it in Morph's copy,
//! before signing. Chromium still gets its credit: its copyright line and the
//! "made possible by" line on the About page keep its name, as do the credits
//! and terms pages, which aren't in these files. Only what's shown changes,
//! not what sites are told.

use crate::pak::Pak;
use std::collections::BTreeSet;
use std::path::Path;

const THEIRS: &str = "Chromium";
const OURS: &str = "Morph";

/// The texts, by id, that name Chromium's authors or link to Chromium. Ids are
/// the same in every language, the words aren't.
fn credits(english: &Pak) -> BTreeSet<u16> {
    let credit = |text: &[u8]| std::str::from_utf8(text).is_ok_and(|t| t.contains("Chromium Authors") || t.contains(">Chromium</a>"));
    english.texts.iter().filter(|(_, text)| credit(text)).map(|(id, _)| *id).collect()
}

fn renamed(text: &str) -> String {
    text.replace(THEIRS, OURS)
}

/// "Morph is made possible by the Chromium open source project ...": only the
/// product's name changes, never the link's.
fn rename(pak: &mut Pak, credits: &BTreeSet<u16>) -> usize {
    let mut changed = 0;
    for (id, text) in &mut pak.texts {
        let Ok(old) = std::str::from_utf8(text) else { continue };
        let new = if !credits.contains(id) {
            renamed(old)
        } else if let Some((before, after)) = old.split_once(">Chromium</a>") {
            format!("{}>Chromium</a>{}", renamed(before), renamed(after))
        } else {
            continue;
        };
        if new != old {
            *text = new.into_bytes();
            changed += 1;
        }
    }
    changed
}

pub fn say_morph(resources: &Path) -> anyhow::Result<()> {
    let credits = credits(&Pak::open(&resources.join("en.lproj/locale.pak"))?);
    anyhow::ensure!(!credits.is_empty(), "no credit to Chromium in its own texts; see crates/bundle/src/names.rs");
    for entry in std::fs::read_dir(resources)? {
        let path = entry?.path().join("locale.pak");
        if !path.is_file() {
            continue;
        }
        let mut pak = Pak::open(&path)?;
        if rename(&mut pak, &credits) > 0 {
            std::fs::write(&path, pak.write())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pak::tests::pak;

    #[test]
    fn says_morph_but_credits_chromium() {
        let about = "Chromium is made possible by the <a href=\"$1\">Chromium</a> open source project.";
        let mut p = pak(&[(1, "About Chromium"), (2, "Copyright The Chromium Authors"), (3, about), (4, "Chrome Web Store")]);
        assert_eq!(rename(&mut p, &credits(&pak(&[(2, "The Chromium Authors"), (3, about)]))), 2);
        let back = Pak::read(&p.write()).unwrap();
        let texts: Vec<_> = back.texts.iter().map(|(_, t)| std::str::from_utf8(t).unwrap()).collect();
        assert_eq!(
            texts,
            ["About Morph", "Copyright The Chromium Authors", "Morph is made possible by the <a href=\"$1\">Chromium</a> open source project.", "Chrome Web Store"]
        );
        assert_eq!(back.aliases, [9, 0, 0, 0]);
    }
}
