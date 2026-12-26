//! Built-in pages and menus say Morph, not Chromium.
//!
//! Chromium keeps every text it shows in one `locale.pak` per language, and
//! CEF has no setting for the name. So the bundler changes it in Morph's copy,
//! before signing. Chromium still gets its credit: its copyright line and the
//! "made possible by" line on the About page keep its name, as do the credits
//! and terms pages, which aren't in these files. Only what's shown changes,
//! not what sites are told.

use std::collections::BTreeSet;
use std::path::Path;

const THEIRS: &str = "Chromium";
const OURS: &str = "Morph";
const HEADER: usize = 12;
const ENTRY: usize = 6;
const ALIAS: usize = 4;

/// A pak, version 5: header, (id, offset) entries with one more to mark the
/// end, aliases (id, index of an entry), then the texts.
struct Pak {
    header: [u8; HEADER],
    texts: Vec<(u16, Vec<u8>)>,
    /// What the last entry says for an id.
    end: u16,
    aliases: Vec<u8>,
}

impl Pak {
    fn read(d: &[u8]) -> Option<Self> {
        let u16_at = |at: usize| Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?));
        let header: [u8; HEADER] = d.get(..HEADER)?.try_into().ok()?;
        // Version 5, texts in UTF-8.
        if header[..5] != [5, 0, 0, 0, 1] {
            return None;
        }
        let (count, aliases) = (u16_at(8)? as usize, u16_at(10)? as usize);
        let entry = |i: usize| {
            let at = HEADER + i * ENTRY;
            Some((u16_at(at)?, u32::from_le_bytes(d.get(at + 2..at + 6)?.try_into().ok()?) as usize))
        };
        let table = HEADER + (count + 1) * ENTRY;
        let texts = (0..count)
            .map(|i| {
                let ((id, from), (_, to)) = (entry(i)?, entry(i + 1)?);
                Some((id, d.get(from..to)?.to_vec()))
            })
            .collect::<Option<_>>()?;
        let pak = Pak { header, texts, end: entry(count)?.0, aliases: d.get(table..table + aliases * ALIAS)?.to_vec() };
        // Nothing in it that we would lose.
        (pak.write() == d).then_some(pak)
    }

    fn write(&self) -> Vec<u8> {
        let mut at = HEADER + (self.texts.len() + 1) * ENTRY + self.aliases.len();
        let mut out = self.header.to_vec();
        for (id, text) in &self.texts {
            out.extend(id.to_le_bytes());
            out.extend((at as u32).to_le_bytes());
            at += text.len();
        }
        out.extend(self.end.to_le_bytes());
        out.extend((at as u32).to_le_bytes());
        out.extend(&self.aliases);
        self.texts.iter().for_each(|(_, text)| out.extend(text));
        out
    }
}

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
    let read = |path: &Path| {
        Pak::read(&std::fs::read(path)?).ok_or_else(|| anyhow::anyhow!("{} isn't laid out as expected; see crates/bundle/src/names.rs", path.display()))
    };
    let credits = credits(&read(&resources.join("en.lproj/locale.pak"))?);
    anyhow::ensure!(!credits.is_empty(), "no credit to Chromium in its own texts; see crates/bundle/src/names.rs");
    for entry in std::fs::read_dir(resources)? {
        let path = entry?.path().join("locale.pak");
        if !path.is_file() {
            continue;
        }
        let mut pak = read(&path)?;
        if rename(&mut pak, &credits) > 0 {
            std::fs::write(&path, pak.write())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pak(texts: &[(u16, &str)]) -> Pak {
        Pak {
            header: [5, 0, 0, 0, 1, 0, 0, 0, texts.len() as u8, 0, 1, 0],
            texts: texts.iter().map(|(id, t)| (*id, t.as_bytes().to_vec())).collect(),
            end: 0,
            aliases: vec![9, 0, 0, 0],
        }
    }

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

    #[test]
    fn refuses_what_it_does_not_know() {
        let good = pak(&[(1, "a")]).write();
        assert!(Pak::read(&good).is_some());
        assert!(Pak::read(&good[..good.len() - 1]).is_none());
        assert!(Pak::read(&[&[4], &good[1..]].concat()).is_none());
        assert!(Pak::read(b"").is_none());
    }
}
