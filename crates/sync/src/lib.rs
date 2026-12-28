//! What your devices share, and how edits made apart come together
//! (docs/design/sync.md, bite B1). No networking, no keys and no window yet:
//! something else carries `Change`s between `Store`s, in any order.
//!
//! Each item (one site's morph, one setting) is a small Automerge document.
//! Automerge makes every device end up with the same thing. What that thing
//! means is decided here:
//! - a morph's calls added on two devices are both kept; when both changed the
//!   same call, the later change shows and the other stays in `versions`;
//! - forgetting a morph hides every call from before, also ones it didn't know
//!   of, except what someone who hadn't heard still had at a later edit
//!   (`Alive`);
//! - what arrives is checked as if it were new, because a paired device can be
//!   hacked. What fails, and what this version doesn't know, has no effect
//!   here but is still passed on.

mod files;
mod size;

use anyhow::{Context, Result, bail, ensure};
use automerge::legacy::{ElementId, Key, ObjectId, Op, OpId};
use automerge::transaction::{CommitOptions, Transactable};
use automerge::{ActorId, AutoCommit, Change as Raw, ChangeHash, ExpandedChange as Expanded, ObjId, ObjType, Prop, ROOT, ReadDoc, ScalarValue, Value as Stored};
use morph_lens::Kept;
use serde_json::{Value, json};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

/// A change dated further ahead than this comes from a wrong clock.
const AHEAD: u64 = 24 * 3600 * 1000;
const MAX_NAME: usize = 300;
/// Past this, one edit is split over several changes.
const SPLIT_BYTES: usize = 512 * 1024;
const SPLIT_OPS: usize = 1000;
/// How far back to look for a version that fits, when the latest doesn't.
const LOOK_BACK: usize = 50;
/// A call that's there more often than this isn't compared any further.
const MANY: usize = 100;

/// The settings that may come from another device. A setting that makes this
/// one less safe (a tracking exception, an agent's permission) must never be
/// here; docs/design/sync.md, decision 5.
const SETTINGS: &[&str] = &["theme"];

/// Each time a morph is forgotten has a key of its own, so that none replaces
/// another.
const GONE: &str = "gone";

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
    New(ChangeHash),
    Known,
    /// It builds on this one, which isn't here yet.
    Early(ChangeHash),
    /// Dated more than a day ahead of this device's clock, so one of the two
    /// clocks is wrong. Not kept; it's asked for again next time, and goes in
    /// once the clocks agree.
    Ahead(Device),
    /// This device already made another change with the same number. Only one
    /// that's hacked, or was put back from an old copy, does that. Others may
    /// have the other change, and then what's built on the two can't come
    /// together, so such a device has to go. That's for B2 and B3, where
    /// changes are signed and devices are removed.
    TwoFaced(Device),
}

#[derive(Debug, Default)]
pub struct Report {
    pub new: usize,
    pub early: usize,
    pub ahead: BTreeSet<Device>,
    pub two_faced: BTreeSet<Device>,
    pub refused: Vec<String>,
}

/// A morph as it should look here.
#[derive(Debug, PartialEq)]
pub struct Merged {
    pub kept: Kept,
    /// Together the edits are more than a morph may hold. This is the latest
    /// version that fits, and the person has to choose. `keep` is that choice;
    /// a change to the file (files.rs) isn't.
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

struct History {
    when: BTreeMap<ChangeHash, When>,
    after: HashMap<ChangeHash, Vec<ChangeHash>>,
    /// Each one after those it was made with knowledge of.
    order: Vec<ChangeHash>,
}

impl History {
    fn of(doc: &mut AutoCommit) -> Self {
        let all = doc.get_changes_meta(&[]);
        History {
            when: all.iter().map(|c| (c.hash, (c.timestamp.max(0) as u64, c.actor.to_bytes().to_vec(), c.hash))).collect(),
            after: all.iter().map(|c| (c.hash, c.deps.clone())).collect(),
            order: all.iter().map(|c| c.hash).collect(),
        }
    }

