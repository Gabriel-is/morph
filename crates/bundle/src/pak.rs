//! Chromium's `.pak` files, which hold its texts and built-in pages. Read whole,
//! changed and written again by names.rs and newtab.rs.

use std::path::Path;

const HEADER: usize = 12;
const ENTRY: usize = 6;
const ALIAS: usize = 4;

/// A pak, version 5: header, (id, offset) entries with one more to mark the
/// end, aliases (id, index of an entry), then the texts.
pub struct Pak {
    header: [u8; HEADER],
    pub texts: Vec<(u16, Vec<u8>)>,
    /// What the last entry says for an id.
    end: u16,
    aliases: Vec<u8>,
}

impl Pak {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::read(&std::fs::read(path)?).ok_or_else(|| anyhow::anyhow!("{} isn't laid out as expected; see crates/bundle/src/pak.rs", path.display()))
    }

    pub fn read(d: &[u8]) -> Option<Self> {
        let u16_at = |at: usize| Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?));
        let header: [u8; HEADER] = d.get(..HEADER)?.try_into().ok()?;
        // Version 5, texts in UTF-8 or as they are.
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

    pub fn write(&self) -> Vec<u8> {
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

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn pak(texts: &[(u16, &str)]) -> Pak {
        Pak {
            header: [5, 0, 0, 0, 1, 0, 0, 0, texts.len() as u8, 0, 1, 0],
            texts: texts.iter().map(|(id, t)| (*id, t.as_bytes().to_vec())).collect(),
            end: 0,
            aliases: vec![9, 0, 0, 0],
        }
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
