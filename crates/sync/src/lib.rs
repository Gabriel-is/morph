//! What your devices share, and how edits made apart come together
//! (docs/design/sync.md, bite B1). No networking, no keys and no window yet:
//! something else carries `Change`s between `Store`s, in any order.
//!
//! Each item (one site's morph, one setting) is a small Automerge document.
//! Automerge makes every device end up with the same thing. What that thing
//! means is decided here:
//! - a morph's calls added on two devices are both kept; when both changed the
//!   same call, the later change shows and the other stays in `versions`;
//! - what arrives is checked as if it were new, because a paired device can be
//!   hacked. What fails, and what this version doesn't know, has no effect
//!   here but is still passed on.

mod files;

use anyhow::{Context, Result, bail, ensure};
use automerge::transaction::{CommitOptions, Transactable};
use automerge::{ActorId, AutoCommit, Change as Raw, ChangeHash, ObjId, ObjType, Prop, ROOT, ReadDoc, ScalarValue, Value as Stored};
use morph_lens::Kept;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// A change dated further ahead than this comes from a wrong clock.
const AHEAD: u64 = 24 * 3600 * 1000;
const MAX_CHANGE: usize = 1024 * 1024;
const MAX_NAME: usize = 300;

/// The settings that may come from another device. A setting that makes this
/// one less safe (a tracking exception, an agent's permission) must never be
/// here; docs/design/sync.md, decision 5.
const SETTINGS: &[&str] = &["theme"];

pub type Device = [u8; 16];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Item {
    pub kind: String,
    pub name: String,
}

impl Item {
    fn morph(site: &str) -> Self {
        Item { kind: "morph".into(), name: site.into() }
    }
    fn setting(name: &str) -> Self {
        Item { kind: "setting".into(), name: name.into() }
    }
}

/// One edit to one item, as it travels.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub item: Item,
    pub bytes: Vec<u8>,
}

/// The newest edits a device has of each item.
pub type Have = BTreeMap<Item, Vec<ChangeHash>>;

#[derive(Debug, PartialEq)]
pub enum Took {
    New,
    Known,
    /// It builds on an edit that isn't here yet.
    Early,
    /// Dated more than a day ahead of this device's clock, so one of the two
    /// clocks is wrong. Not kept; it's asked for again next time, and goes in
    /// once the clocks agree.
    Ahead(Device),
}

#[derive(Debug, Default)]
pub struct Report {
    pub new: usize,
    pub early: usize,
    pub ahead: BTreeSet<Device>,
    pub refused: Vec<String>,
}

/// A morph as it should look here.
#[derive(Debug, PartialEq)]
pub struct Merged {
    pub kept: Kept,
    /// Together the edits are more than a morph may hold. This is the latest
    /// version that fits, and the person has to choose.
    pub choose: bool,
}

/// A morph as it was after one edit.
#[derive(Debug)]
pub struct Version {
    pub at: u64,
    pub by: Device,
    pub calls: Vec<Value>,
}

/// When and by whom: what "later" means. The hash only breaks ties.
type When = (u64, Vec<u8>, ChangeHash);

struct Row {
    call: Value,
    /// Where it is in the document. More than one when two devices added the
    /// same call.
    at: Vec<usize>,
    by: Vec<u8>,
}

pub struct Store {
    me: Device,
    /// Changes when old edits are made again (`mend`), so that their numbers
    /// aren't used twice.
    round: u32,
    docs: BTreeMap<Item, AutoCommit>,
    last: u64,
    /// The morphs as this profile's files had them (files.rs).
    files: BTreeMap<String, Kept>,
}

impl Store {
    pub fn new(me: Device) -> Self {
        Store { me, round: 0, docs: BTreeMap::new(), last: 0, files: BTreeMap::new() }
    }

    // ---- Edits made here. `now` is in ms since 1970. ----

    /// Make this site's morph exactly these calls.
    pub fn keep(&mut self, morph: &Kept, now: u64) -> Result<()> {
        let morph = Kept::new(&morph.site, &json!(morph.calls))?;
        self.edit(Item::morph(&morph.site), now, |doc| {
            let when = whens(doc);
            let over = gone(doc, &when)?;
            if forgotten(doc, &when)?.is_some() {
                doc.put(ROOT, "gone", 0)?;
            }
            let list = calls(doc)?;
            // A new morph after a forget. In the old calls' places, a change
            // made elsewhere to one of those could hide a new one.
            if over {
                for i in (0..doc.length(&list)).rev() {
                    doc.delete(&list, i)?;
                }
            }
            for step in steps(&rows(doc, &when)?, &morph.calls) {
                match step {
                    Step::Remove(i) => doc.delete(&list, i)?,
                    Step::Replace(i, c) => doc.put(&list, i, c.to_string())?,
                    Step::Insert(i, c) => doc.insert(&list, i, c.to_string())?,
                }
            }
            Ok(())
        })
    }