    /// Every change these were made with knowledge of, and themselves.
    fn known_to(&self, changes: impl IntoIterator<Item = ChangeHash>) -> HashSet<ChangeHash> {
        let (mut seen, mut todo) = (HashSet::new(), changes.into_iter().collect::<Vec<_>>());
        while let Some(c) = todo.pop() {
            if seen.insert(c) {
                todo.extend(self.after.get(&c).into_iter().flatten());
            }
        }
        seen
    }

    /// Every change made with knowledge of this one, and itself.
    fn that_know(&self, change: ChangeHash) -> HashSet<ChangeHash> {
        let mut all = HashSet::from([change]);
        for c in &self.order {
            if self.after[c].iter().any(|d| all.contains(d)) {
                all.insert(*c);
            }
        }
        all
    }

    fn latest_first(&self) -> Vec<ChangeHash> {
        let mut order: Vec<_> = self.when.values().collect();
        order.sort_by(|a, b| b.cmp(a));
        order.into_iter().map(|w| w.2).collect()
    }
}

/// One time the morph was forgotten. It hides every call from before, unless
/// someone who hadn't heard, and knew that call, edited the morph later.
struct Forget {
    when: When,
    /// What those later edits knew.
    wanted: HashSet<ChangeHash>,
}

/// Which calls are left after every time the morph was forgotten. Each time
/// counts for good, on its own: a later one doesn't replace it, nor does
/// starting over.
struct Alive {
    forgets: Vec<Forget>,
    /// Which change put in the call at each place: someone may have wanted it
    /// without having heard of a later change to it.
    put_in: Vec<Option<ChangeHash>>,
}

impl Alive {
    /// Closes an open edit, so not in the middle of one.
    fn of(doc: &mut AutoCommit, when: &History) -> Result<Self> {
        let mut at = BTreeSet::new();
        for key in doc.keys(ROOT).filter(|k| k.starts_with(GONE)).collect::<Vec<_>>() {
            at.extend(doc.get_all(ROOT, key)?.iter().filter_map(|(_, id)| when.when.get(&doc.hash_for_opid(id)?).cloned()));
        }
        let here = if at.is_empty() { HashSet::new() } else { when.known_to(doc.get_heads()) };
        let forgets: Vec<_> = at
            .into_iter()
            .map(|f| {
                let heard = when.that_know(f.2);
                let later = here.iter().filter(|c| when.when[c] > f && !heard.contains(c)).copied();
                Forget { wanted: when.known_to(later), when: f }
            })
            .collect();
        let mut put_in = vec![];
        if forgets.iter().any(|f| !f.wanted.is_empty()) {
            let list = &blank().calls;
            // Reading a change takes a while, and one can fill every place.
            let mut read = HashMap::new();
            for i in 0..doc.length(list) {
                put_in.push(match doc.get(list, i)? {
                    Some((_, id)) => put_in_by(doc, &id, &mut read)?,
                    None => None,
                });
            }
        }
        Ok(Alive { forgets, put_in })
    }

