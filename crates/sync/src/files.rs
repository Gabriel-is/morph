//! Morphs stay the plain files they are (`<profile>/lenses/<site>.json`).
//! Before exchanging changes, `absorb` picks up what the person did to them;
//! afterwards `write` puts the result back.

use crate::{Store, common};
use anyhow::{Context, Result, bail};
use morph_lens::Kept;
use serde_json::{Value, json};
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
            match self.absorb_one(site, file, now) {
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
                }
                Err(e) => wrong.push(format!("{site}: {e:#}")),
            }
        }
        Ok(wrong)
    }

    fn absorb_one(&mut self, site: &str, file: &Kept, now: u64) -> Result<()> {
        // What another device sent since isn't in the file, and that doesn't
        // mean the person removed it.
        let base = self.files.get(site).map(|k| k.calls.clone()).unwrap_or_default();
        let calls = match self.morph(site) {
            Ok(here) => {
                let here = here.map(|m| m.kept.calls).unwrap_or_default();
                if here == base { file.calls.clone() } else { redo(&base, &file.calls, &here) }
            }
            // What's here can't be used, and this can.
            Err(_) => file.calls.clone(),
        };
        // Too many together: the person's own version is what they see.
        self.keep(&Kept::new(site, &json!(calls)).unwrap_or_else(|_| file.clone()), now)
    }

    pub fn write(&mut self, profile: &Path) -> Result<Wrote> {
        let (disk, _) = on_disk(profile, !self.files.is_empty())?;
        let mut wrote = Wrote::default();
        for site in self.morphs().map(str::to_owned).collect::<Vec<_>>() {
            let was = self.files.get(&site);
            // Edited since `absorb`, or unreadable: that's the person's. The
            // next `absorb` looks at it.
            if disk.get(&site) != was || (was.is_none() && !missing(profile, &site)) {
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
        match self.morph(site)?.map(|m| m.kept) {
            now if now.as_ref() == self.files.get(site) => return Ok(false),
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
        Ok(true)
    }
}

/// The person turned `base` into `file`; do the same to `here`.
fn redo(base: &[Value], file: &[Value], here: &[Value]) -> Vec<Value> {
    let kept = common(base, file);
    let there = common(base, here);
    let in_here = |b: usize| there.iter().find(|t| t.0 == b).map(|t| t.1);
    let removed: Vec<usize> = (0..base.len()).filter(|b| !kept.iter().any(|k| k.0 == *b)).filter_map(in_here).collect();
    // Calls another device added. One the person added too is one call.
    let mut theirs: Vec<&Value> = here.iter().enumerate().filter(|(h, _)| !there.iter().any(|t| t.1 == *h)).map(|(_, c)| c).collect();
    // What the person added, after the call it follows; 0 is the start.
    let mut added: Vec<Vec<&Value>> = vec![vec![]; here.len() + 1];
    let mut after = 0;
    for (j, call) in file.iter().enumerate() {
        if let Some(k) = kept.iter().find(|k| k.1 == j) {
            after = in_here(k.0).map_or(after, |h| h + 1);
        } else if let Some(t) = theirs.iter().position(|c| *c == call) {
            theirs.remove(t);
        } else {
            added[after].push(call);
        }
    }
    let mut out: Vec<Value> = added[0].iter().copied().cloned().collect();
    for (h, call) in here.iter().enumerate() {
        if !removed.contains(&h) {
            out.push(call.clone());
        }
        out.extend(added[h + 1].iter().copied().cloned());
    }
    out
}