    pub fn forget(&mut self, site: &str, now: u64) -> Result<()> {
        let item = Item::morph(site);
        if !self.docs.contains_key(&item) {
            return Ok(());
        }
        // A time, not `true`: setting what's already there is no edit at all, so
        // forgetting it again would do nothing.
        let at = now.max(self.last + 1) as i64;
        self.edit(item, now, |doc| Ok(doc.put(ROOT, "gone", at)?))
    }

    pub fn set(&mut self, setting: &str, value: &Value, now: u64) -> Result<()> {
        ensure!(SETTINGS.contains(&setting), "{setting} stays on this device");
        self.edit(Item::setting(setting), now, |doc| Ok(doc.put(ROOT, "value", value.to_string())?))
    }

    fn edit(&mut self, item: Item, now: u64, f: impl FnOnce(&mut AutoCommit) -> Result<()>) -> Result<()> {
        // Time and a counter in one: always after everything seen so far.
        let at = now.max(self.last + 1);
        let actor = ActorId::from([&self.me[..], &self.round.to_be_bytes()].concat());
        let mut doc = match self.docs.get(&item) {
            Some(d) => d.clone(),
            None => blank()?,
        };
        act_as(&mut doc, actor)?;
        f(&mut doc)?;
        doc.commit_with(CommitOptions::default().with_time(at as i64));
        self.docs.insert(item, doc);
        self.last = at;
        Ok(())
    }

    // ---- What it comes to ----

    /// None: this site has no morph, or none this version may use.
    pub fn morph(&self, site: &str) -> Result<Option<Merged>> {
        let Some(doc) = self.docs.get(&Item::morph(site)) else { return Ok(None) };
        let mut doc = doc.clone();
        let when = whens(&mut doc);
        let now = visible(&mut doc, &when)?;
        if now.is_empty() {
            return Ok(None);
        }
        if let Ok(kept) = Kept::new(site, &json!(now)) {
            return Ok(Some(Merged { kept, choose: false }));
        }
        // Each call is fine, so together they're too many.
        let mut order: Vec<_> = when.iter().collect();
        order.sort_by(|a, b| b.1.cmp(a.1));
        for (hash, _) in order {
            let calls = visible(&mut doc.fork_at(&[*hash][..])?, &when)?;
            if !calls.is_empty() && let Ok(kept) = Kept::new(site, &json!(calls)) {
                return Ok(Some(Merged { kept, choose: true }));
            }
        }
        Ok(None)
    }

    /// Every version there's been, oldest first, also the ones that lost.
    pub fn versions(&self, site: &str) -> Result<Vec<Version>> {
        let Some(doc) = self.docs.get(&Item::morph(site)) else { return Ok(vec![]) };
        let mut doc = doc.clone();
        let when = whens(&mut doc);
        let mut order: Vec<_> = when.iter().filter(|(_, w)| !w.1.is_empty()).collect();
        order.sort_by(|a, b| a.1.cmp(b.1));
        order.into_iter().map(|(hash, w)| Ok(Version { at: w.0, by: device(&w.1), calls: visible(&mut doc.fork_at(&[*hash][..])?, &when)? })).collect()
    }

    pub fn morphs(&self) -> impl Iterator<Item = &str> {
        self.docs.keys().filter(|i| i.kind == "morph").map(|i| i.name.as_str())
    }

    pub fn setting(&self, name: &str) -> Result<Option<Value>> {
        if !SETTINGS.contains(&name) {
            return Ok(None);
        }
        let Some(doc) = self.docs.get(&Item::setting(name)) else { return Ok(None) };
        let mut doc = doc.clone();
        let when = whens(&mut doc);
        Ok(latest(&doc, &ROOT, "value", &when)?.and_then(|(v, _)| serde_json::from_str(v.as_str()?).ok()))
    }

    // ---- Between devices ----

    pub fn have(&mut self) -> Have {
        self.docs.iter_mut().map(|(i, d)| (i.clone(), d.get_heads())).collect()
    }

    /// Everything here that a device with `have` doesn't have, also what other
    /// devices made.
    pub fn missing(&mut self, have: &Have) -> Vec<Change> {
        let mut out = vec![];
        for (item, doc) in &mut self.docs {
            let theirs: Vec<_> = have.get(item).into_iter().flatten().filter(|h| doc.get_change_by_hash(h).is_some()).copied().collect();
            out.extend(doc.get_changes(&theirs).iter().map(|c| Change { item: item.clone(), bytes: c.raw_bytes().to_vec() }));
        }
        out
    }