    /// The call at `i`, last changed at `last`.
    fn has(&self, i: usize, last: &When) -> bool {
        let put_in = self.put_in.get(i).copied().flatten();
        self.forgets.iter().all(|f| *last > f.when || f.wanted.contains(&last.2) || put_in.is_some_and(|p| f.wanted.contains(&p)))
    }
}

/// The change that put in the call which now has this value.
fn put_in_by(doc: &mut AutoCommit, value: &ObjId, read: &mut HashMap<ChangeHash, Expanded>) -> Result<Option<ChangeHash>> {
    let (ObjId::Id(n, ..), Some(changed)) = (value, doc.hash_for_opid(value)) else { return Ok(None) };
    let change = match read.entry(changed) {
        Entry::Occupied(e) => e.into_mut(),
        Entry::Vacant(e) => e.insert(doc.get_change_by_hash(&changed).context("lost")?.decode()),
    };
    let op = usize::try_from(n - change.start_op.get())?;
    Ok(match change.operations.get(op) {
        Some(op) if op.insert => Some(changed),
        Some(Op { key: Key::Seq(ElementId::Id(OpId(n, by))), .. }) => doc.hash_for_opid(&ObjId::Id(*n, by.clone(), 0)),
        _ => None,
    })
}

struct Row {
    call: Value,
    /// Where it is in the document. More than one when two devices added the
    /// same call.
    at: Vec<usize>,
    by: Vec<ChangeHash>,
}

/// An edit being made. A large one becomes several changes.
struct Edit {
    doc: AutoCommit,
    at: u64,
    bytes: usize,
    ops: usize,
}

impl Edit {
    fn room(&mut self, bytes: usize) {
        if self.ops >= SPLIT_OPS || (self.ops > 0 && self.bytes + bytes > SPLIT_BYTES) {
            self.commit();
            self.at += 1;
        }
        self.ops += 1;
        self.bytes += bytes;
    }
    /// Put a value, and have it count as put now. Automerge makes no edit when
    /// it's there already, also when it's one of several and not the latest.
    fn put(&mut self, at: &ObjId, key: impl Into<Prop>, value: ScalarValue) -> Result<()> {
        let key = key.into();
        self.room(value.as_str().map_or(0, str::len));
        if self.doc.get(at, key.clone())?.is_some_and(|(v, _)| v.as_scalar() == Some(&value)) {
            self.ops += 1;
            self.doc.put(at, key.clone(), ScalarValue::Null)?;
        }
        Ok(self.doc.put(at, key, value)?)
    }
    fn commit(&mut self) {
        self.doc.commit_with(CommitOptions::default().with_time(self.at as i64));
        (self.bytes, self.ops) = (0, 0);
    }
}

#[derive(Clone)]
pub struct Store {
    me: Device,
    /// Changes when old edits are made again (`mend`), so that their numbers
    /// aren't used twice.
    round: u32,
    docs: BTreeMap<Item, AutoCommit>,
    last: u64,
    /// The morphs as this profile's files had them (files.rs).
    files: BTreeMap<String, Kept>,
    /// And the newest edits those files had in them, or whose forgetting took
    /// the file away.
    seen: BTreeMap<String, Vec<ChangeHash>>,
}

impl Store {
    pub fn new(me: Device) -> Self {
        Store { me, round: 0, docs: BTreeMap::new(), last: 0, files: BTreeMap::new(), seen: BTreeMap::new() }
    }

    // ---- Edits made here. `now` is in ms since 1970. ----

    /// Make this site's morph exactly these calls.
    pub fn keep(&mut self, morph: &Kept, now: u64) -> Result<()> {
        let morph = Kept::new(&morph.site, &json!(morph.calls))?;
        self.put_calls(&morph.site, &morph.calls, now)
    }

    fn put_calls(&mut self, site: &str, new: &[Value], now: u64) -> Result<()> {
        self.edit(Item::morph(site), now, |e| arrange(e, new))
    }

    /// The person changed the file, which may not have what arrived since. So
    /// this is an edit made apart: on what the file had in it, and then joined.
    fn keep_file(&mut self, file: &Kept, now: u64) -> Result<()> {
        let item = Item::morph(&file.site);
        let mut doc = self.docs.get(&item).cloned().unwrap_or_default();
        let mut knew = match self.seen.get(&file.site) {
            Some(seen) if !seen.is_empty() => doc.fork_at(seen)?,
            _ => AutoCommit::new(),
        };
        // It would use the numbers of this device's own later edits again.
        let me = self.actor();
        let mine = |d: &mut AutoCommit| d.get_changes_meta(&[]).iter().filter(|c| *c.actor == me).count();
        if mine(&mut doc) != mine(&mut knew) {
            self.round += 1;
        }
        let mut knew = self.edit_on(knew, now, |e| arrange(e, &file.calls))?;
        let new: Vec<_> = knew.get_changes(&[]).into_iter().filter(|c| doc.get_change_by_hash(&c.hash()).is_none()).collect();
        doc.apply_changes(new)?;
        self.docs.insert(item, doc);
        self.seen.insert(file.site.clone(), knew.get_heads());
        Ok(())
    }

    pub fn forget(&mut self, site: &str, now: u64) -> Result<()> {
        let item = Item::morph(site);
        if !self.docs.contains_key(&item) {
            return Ok(());
        }
        self.edit(item, now, forget)
    }

