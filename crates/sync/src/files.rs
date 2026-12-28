//! Morphs stay the plain files they are (`<profile>/lenses/<site>.json`).
//! Before exchanging changes, `absorb` picks up what the person did to them;
//! afterwards `write` puts the result back.

use crate::{Item, Store, guarded};
use anyhow::{Context, Result, bail};
use morph_lens::Kept;
use std::collections::BTreeMap;
use std::path::Path;

fn on_disk(profile: &Path, expected: bool) -> Result<(BTreeMap<String, Kept>, Vec<String>)> {
    // A folder that can't be read must not look like one the person emptied.
    match std::fs::read_dir(profile.join("lenses")) {
        Err(e) if expected || e.kind() != std::io::ErrorKind::NotFound => return Err(e).context("the morphs can't be read"),
        _ => {}
    }
    let (kept, wrong) = Kept::load_all(profile);
    Ok((kept.into_iter().map(|k| (k.site.clone(), k)).collect(), wrong))
}

/// Not there, for certain.
fn missing(profile: &Path, site: &str) -> bool {
    matches!(Kept::file(profile, site).try_exists(), Ok(false))
}

/// What `write` did. One morph that fails doesn't stop the others.
#[derive(Debug, Default, PartialEq)]
pub struct Wrote {
    pub sites: Vec<String>,
    pub failed: Vec<String>,
}

impl Store {
    /// Returns what couldn't be read or taken in. Those files are left alone.
    pub fn absorb(&mut self, profile: &Path, now: u64) -> Result<Vec<String>> {
        let (disk, mut wrong) = on_disk(profile, !self.files.is_empty())?;
        for (site, file) in &disk {
            if self.files.get(site) == Some(file) {
                continue;
            }
            match self.keep_file(file, now) {
                Ok(()) => {
                    self.files.insert(site.clone(), file.clone());
                }
                Err(e) => wrong.push(format!("{site}: {e:#}")),
            }
        }
        let removed: Vec<_> = self.files.keys().filter(|s| !disk.contains_key(*s) && missing(profile, s)).cloned().collect();
        for site in removed {
            match self.forget(&site, now) {
                Ok(()) => {
                    self.files.remove(&site);
                    self.saw_all(&site);
                }
                Err(e) => wrong.push(format!("{site}: {e:#}")),
            }
        }
        Ok(wrong)
    }

    /// The file, or its absence, has everything in it that's here.
    fn saw_all(&mut self, site: &str) {
        if let Some(doc) = self.docs.get_mut(&Item::morph(site)) {
            self.seen.insert(site.to_owned(), doc.get_heads());
        }
    }

    pub fn write(&mut self, profile: &Path) -> Result<Wrote> {
        let read = |site: &str| std::fs::read(Kept::file(profile, site)).ok();
        let sites: Vec<_> = self.morphs().map(|s| (s.to_owned(), read(s))).collect();
        let (disk, _) = on_disk(profile, !self.files.is_empty())?;
        let mut wrote = Wrote::default();
        for (site, bytes) in sites {
            let was = self.files.get(&site);
            // Edited since `absorb`, or unreadable: that's the person's. The
            // next `absorb` looks at it.
            if disk.get(&site) != was || (was.is_none() && !missing(profile, &site)) || read(&site) != bytes {
                continue;
            }
            match self.write_one(profile, &site) {
                Ok(true) => wrote.sites.push(site),
                Ok(false) => {}
                Err(e) => wrote.failed.push(format!("{site}: {e:#}")),
            }
        }
        Ok(wrote)
    }

    fn write_one(&mut self, profile: &Path, site: &str) -> Result<bool> {
        let (now, has) = guarded(|| self.merged(site))?.map(|(m, has)| (m.kept, has)).unzip();
        let wrote = now.as_ref() != self.files.get(site);
        match now {
            _ if !wrote => {}
            Some(k) => {
                k.save(profile)?;
                self.files.insert(site.to_owned(), k);
            }
            None => {
                if !Kept::forget(profile, site) && !missing(profile, site) {
                    bail!("its file couldn't be set aside");
                }
                self.files.remove(site);
            }
        }
        match has {
            Some(has) => _ = self.seen.insert(site.to_owned(), has),
            None => self.saw_all(site),
        }
        Ok(wrote)
    }
}