    /// Take what arrived, whatever order it's in.
    pub fn take(&mut self, changes: Vec<Change>, now: u64) -> Report {
        let mut report = Report::default();
        let mut left = changes;
        loop {
            let before = left.len();
            left.retain(|c| match self.take_one(c, now) {
                Ok(Took::Early) => true,
                Ok(Took::New) => {
                    report.new += 1;
                    false
                }
                Ok(Took::Known) => false,
                Ok(Took::Ahead(d)) => {
                    report.ahead.insert(d);
                    false
                }
                Err(e) => {
                    report.refused.push(format!("{:?} {:?}: {e:#}", c.item.kind, c.item.name));
                    false
                }
            });
            if left.is_empty() || left.len() == before {
                report.early = left.len();
                return report;
            }
        }
    }

    pub fn take_one(&mut self, c: &Change, now: u64) -> Result<Took> {
        ensure!(c.bytes.len() <= MAX_CHANGE, "larger than {MAX_CHANGE} bytes");
        ensure!([&c.item.kind, &c.item.name].iter().all(|s| !s.is_empty() && s.len() <= MAX_NAME), "a bad name");
        let raw = Raw::from_bytes(c.bytes.clone()).context("damaged")?;
        let mut doc = self.docs.get(&c.item).cloned().unwrap_or_default();
        if doc.get_change_by_hash(&raw.hash()).is_some() {
            return Ok(Took::Known);
        }
        let at = u64::try_from(raw.timestamp()).context("dated before 1970")?;
        if at > now.saturating_add(AHEAD) {
            return Ok(Took::Ahead(device(raw.actor_id().to_bytes())));
        }
        if raw.deps().iter().any(|d| doc.get_change_by_hash(d).is_none()) {
            return Ok(Took::Early);
        }
        // On a copy, so one that fails changes nothing.
        doc.apply_changes([raw])?;
        self.docs.insert(c.item.clone(), doc);
        self.last = self.last.max(at);
        Ok(Took::New)
    }