    pub fn set(&mut self, setting: &str, value: &Value, now: u64) -> Result<()> {
        ensure!(SETTINGS.contains(&setting), "{setting} stays on this device");
        ensure!(fits(setting, value), "{setting} can't be {value}");
        self.edit(Item::setting(setting), now, |e| e.put(&ROOT, "value", value.to_string().into()))
    }

    fn edit(&mut self, item: Item, now: u64, f: impl FnOnce(&mut Edit) -> Result<()>) -> Result<()> {
        let doc = self.docs.get(&item).cloned().unwrap_or_default();
        let doc = self.edit_on(doc, now, f)?;
        self.docs.insert(item, doc);
        Ok(())
    }

    fn actor(&self) -> ActorId {
        name_of(self.me, self.round)
    }

    fn edit_on(&mut self, mut doc: AutoCommit, now: u64, f: impl FnOnce(&mut Edit) -> Result<()>) -> Result<AutoCommit> {
        // Time and a counter in one: always after everything seen so far.
        let at = now.max(self.last + 1);
        if doc.get_change_by_hash(&blank().start.hash()).is_none() {
            doc.apply_changes([blank().start.clone()])?;
        }
        act_as(&mut doc, self.actor())?;
        let before = doc.get_heads();
        let mut e = Edit { doc, at, bytes: 0, ops: 0 };
        f(&mut e)?;
        e.commit();
        // Never make what the others would refuse.
        for c in e.doc.get_changes(&before) {
            size::check(c.raw_bytes())?;
        }
        self.last = e.at;
        Ok(e.doc)
    }

    // ---- What it comes to ----

    /// None: this site has no morph, or none this version may use. An error:
    /// there is something, but no version of it is usable.
    pub fn morph(&self, site: &str) -> Result<Option<Merged>> {
        Ok(guarded(|| self.merged(site))?.map(|m| m.0))
    }

    /// Also the newest edits that are in it.
    fn merged(&self, site: &str) -> Result<Option<(Merged, Vec<ChangeHash>)>> {
        let Some(doc) = self.docs.get(&Item::morph(site)) else { return Ok(None) };
        let mut doc = doc.clone();
        let when = History::of(&mut doc);
        let now = visible(&mut doc, &when)?;
        if now.is_empty() {
            return Ok(None);
        }
        if let Ok(kept) = Kept::new(site, &json!(now)) {
            return Ok(Some((Merged { kept, choose: false }, doc.get_heads())));
        }
        // Each call is fine, so together they're too many.
        for hash in when.latest_first().into_iter().take(LOOK_BACK) {
            let calls = visible(&mut doc.fork_at(&[hash][..])?, &when)?;
            if !calls.is_empty() && let Ok(kept) = Kept::new(site, &json!(calls)) {
                return Ok(Some((Merged { kept, choose: true }, vec![hash])));
            }
        }
        bail!("too many changes, and no recent version that fits")
    }

    /// Every version there's been, oldest first, also the ones that lost.
    pub fn versions(&self, site: &str) -> Result<Vec<Version>> {
        guarded(|| self.every_version(site))
    }

    fn every_version(&self, site: &str) -> Result<Vec<Version>> {
        let Some(doc) = self.docs.get(&Item::morph(site)) else { return Ok(vec![]) };
        let mut doc = doc.clone();
        let when = History::of(&mut doc);
        let mut all = vec![];
        for hash in when.latest_first().into_iter().rev().filter(|h| *h != blank().start.hash()) {
            let w = &when.when[&hash];
            all.push(Version { at: w.0, by: device(&w.1), calls: visible(&mut doc.fork_at(&[hash][..])?, &when)? });
        }
        Ok(all)
    }

    /// Only real sites: each one names a file, and a hacked device could send
    /// `/any/path`.
    pub fn morphs(&self) -> impl Iterator<Item = &str> {
        self.docs.keys().filter(|i| i.kind == "morph" && morph_lens::is_site(&i.name)).map(|i| i.name.as_str())
    }

