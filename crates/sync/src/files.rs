//! Morphs stay the plain files they are (`<profile>/lenses/<site>.json`).
//! Before exchanging changes, `absorb` picks up what the person did to them;
//! afterwards `write` puts the result back.

use crate::{Store, common};
use anyhow::Result;
use morph_lens::Kept;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

fn on_disk(profile: &Path) -> (BTreeMap<String, Kept>, Vec<String>) {
    let (kept, wrong) = Kept::load_all(profile);
    (kept.into_iter().map(|k| (k.site.clone(), k)).collect(), wrong)
}

impl Store {
    /// Returns the files that couldn't be read. They're left alone.
    pub fn absorb(&mut self, profile: &Path, now: u64) -> Result<Vec<String>> {
        let (disk, wrong) = on_disk(profile);
        for (site, file) in &disk {
            let was = self.files.get(site);
            if was == Some(file) {
                continue;
            }
            // What another device sent since isn't in the file, and that
            // doesn't mean the person removed it.
            let here = self.morph(site)?.map(|m| m.kept.calls).unwrap_or_default();
            let base = was.map(|k| k.calls.clone()).unwrap_or_default();
            let calls = if here == base { file.calls.clone() } else { redo(&base, &file.calls, here) };
            // Too many together: the person's own version is what they see.
            let kept = Kept::new(site, &json!(calls)).unwrap_or_else(|_| file.clone());
            self.keep(&kept, now)?;
            self.files.insert(site.clone(), file.clone());
        }
        let removed: Vec<_> = self.files.keys().filter(|s| !disk.contains_key(*s) && !Kept::file(profile, s).exists()).cloned().collect();
        for site in removed {
            self.forget(&site, now)?;
            self.files.remove(&site);
        }
        Ok(wrong)
    }

    /// Returns the sites whose morph changed.
    pub fn write(&mut self, profile: &Path) -> Result<Vec<String>> {
        let (disk, _) = on_disk(profile);
        let mut changed = vec![];
        for site in self.morphs().map(str::to_owned).collect::<Vec<_>>() {
            let was = self.files.get(&site);
            // Edited since `absorb`, or unreadable: that's the person's. The
            // next `absorb` looks at it.
            if disk.get(&site) != was || (was.is_none() && Kept::file(profile, &site).exists()) {
                continue;
            }
            match self.morph(&site)?.map(|m| m.kept) {
                now if now.as_ref() == was => continue,
                Some(k) => {
                    k.save(profile)?;
                    self.files.insert(site.clone(), k);
                }
                None => {
                    Kept::forget(profile, &site);
                    self.files.remove(&site);
                }
            }
            changed.push(site);
        }
        Ok(changed)
    }
}

/// The person turned `base` into `file`; do the same to `here`.
fn redo(base: &[Value], file: &[Value], mut here: Vec<Value>) -> Vec<Value> {
    let same = common(base, file);
    for (i, call) in base.iter().enumerate() {
        if !same.iter().any(|s| s.0 == i) && let Some(at) = here.iter().position(|c| c == call) {
            here.remove(at);
        }
    }
    for (j, call) in file.iter().enumerate() {
        if same.iter().any(|s| s.1 == j) || here.contains(call) {
            continue;
        }
        let after = j.checked_sub(1).and_then(|p| here.iter().position(|c| *c == file[p]));
        here.insert(after.map_or(here.len(), |a| a + 1), call.clone());
    }
    here
}