    /// This device's clock was ahead and is right again. The other devices
    /// refused what it made meanwhile, so make that again, dated now. Only for
    /// when they say so: a clock that's now behind would redo everything.
    pub fn mend(&mut self, now: u64) -> Result<()> {
        let ahead = |c: &Raw| c.timestamp() > now.saturating_add(AHEAD) as i64;
        let mut again = vec![];
        for (item, doc) in &mut self.docs {
            let all = doc.get_changes(&[]);
            if !all.iter().any(ahead) {
                continue;
            }
            let morph = item.kind == "morph";
            let when = whens(doc);
            let was = if morph { visible(doc, &when)? } else { vec![] };
            let value = latest(doc, &ROOT, "value", &when)?.map(|(v, _)| v);
            let mut fresh = AutoCommit::new();
            // In order, so what builds on a dropped one is dropped too.
            for c in all.into_iter().filter(|c| !ahead(c)) {
                if c.deps().iter().all(|d| fresh.get_change_by_hash(d).is_some()) {
                    fresh.apply_changes([c])?;
                }
            }
            *doc = fresh;
            again.push((item.clone(), was, value));
        }
        self.round += 1;
        self.last = self.docs.values_mut().flat_map(|d| d.get_changes(&[])).map(|c| c.timestamp().max(0) as u64).max().unwrap_or(0);
        for (item, was, value) in again {
            match item.kind.as_str() {
                "morph" if was.is_empty() => self.forget(&item.name, now)?,
                "morph" => self.keep(&Kept::new(&item.name, &json!(was))?, now)?,
                _ => {
                    if let Some(v) = value {
                        self.edit(item, now, |doc| Ok(doc.put(ROOT, "value", v)?))?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// What every item starts from. The same bytes on every device, so that two
/// devices that both make a morph for a site add to one list.
fn blank() -> Result<AutoCommit> {
    let mut doc = AutoCommit::new();
    act_as(&mut doc, ActorId::from(vec![0; 16]))?;
    doc.put_object(ROOT, "calls", ObjType::List)?;
    doc.commit_with(CommitOptions::default().with_time(0));
    Ok(doc)
}

/// Automerge would rather number its actors itself, but then `blank` would
/// differ between devices, and `mend` relies on choosing.
#[allow(deprecated)]
fn act_as(doc: &mut AutoCommit, actor: ActorId) -> Result<()> {
    doc.set_actor(actor)?;
    Ok(())
}

fn device(actor: &[u8]) -> Device {
    let mut d = [0; 16];
    let n = actor.len().min(16);
    d[..n].copy_from_slice(&actor[..n]);
    d
}

fn whens(doc: &mut AutoCommit) -> BTreeMap<ChangeHash, When> {
    doc.get_changes_meta(&[]).iter().map(|c| (c.hash, (c.timestamp.max(0) as u64, c.actor.to_bytes().to_vec(), c.hash))).collect()
}

fn calls(doc: &AutoCommit) -> Result<ObjId> {
    match doc.get(ROOT, "calls")? {
        Some((Stored::Object(ObjType::List), id)) => Ok(id),
        _ => bail!("not a morph"),
    }
}

/// Of the values set at the same place by devices that didn't know of each
/// other, the later one.
fn latest(doc: &AutoCommit, obj: &ObjId, at: impl Into<Prop>, when: &BTreeMap<ChangeHash, When>) -> Result<Option<(ScalarValue, When)>> {
    let all = doc.get_all(obj, at)?;
    let scalars = all.into_iter().filter_map(|(v, id)| match v {
        Stored::Scalar(s) => Some((s.into_owned(), when.get(&doc.hash_for_opid(&id)?)?.clone())),
        Stored::Object(_) => None,
    });
    Ok(scalars.max_by(|a, b| a.1.cmp(&b.1)))
}

/// The calls that may be used, in order. One that fails the check is left out,
/// not removed: a newer Morph may know what it is.
fn rows(doc: &AutoCommit, when: &BTreeMap<ChangeHash, When>) -> Result<Vec<Row>> {
    let list = calls(doc)?;
    let mut rows: Vec<Row> = vec![];
    for i in 0..doc.length(&list) {
        let Some((v, w)) = latest(doc, &list, i, when)? else { continue };
        let Some(call) = v.as_str().and_then(|s| serde_json::from_str::<Value>(s).ok()) else { continue };
        let Ok(checked) = Kept::new("any.site", &json!([call])) else { continue };
        let call = checked.calls[0].clone();
        match rows.iter_mut().find(|r| r.call == call && r.by != w.1) {
            Some(r) => r.at.push(i),
            None => rows.push(Row { call, at: vec![i], by: w.1 }),
        }
    }
    Ok(rows)
}

fn forgotten(doc: &AutoCommit, when: &BTreeMap<ChangeHash, When>) -> Result<Option<When>> {
    Ok(latest(doc, &ROOT, "gone", when)?.filter(|(v, _)| v.as_i64().is_some_and(|at| at > 0)).map(|(_, w)| w))
}

/// Forgotten, and not touched since.
fn gone(doc: &AutoCommit, when: &BTreeMap<ChangeHash, When>) -> Result<bool> {
    let Some(forgotten) = forgotten(doc, when)? else { return Ok(false) };
    let list = calls(doc)?;
    for i in 0..doc.length(&list) {
        if latest(doc, &list, i, when)?.is_some_and(|(_, w)| w > forgotten) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn visible(doc: &mut AutoCommit, when: &BTreeMap<ChangeHash, When>) -> Result<Vec<Value>> {
    // Before the first edit arrives there may be no list yet.
    if calls(doc).is_err() || gone(doc, when)? {
        return Ok(vec![]);
    }
    Ok(rows(doc, when)?.into_iter().map(|r| r.call).collect())
}

#[derive(Debug)]
enum Step {
    Remove(usize),
    Replace(usize, Value),
    Insert(usize, Value),
}

/// The fewest edits that turn what's there into `new`, last place first so
/// that each leaves the places before it alone. A call that differs where one
/// was is a change to that call, so two devices changing it isn't two calls.
fn steps(old: &[Row], new: &[Value]) -> Vec<Step> {
    let same = common(&old.iter().map(|r| &r.call).collect::<Vec<_>>(), &new.iter().collect::<Vec<_>>());
    let mut out = vec![];
    let (mut i, mut j) = (0, 0);
    let mut after = 0; // where the next new call goes
    for (si, sj) in same.into_iter().chain([(old.len(), new.len())]) {
        while i < si || j < sj {
            if i < si {
                let (first, rest) = (old[i].at[0], &old[i].at[1..]);
                out.push(if j < sj { Step::Replace(first, new[j].clone()) } else { Step::Remove(first) });
                out.extend(rest.iter().map(|&r| Step::Remove(r)));
                after = first + 1;
                i += 1;
                j = (j + 1).min(sj);
            } else {
                out.push(Step::Insert(after, new[j].clone()));
                j += 1;
            }
        }
        if si < old.len() {
            after = old[si].at[0] + 1;
        }
        (i, j) = (si + 1, sj + 1);
    }
    // At one place, what's inserted goes in before what's there is touched,
    // so it's done last; and of several, the first one goes in last.
    out.reverse();
    out.sort_by_key(|s| match s {
        Step::Remove(i) | Step::Replace(i, _) => std::cmp::Reverse((*i, 1)),
        Step::Insert(i, _) => std::cmp::Reverse((*i, 0)),
    });
    out
}

/// The longest run of equal calls in the same order, as pairs of places.
fn common<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    let mut best = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i][j] = if a[i] == b[j] { best[i + 1][j + 1] + 1 } else { best[i + 1][j].max(best[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if best[i + 1][j] >= best[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests;