    pub fn setting(&self, name: &str) -> Result<Option<Value>> {
        if !SETTINGS.contains(&name) {
            return Ok(None);
        }
        let Some(doc) = self.docs.get(&Item::setting(name)) else { return Ok(None) };
        let mut doc = doc.clone();
        let when = History::of(&mut doc);
        let usable = |v: &ScalarValue| serde_json::from_str(v.as_str()?).ok().filter(|v| fits(name, v));
        Ok(latest(&doc, &ROOT, "value", &when, usable)?.map(|l| l.0))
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
        let mut waiting: HashMap<ChangeHash, Vec<Change>> = HashMap::new();
        let mut todo: VecDeque<Change> = changes.into();
        while let Some(c) = todo.pop_front() {
            match self.take_one(&c, now) {
                Ok(Took::New(hash)) => {
                    report.new += 1;
                    todo.extend(waiting.remove(&hash).into_iter().flatten());
                }
                Ok(Took::Known) => {}
                Ok(Took::Early(needs)) => waiting.entry(needs).or_default().push(c),
                Ok(Took::Ahead(d)) => {
                    report.ahead.insert(d);
                }
                Ok(Took::TwoFaced(d)) => {
                    report.two_faced.insert(d);
                }
                Err(e) => report.refused.push(format!("{:?} {:?}: {e:#}", c.item.kind, c.item.name)),
            }
        }
        report.early = waiting.values().map(Vec::len).sum();
        report
    }

    /// Whether a change is refused must not depend on what else is here, or two
    /// devices could end up different. The one exception is `TwoFaced`.
    pub fn take_one(&mut self, c: &Change, now: u64) -> Result<Took> {
        ensure!([&c.item.kind, &c.item.name].iter().all(|s| !s.is_empty() && s.len() <= MAX_NAME), "a bad name");
        size::check(&c.bytes)?;
        let raw = guarded(|| Raw::from_bytes(c.bytes.clone()).context("damaged"))?;
        let hash = raw.hash();
        // Nobody's: every device makes this one itself. Other kinds may start
        // from something else.
        let known = matches!(c.item.kind.as_str(), "morph" | "setting");
        ensure!(!known || raw.actor_id().to_bytes().iter().any(|b| *b != 0) || hash == blank().start.hash(), "a made-up start");
        let mut doc = self.docs.get(&c.item).cloned().unwrap_or_default();
        if doc.get_change_by_hash(&hash).is_some() {
            return Ok(Took::Known);
        }
        let at = u64::try_from(raw.timestamp()).context("dated before 1970")?;
        if at > now.saturating_add(AHEAD) {
            return Ok(Took::Ahead(device(raw.actor_id().to_bytes())));
        }
        let mut last = 0;
        for d in raw.deps() {
            match doc.get_change_by_hash(d) {
                Some(d) => last = last.max(d.max_op()),
                None => return Ok(Took::Early(*d)),
            }
        }
        // Automerge counts on from what the change knew of. A made-up number
        // near the end of its range would make the next edit here panic.
        ensure!(raw.start_op().get() == last + 1, "numbered wrong");
        if doc.get_changes_meta(&[]).iter().any(|c| c.seq == raw.seq() && *c.actor == *raw.actor_id()) {
            return Ok(Took::TwoFaced(device(raw.actor_id().to_bytes())));
        }
        // On copies, so one that fails changes nothing. First on exactly what
        // the change says it knew: one that points at anything else is
        // refused whether or not that's here, and couldn't be shown later.
        let all_known = doc.get_heads().iter().collect::<HashSet<_>>() == raw.deps().iter().collect();
        let doc = guarded(move || {
            let mut knew = if all_known {
                doc.clone()
            } else if raw.deps().is_empty() {
                AutoCommit::new()
            } else {
                doc.fork_at(raw.deps())?
            };
            knew.apply_changes([raw.clone()])?;
            // It must come back out as it went in, to be passed on.
            let back = knew.get_change_by_hash(&hash).context("lost")?;
            ensure!(back.raw_bytes() == c.bytes, "written in an unusual way");
            // Look at it once too, as `morph` will.
            let when = History::of(&mut knew);
            visible(&mut knew, &when)?;
            one_value_each(&knew, hash)?;
            if all_known {
                return Ok(knew);
            }
            doc.apply_changes([raw])?;
            let when = History::of(&mut doc);
            visible(&mut doc, &when)?;
            Ok(doc)
        })?;
        self.docs.insert(c.item.clone(), doc);
        self.last = self.last.max(at);
        Ok(Took::New(hash))
    }

    /// This device's clock was ahead and is right again. The other devices
    /// refused what it made meanwhile, so make that again, dated now. Only for
    /// when they say so: a clock that's now behind would redo everything.
    /// Returns the items it couldn't do; those stay as they were.
    ///
    /// Not solved yet: a device whose clock was ahead too, but by less, may have
    /// taken the first ones. Then there are two of each, and taking one out
    /// leaves the other. For B2 (docs/design/sync.md).
    pub fn mend(&mut self, now: u64) -> Vec<String> {
        let ahead = |at: i64| at > now.saturating_add(AHEAD) as i64;
        // All of it on a copy.
        let mut next = self.clone();
        let round = self.round;
        let times = next.docs.values_mut().flat_map(|d| d.get_changes_meta(&[]).iter().map(|c| c.timestamp).collect::<Vec<_>>());
        next.last = times.filter(|t| !ahead(*t)).max().unwrap_or(0).max(0) as u64;
        let mut failed = vec![];
        for (item, doc) in &mut self.docs {
            // What this version doesn't know, it can't have made.
            let ours = item.kind == "morph" || (item.kind == "setting" && SETTINGS.contains(&item.name.as_str()));
            if !ours || !doc.get_changes_meta(&[]).iter().any(|c| ahead(c.timestamp)) {
                continue;
            }
            match guarded(|| redo(doc, self.me, round, now.max(next.last + 1), ahead)) {
                Ok(done) => {
                    next.docs.insert(item.clone(), done.doc);
                    next.round = next.round.max(done.round);
                    next.last = done.last;
                    if item.kind == "morph" && let Some(seen) = next.seen.get_mut(&item.name) {
                        seen.iter_mut().for_each(|h| *h = *done.now.get(h).unwrap_or(h));
                    }
                }
                Err(e) => failed.push(format!("{:?} {:?}: {e:#}", item.kind, item.name)),
            }
        }
        *self = next;
        failed
    }
}

struct Redone {
    doc: AutoCommit,
    /// The changes that were made again: which one each has become.
    now: HashMap<ChangeHash, ChangeHash>,
    round: u32,
    last: u64,
}

/// Every change that's dated ahead, and what was built on it, made again as it
/// was, only dated from `at` on. Not one new edit that gives the same result:
/// that would drop what doesn't show, such as that a morph was forgotten.
fn redo(old: &mut AutoCommit, me: Device, round: u32, at: u64, ahead: impl Fn(i64) -> bool) -> Result<Redone> {
    let when = History::of(old);
    let all = old.get_changes(&[]);
    let mut again = HashSet::new();
    for c in &all {
        if ahead(c.timestamp()) || c.deps().iter().any(|d| again.contains(d)) {
            again.insert(c.hash());
        }
    }
    // In the order they had.
    let mut order: Vec<_> = again.iter().map(|h| &when.when[h]).collect();
    order.sort();
    let dates: HashMap<_, _> = order.into_iter().zip(at..).map(|(w, at)| (w.2, at)).collect();
    // Under new names, or their numbers would be used twice. Every operation
    // from a name's first change that's made again gets the new name too.
    let mut first: BTreeMap<ActorId, u64> = BTreeMap::new();
    for c in all.iter().filter(|c| again.contains(&c.hash())) {
        let n = first.entry(c.actor_id().clone()).or_insert(u64::MAX);
        *n = c.start_op().get().min(*n);
    }
    let names: BTreeMap<ActorId, (u64, ActorId)> = first
        .into_iter()
        .zip(round + 1..)
        .map(|((name, from), round)| (name, (from, name_of(me, round))))
        .collect();
    let rename = |id: &mut OpId| {
        if let Some((_, new)) = names.get(&id.1).filter(|(from, _)| id.0 >= *from) {
            id.1 = new.clone();
        }
    };
    let (mut doc, mut now) = (AutoCommit::new(), HashMap::new());
    let mut made: HashMap<ActorId, u64> = HashMap::new();
    for c in all {
        let was = c.hash();
        if !again.contains(&was) {
            doc.apply_changes([c])?;
            continue;
        }
        let mut c = c.decode();
        c.actor_id = names[&c.actor_id].1.clone();
        let seq = made.entry(c.actor_id.clone()).or_insert(0);
        *seq += 1;
        c.seq = *seq;
        c.time = dates[&was] as i64;
        c.hash = None;
        c.deps.iter_mut().for_each(|d| *d = *now.get(d).unwrap_or(d));
        for op in &mut c.operations {
            if let ObjectId::Id(id) = &mut op.obj {
                rename(id);
            }
            if let Key::Seq(ElementId::Id(id)) = &mut op.key {
                rename(id);
            }
            let mut pred: Vec<_> = op.pred.iter().cloned().collect();
            pred.iter_mut().for_each(rename);
            op.pred = pred.into();
        }
        let c = Raw::from(c);
        size::check(c.raw_bytes())?;
        now.insert(was, c.hash());
        doc.apply_changes([c])?;
    }
    ensure!(now.values().all(|h| doc.get_change_by_hash(h).is_some()), "a change went missing");
    visible(&mut doc.clone(), &History::of(&mut doc))?;
    Ok(Redone { doc, now, round: round + names.len() as u32, last: at + (dates.len() as u64).saturating_sub(1) })
}

fn name_of(me: Device, round: u32) -> ActorId {
    ActorId::from([&me[..], &round.to_be_bytes()].concat())
}

/// Automerge panics on some changes that only a hacked device would make
/// (`broken_and_made_up_bytes_never_panic`). Whatever `f` works on is thrown
/// away then. This needs panics that unwind: never build with `panic = "abort"`.
fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| bail!("malformed"))
}

/// Whether a setting may have this value.
fn fits(setting: &str, value: &Value) -> bool {
    match setting {
        "theme" => value.is_null() || value.as_str().is_some_and(|t| morph_lens::check_theme(t).is_ok()),
        _ => false,
    }
}

/// What every item starts from. The same bytes on every device, so that two
/// devices that both make a morph for a site add to one list.
struct Blank {
    start: Raw,
    /// The list, by its own name: it's there even if someone puts something
    /// else at "calls".
    calls: ObjId,
}

fn blank() -> &'static Blank {
    static BLANK: OnceLock<Blank> = OnceLock::new();
    BLANK.get_or_init(|| {
        let make = || -> Result<Blank> {
            let mut doc = AutoCommit::new();
            act_as(&mut doc, ActorId::from(vec![0; 16]))?;
            let calls = doc.put_object(ROOT, "calls", ObjType::List)?;
            doc.commit_with(CommitOptions::default().with_time(0));
            Ok(Blank { start: doc.get_changes(&[]).remove(0), calls })
        };
        make().expect("the same few bytes every time")
    })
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

fn calls(doc: &AutoCommit) -> Result<ObjId> {
    let list = &blank().calls;
    ensure!(doc.object_type(list).is_ok_and(|t| t == ObjType::List), "not a morph");
    Ok(list.clone())
}

/// Of the values set at the same place by devices that didn't know of each
/// other, the latest that `read` can use.
fn latest<T>(doc: &AutoCommit, obj: &ObjId, at: impl Into<Prop>, when: &History, read: impl Fn(&ScalarValue) -> Option<T>) -> Result<Option<(T, When)>> {
    let all = doc.get_all(obj, at)?;
    let usable = all.into_iter().filter_map(|(v, id)| match v {
        Stored::Scalar(s) => Some((read(&s)?, when.when.get(&doc.hash_for_opid(&id)?)?.clone())),
        Stored::Object(_) => None,
    });
    Ok(usable.max_by(|a, b| a.1.cmp(&b.1)))
}

/// A call as it's stored, if it passes the check a new one gets.
fn call(v: &ScalarValue) -> Option<Value> {
    let call: Value = serde_json::from_str(v.as_str()?).ok()?;
    Kept::new("any.site", &json!([call])).ok()?.calls.pop()
}

/// The calls that may be used and aren't forgotten, in order. One that fails the check is left out,
/// not removed: a newer Morph may know what it is. The same call added on two
/// devices that didn't know of each other's is one call; one that's repeated
/// on purpose stays repeated.
fn rows(doc: &AutoCommit, when: &History, alive: &Alive) -> Result<Vec<Row>> {
    let list = calls(doc)?;
    let mut rows: Vec<Row> = vec![];
    let mut same: HashMap<String, Vec<usize>> = HashMap::new();
    let mut known: HashMap<ChangeHash, HashSet<ChangeHash>> = HashMap::new();
    for i in 0..doc.length(&list) {
        let Some((call, w)) = latest(doc, &list, i, when, call)? else { continue };
        if !alive.has(i, &w) {
            continue;
        }
        let places = same.entry(call.to_string()).or_default();
        let mut apart = |a: ChangeHash, b: ChangeHash| {
            a != b && [(a, b), (b, a)].iter().all(|(x, y)| !known.entry(*x).or_insert_with(|| when.known_to([*x])).contains(y))
        };
        match places.iter().take(MANY).find(|r| rows[**r].by.iter().all(|b| apart(*b, w.2))) {
            Some(&r) => {
                rows[r].at.push(i);
                rows[r].by.push(w.2);
            }
            None => {
                places.push(rows.len());
                rows.push(Row { call, at: vec![i], by: vec![w.2] });
            }
        }
    }
    Ok(rows)
}

fn visible(doc: &mut AutoCommit, when: &History) -> Result<Vec<Value>> {
    // Before the first edit arrives there may be no list yet.
    if calls(doc).is_err() {
        return Ok(vec![]);
    }
    let alive = Alive::of(doc, when)?;
    Ok(rows(doc, when, &alive)?.into_iter().map(|r| r.call).collect())
}

/// One change sets a place once. A hacked device could set it thousands of
/// times over, and the next edit there would have to name every one of them.
fn one_value_each(doc: &AutoCommit, change: ChangeHash) -> Result<()> {
    let mine = |all: Vec<(Stored, ObjId)>| all.len() > 1 && all.iter().filter(|(_, id)| doc.hash_for_opid(id) == Some(change)).count() > 1;
    let list = &blank().calls;
    for key in doc.keys(ROOT) {
        ensure!(!mine(doc.get_all(ROOT, key)?), "one place set twice");
    }
    if calls(doc).is_ok() {
        for i in 0..doc.length(list) {
            ensure!(!mine(doc.get_all(list, i)?), "one place set twice");
        }
    }
    Ok(())
}

fn forget(e: &mut Edit) -> Result<()> {
    let at = e.at as i64;
    e.put(&ROOT, format!("{GONE} {at}"), at.into())
}

/// Make a morph's list exactly these calls.
fn arrange(e: &mut Edit, new: &[Value]) -> Result<()> {
    let when = History::of(&mut e.doc);
    let list = calls(&e.doc)?;
    let alive = Alive::of(&mut e.doc, &when)?;
    let old = rows(&e.doc, &when, &alive)?;
    // A new morph after a forget. Take the old calls out for good, or a later
    // edit by someone who hadn't heard would bring them back beside it.
    if !alive.forgets.is_empty() && old.is_empty() {
        for i in (0..e.doc.length(&list)).rev() {
            let any = |_: &ScalarValue| Some(());
            if let Some((_, w)) = latest(&e.doc, &list, i, &when, any)? && !alive.has(i, &w) {
                e.room(0);
                e.doc.delete(&list, i)?;
            }
        }
    }
    for step in steps(&old, new) {
        match step {
            Step::Remove(i) => {
                e.room(0);
                e.doc.delete(&list, i)?;
            }
            Step::Replace(i, c) => e.put(&list, i, c.to_string().into())?,
            Step::Insert(i, c) => {
                let c = c.to_string();
                e.room(c.len());
                e.doc.insert(&list, i, c)?;
            }
        }
    }
    Ok(())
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
