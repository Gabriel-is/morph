use super::*;
use sha2::Digest;
use std::path::PathBuf;

const DAY: u64 = AHEAD;
const NOW: u64 = 1_800_000_000_000;
const SITE: &str = "news.test";

fn css(n: impl std::fmt::Display) -> Value {
    json!({ "css": format!(".c{n} {{ color: red }}"), "changes": [] })
}
fn morph(calls: &[Value]) -> Kept {
    Kept::new(SITE, &json!(calls)).unwrap()
}
fn dev(n: u8) -> Store {
    Store::new([n; 16])
}
/// Both ways, as a carrier would.
fn meet(a: &mut Store, b: &mut Store, now: u64) {
    let (to_b, to_a) = (a.missing(&b.have()), b.missing(&a.have()));
    for r in [b.take(to_b, now), a.take(to_a, now)] {
        assert!(r.refused.is_empty() && r.early == 0, "{r:?}");
    }
}
fn shown(s: &Store) -> Vec<Value> {
    s.morph(SITE).unwrap().map(|m| m.kept.calls).unwrap_or_default()
}

#[test]
fn calls_added_apart_are_both_kept_in_one_order() {
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    a.keep(&morph(&[css(1), css("a")]), NOW + 1).unwrap();
    b.keep(&morph(&[css("b"), css(1)]), NOW + 2).unwrap();
    meet(&mut a, &mut b, NOW);
    assert_eq!(shown(&a), [css("b"), css(1), css("a")]);
    assert_eq!(shown(&a), shown(&b));
}

#[test]
fn a_morph_made_on_both_before_they_met_is_joined() {
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1), css("a")]), NOW).unwrap();
    b.keep(&morph(&[css(1), css("b")]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    assert_eq!(shown(&a), shown(&b));
    let mut got = shown(&a);
    got.sort_by_key(|c| c.to_string());
    assert_eq!(got, [css(1), css("a"), css("b")], "and the shared call is there once");
    // Taking it out takes out both copies.
    b.keep(&morph(&[css("b")]), NOW + 9).unwrap();
    meet(&mut a, &mut b, NOW);
    assert_eq!(shown(&a), [css("b")]);
}

#[test]
fn of_two_changes_to_one_call_the_later_shows_and_the_other_is_in_the_history() {
    for (at_a, at_b, wins) in [(10, 20, "b"), (20, 10, "a")] {
        let (mut a, mut b) = (dev(1), dev(2));
        a.keep(&morph(&[css(1), css(2)]), NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        a.keep(&morph(&[css("a"), css(2)]), NOW + at_a).unwrap();
        b.keep(&morph(&[css("b"), css(2)]), NOW + at_b).unwrap();
        meet(&mut a, &mut b, NOW);
        for s in [&a, &b] {
            assert_eq!(shown(s), [css(wins), css(2)]);
            let old = s.versions(SITE).unwrap();
            for v in ["a", "b"] {
                assert!(old.iter().any(|o| o.calls == [css(v), css(2)]), "{v} is in the history");
            }
        }
    }
}

#[test]
fn forgetting_wins_unless_the_other_edit_is_later() {
    for (edit, want) in [(10, vec![]), (30, vec![css(1), css(2)])] {
        let (mut a, mut b) = (dev(1), dev(2));
        a.keep(&morph(&[css(1)]), NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        a.forget(SITE, NOW + 20).unwrap();
        b.keep(&morph(&[css(1), css(2)]), NOW + edit).unwrap();
        meet(&mut a, &mut b, NOW);
        assert_eq!(shown(&a), want);
        assert_eq!(shown(&b), want);
        // Forgotten again, then kept again: that one shows.
        a.forget(SITE, NOW + 40).unwrap();
        a.keep(&morph(&[css(1)]), NOW + 50).unwrap();
        meet(&mut a, &mut b, NOW);
        assert_eq!(shown(&b), [css(1)]);
    }
}

/// Taking a call out is a change too, though it leaves nothing behind.
#[test]
fn removing_a_call_later_than_a_forget_brings_the_morph_back() {
    for (edit, want) in [(10, vec![]), (30, vec![css(1)])] {
        let (mut a, mut b) = (dev(1), dev(2));
        a.keep(&morph(&[css(1), css(2)]), NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        a.forget(SITE, NOW + 20).unwrap();
        b.keep(&morph(&[css(1)]), NOW + edit).unwrap();
        meet(&mut a, &mut b, NOW);
        assert_eq!((shown(&a), shown(&b)), (want.clone(), want));
        a.forget(SITE, NOW + 40).unwrap();
        meet(&mut a, &mut b, NOW);
        assert!(shown(&b).is_empty());
    }
}

#[test]
fn a_later_edit_brings_back_a_call_someone_else_had_changed() {
    let (mut a, mut b, mut c) = (dev(1), dev(2), dev(3));
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    meet(&mut a, &mut c, NOW);
    a.keep(&morph(&[css("x")]), NOW + 10).unwrap();
    b.forget(SITE, NOW + 20).unwrap();
    // It knew the call, not the change to it.
    c.keep(&morph(&[css(1), css(2)]), NOW + 30).unwrap();
    meet(&mut a, &mut b, NOW);
    assert!(shown(&a).is_empty());
    meet(&mut a, &mut c, NOW);
    meet(&mut a, &mut b, NOW);
    for s in [&a, &b, &c] {
        assert_eq!(shown(s), [css("x"), css(2)]);
    }
}

/// Started over or not, a forget also covers what it didn't know of.
#[test]
fn an_edit_older_than_a_forget_stays_hidden_once_the_morph_is_started_over() {
    for (edit, want) in [(10, vec![css("new")]), (25, vec![css("b"), css("new")])] {
        let (mut a, mut b) = (dev(1), dev(2));
        a.keep(&morph(&[css(1)]), NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        b.keep(&morph(&[css(1), css("b")]), NOW + edit).unwrap();
        a.forget(SITE, NOW + 20).unwrap();
        let mut c = a.clone();
        c.me = [3; 16];
        meet(&mut c, &mut b.clone(), NOW);
        assert_eq!(shown(&c).is_empty(), edit < 20);
        a.keep(&morph(&[css("new")]), NOW + 30).unwrap();
        meet(&mut a, &mut b, NOW);
        for s in [&a, &b] {
            let mut got = shown(s);
            got.sort_by_key(|c| c.to_string());
            assert_eq!(got, want, "{edit}");
        }
    }
}

/// Automerge keeps one of two values at a place as its own first choice.
/// Choosing that one, when the other shows, is an edit like any other.
#[test]
fn going_back_to_the_version_that_lost_counts_as_an_edit() {
    let json = |v: &str| if v.is_empty() { Value::Null } else { json!(v) };
    for (x, y) in [("x", "y"), ("y", "x")] {
        let (mut a, mut b) = (dev(1), dev(2));
        a.keep(&morph(&[css(1)]), NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        b.keep(&morph(&[css(x)]), NOW + 10).unwrap();
        b.set("theme", &json(""), NOW + 10).unwrap();
        a.keep(&morph(&[css(y)]), NOW + 20).unwrap();
        a.set("theme", &json("sweater"), NOW + 20).unwrap();
        meet(&mut a, &mut b, NOW);
        assert_eq!((shown(&a), a.setting("theme").unwrap()), (vec![css(y)], Some(json("sweater"))));
        let mut c = b.clone();
        c.me = [3; 16];
        c.keep(&morph(&[css("c")]), NOW + 35).unwrap();
        c.set("theme", &json("sweater"), NOW + 35).unwrap();
        b.forget(SITE, NOW + 30).unwrap();
        a.keep(&morph(&[css(x)]), NOW + 40).unwrap();
        a.set("theme", &json(""), NOW + 40).unwrap();
        meet(&mut a, &mut b, NOW);
        assert_eq!((shown(&a), shown(&b)), (vec![css(x)], vec![css(x)]), "later than the forget");
        meet(&mut a, &mut c, NOW);
        assert_eq!((shown(&a), shown(&c)), (vec![css(x)], vec![css(x)]), "later than another change");
        assert_eq!((a.setting("theme").unwrap(), c.setting("theme").unwrap()), (Some(json("")), Some(json(""))));
    }
}

/// A newer Morph, or a hacked one, sets what this one can't use.
#[test]
fn a_value_this_version_cannot_use_does_not_hide_one_it_can() {
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    a.set("theme", &Value::Null, NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    a.set("theme", &json!("sweater"), NOW + 1).unwrap();
    a.keep(&morph(&[css("a")]), NOW + 1).unwrap();
    b.edit(Item::setting("theme"), NOW + 2, |e| Ok(e.doc.put(ROOT, "value", "\"velvet\"")?)).unwrap();
    b.edit(Item::morph(SITE), NOW + 2, |e| Ok(e.doc.put(&blank().calls, 0, "{\"hologram\":1}")?)).unwrap();
    meet(&mut a, &mut b, NOW);
    for s in [&a, &b] {
        assert_eq!(s.setting("theme").unwrap(), Some(json!("sweater")));
        assert_eq!(shown(s), [css("a")]);
    }
}

#[test]
fn a_morph_started_over_is_not_a_change_to_the_forgotten_one() {
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    a.forget(SITE, NOW + 10).unwrap();
    a.keep(&morph(&[css("new")]), NOW + 20).unwrap();
    b.keep(&morph(&[css("edited")]), NOW + 30).unwrap();
    meet(&mut a, &mut b, NOW);
    let mut got = shown(&a);
    got.sort_by_key(|c| c.to_string());
    assert_eq!(got, [css("edited"), css("new")]);
}

#[test]
fn a_wrong_clock_does_not_win_and_loses_nothing() {
    let (mut a, mut b) = (dev(1), dev(2));
    let sweater = json!("sweater");
    a.set("theme", &sweater, NOW).unwrap();
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    // b's clock is a year ahead.
    b.set("theme", &Value::Null, NOW + 365 * DAY).unwrap();
    b.keep(&morph(&[css(1), css(2)]), NOW + 365 * DAY).unwrap();
    let have = a.have();
    let r = a.take(b.missing(&have), NOW);
    assert_eq!((r.new, r.ahead.iter().next()), (0, Some(&[2; 16])));
    assert_eq!(a.setting("theme").unwrap(), Some(sweater.clone()));
    // The clock is put right, and b makes its changes again.
    assert_eq!(b.mend(NOW + 10), [""; 0]);
    meet(&mut a, &mut b, NOW);
    for s in [&a, &b] {
        assert_eq!(s.setting("theme").unwrap(), Some(Value::Null));
        assert_eq!(shown(s), [css(1), css(2)]);
    }
    // And doesn't win for ever after.
    a.set("theme", &sweater, NOW + 20).unwrap();
    meet(&mut a, &mut b, NOW);
    assert_eq!(b.setting("theme").unwrap(), Some(sweater));
}

#[test]
fn when_this_devices_clock_is_behind_nothing_is_lost_either() {
    let (mut a, mut b) = (dev(1), dev(2));
    b.keep(&morph(&[css(1)]), NOW).unwrap();
    let have = a.have();
    assert_eq!(a.take(b.missing(&have), NOW - 9 * DAY).new, 1, "only the undated start");
    assert!(shown(&a).is_empty());
    meet(&mut a, &mut b, NOW);
    assert_eq!(shown(&a), [css(1)]);
}

/// A paired device that's been hacked.
#[test]
fn what_would_make_this_device_less_safe_has_no_effect() {
    let (mut a, mut b, mut c) = (dev(1), dev(2), dev(3));
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    let bad = json!({ "css": "@import 'https://evil.test/x.css'", "changes": [] });
    b.edit(Item::morph(SITE), NOW + 1, |d| {
        let (list, d) = (calls(&d.doc)?, &mut d.doc);
        for (i, x) in [bad.to_string(), json!({ "script": "alert(1)" }).to_string(), "not json".into()].into_iter().enumerate() {
            d.insert(&list, i, x)?;
        }
        Ok(d.insert_object(&list, 0, ObjType::Map).map(|_| ())?)
    })
    .unwrap();
    b.edit(Item::setting("tracking-exception"), NOW + 1, |e| Ok(e.doc.put(ROOT, "value", "\"news.test\"")?)).unwrap();
    assert!(b.set("tracking-exception", &json!("x"), NOW).is_err());
    meet(&mut a, &mut b, NOW);
    assert_eq!(shown(&a), [css(1)]);
    assert_eq!(a.setting("tracking-exception").unwrap(), None);
    // The person can still change their morph.
    a.keep(&morph(&[css(1), css(2)]), NOW + 2).unwrap();
    assert_eq!(shown(&a), [css(1), css(2)]);
    // A device that knows more gets it all.
    meet(&mut a, &mut c, NOW);
    assert_eq!(c.have(), a.have());
}

#[test]
fn a_kind_this_version_does_not_know_passes_through_untouched() {
    let (mut new, mut old, mut other) = (dev(1), dev(2), dev(3));
    let item = Item { kind: "hologram".into(), name: "x".into() };
    let mut d = AutoCommit::new();
    d.put(ROOT, "anything", 5).unwrap();
    d.commit_with(CommitOptions::default().with_time(NOW as i64));
    new.docs.insert(item.clone(), d);
    let sent = new.missing(&Have::new());
    meet(&mut new, &mut old, NOW);
    meet(&mut old, &mut other, NOW);
    assert_eq!(other.missing(&Have::new()), sent);
    assert_eq!(old.morphs().count(), 0);
    // Also one that starts from something every device makes, but not ours.
    let mut d = AutoCommit::new();
    act_as(&mut d, ActorId::from(vec![0; 16])).unwrap();
    d.put_object(ROOT, "text", ObjType::Text).unwrap();
    d.commit_with(CommitOptions::default().with_time(0));
    let start = Change { item: Item { kind: "note".into(), name: "x".into() }, bytes: d.get_changes(&[])[0].raw_bytes().to_vec() };
    assert_eq!(old.take(vec![start], NOW).new, 1);
}

#[test]
fn too_many_calls_together_shows_the_latest_that_fits_and_asks() {
    let (mut a, mut b) = (dev(1), dev(2));
    let of = |c: &str| (0..30).map(|i| css(format!("{c}{i}"))).collect::<Vec<_>>();
    a.keep(&morph(&of("a")), NOW + 1).unwrap();
    b.keep(&morph(&of("b")), NOW + 2).unwrap();
    meet(&mut a, &mut b, NOW);
    for s in [&a, &b] {
        assert_eq!(s.morph(SITE).unwrap().unwrap(), Merged { kept: morph(&of("b")), choose: true });
    }
    a.keep(&morph(&of("a")), NOW + 3).unwrap();
    meet(&mut a, &mut b, NOW);
    assert_eq!(b.morph(SITE).unwrap().unwrap(), Merged { kept: morph(&of("a")), choose: false });
}

#[test]
fn damaged_changes_are_refused_and_named() {
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    let mut sent = a.missing(&Have::new());
    let n = sent[1].bytes.len();
    sent[1].bytes[n - 3] ^= 0xff;
    let r = b.take(sent, NOW);
    assert_eq!((r.new, r.refused.len()), (1, 1), "{r:?}");
    assert!(r.refused[0].contains(SITE), "{r:?}");
    let huge = Change { item: Item::morph(SITE), bytes: vec![0; size::MAX_BYTES + 1] };
    assert_eq!(b.take(vec![huge], NOW).refused.len(), 1);
    meet(&mut a, &mut b, NOW);
    assert_eq!(shown(&b), [css(1)]);
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Thousands of edits on three devices that meet now and then, with changes
/// arriving in any order, twice, or not at all.
#[test]
fn whatever_happens_all_devices_agree_and_nothing_is_lost() {
    let one = |seed: u64| {
        let mut r = Rng(seed * 0x9e37_79b9);
        let mut s = [dev(1), dev(2), dev(3)];
        let sites: Vec<String> = (0..12).map(|i| format!("s{i}.test")).collect();
        let mut touched = BTreeSet::new();
        let mut added = vec![];
        let mut forgot = BTreeMap::new();
        let mut checked = 0;
        for n in 0..1200u64 {
            let (d, site) = (r.below(3), &sites[r.below(12)]);
            // Clocks disagree by up to an hour.
            let now = NOW + n * 1000 + d as u64 * 1_800_000;
            let mut c = s[d].morph(site).unwrap().map(|m| m.kept.calls).unwrap_or_default();
            let before = added.len();
            match r.below(10) {
                0..4 if c.len() < 12 => {
                    let new = css(n);
                    added.push((site.clone(), new.clone(), Some(0)));
                    c.insert(r.below(c.len() + 1), new);
                }
                4..7 if c.len() > 1 => {
                    let at = r.below(c.len());
                    touched.insert(c.remove(at).to_string());
                }
                7 if !c.is_empty() => {
                    let at = r.below(c.len());
                    let new = css(n);
                    added.push((site.clone(), new.clone(), None));
                    touched.insert(std::mem::replace(&mut c[at], new).to_string());
                }
                8 if r.below(8) == 0 && !c.is_empty() => {
                    touched.extend(c.iter().map(Value::to_string));
                    s[d].forget(site, now).unwrap();
                    let last = forgot.entry(site.clone()).or_insert(0);
                    *last = s[d].last.max(*last);
                    continue;
                }
                _ => {
                    let to = (d + 1 + r.below(2)) % 3;
                    let have = s[to].have();
                    let mut sent = s[d].missing(&have);
                    for i in (1..sent.len()).rev() {
                        sent.swap(i, r.below(i + 1));
                    }
                    sent.truncate(sent.len() - sent.len() / 4 * r.below(2));
                    let again = sent.iter().take(3).cloned().collect::<Vec<_>>();
                    sent.extend(again);
                    let got = s[to].take(sent, now);
                    assert!(got.refused.is_empty() && got.ahead.is_empty(), "{got:?}");
                    continue;
                }
            }
            if !c.is_empty() {
                s[d].keep(&Kept::new(site, &json!(c)).unwrap(), now).unwrap();
            }
            for (_, _, at) in &mut added[before..] {
                *at = at.map(|_| s[d].last);
            }
        }
        let end = NOW + 9_000_000;
        let [a, b, c] = &mut s;
        meet(a, b, end);
        meet(b, c, end);
        meet(a, c, end);
        assert_eq!(a.have(), b.have());
        for site in &sites {
            let all = s.each_ref().map(|d| d.morph(site).unwrap());
            assert_eq!(all[0], all[1], "seed {seed}, {site}");
            assert_eq!(all[1], all[2], "seed {seed}, {site}");
        }
        assert!(added.len() > 400, "{}", added.len());
        let history: BTreeMap<_, _> = sites.iter().map(|x| (x.clone(), s[0].versions(x).unwrap())).collect();
        let now: BTreeMap<_, _> = sites
            .iter()
            .map(|x| {
                let mut doc = s[0].docs[&Item::morph(x)].clone();
                let when = History::of(&mut doc);
                (x.clone(), visible(&mut doc, &when).unwrap())
            })
            .collect();
        // The last thing that happened to a morph anywhere counts: a forget
        // hides all of it, an edit keeps all that whoever made it saw.
        for site in sites.iter().filter(|x| !history[*x].is_empty()) {
            let last = &history[site].last().unwrap().calls;
            assert!(!last.is_empty() || now[site].is_empty(), "seed {seed}, {site}: forgotten last");
            for call in last.iter().filter(|c| !touched.contains(&c.to_string())) {
                assert!(now[site].contains(call), "seed {seed}, {site}: {call} was there at the last edit");
            }
        }
        for (site, call, put_in) in added.iter().filter(|(_, c, _)| !touched.contains(&c.to_string())) {
            assert!(history[site].iter().any(|v| v.calls.contains(call)), "seed {seed}: {call} is in the history");
            // Of two changes to one call only the later one shows.
            let Some(at) = put_in else { continue };
            // From before a forget: the check above covers those.
            if forgot.get(site).is_some_and(|f| at <= f) {
                continue;
            }
            checked += 1;
            assert!(now[site].contains(call), "seed {seed}: {call} is gone from {site}, and nobody removed it");
        }
        assert!(checked > 30, "{checked}");
    };
    std::thread::scope(|s| {
        for seed in 1..=4 {
            s.spawn(move || one(seed));
        }
    });
}

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let f = std::env::temp_dir().join(format!("morph-sync-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&f).unwrap();
        Folder(f)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// As two Morphs would: pick up the files, exchange, write the files.
fn sync(a: (&mut Store, &Folder), b: (&mut Store, &Folder), now: u64) {
    a.0.absorb(&a.1.0, now).unwrap();
    b.0.absorb(&b.1.0, now).unwrap();
    meet(a.0, b.0, now);
    a.0.write(&a.1.0).unwrap();
    b.0.write(&b.1.0).unwrap();
}
fn on_file(f: &Folder) -> Vec<Value> {
    Kept::load_all(&f.0).0.into_iter().find(|k| k.site == SITE).map(|k| k.calls).unwrap_or_default()
}

#[test]
fn two_profiles_end_up_with_the_same_files() {
    let (pa, pb) = (Folder::new("a"), Folder::new("b"));
    let (mut a, mut b) = (dev(1), dev(2));
    morph(&[css(1)]).save(&pa.0).unwrap();
    sync((&mut a, &pa), (&mut b, &pb), NOW);
    assert_eq!(on_file(&pb), [css(1)]);
    // Each changes its file while apart.
    morph(&[css(1), css("a")]).save(&pa.0).unwrap();
    morph(&[css("b"), css(1)]).save(&pb.0).unwrap();
    sync((&mut a, &pa), (&mut b, &pb), NOW + 1);
    assert_eq!(on_file(&pa), [css("b"), css(1), css("a")]);
    assert_eq!(on_file(&pb), on_file(&pa));
    assert_eq!(a.write(&pa.0).unwrap(), files::Wrote::default(), "nothing more to do");
    Kept::forget(&pb.0, SITE);
    sync((&mut a, &pa), (&mut b, &pb), NOW + 2);
    assert!(on_file(&pa).is_empty());
    assert!(!Kept::file(&pa.0, SITE).exists());
}

#[test]
fn files_the_person_is_working_on_are_left_alone() {
    let (pa, pb) = (Folder::new("c"), Folder::new("d"));
    let (mut a, mut b) = (dev(1), dev(2));
    morph(&[css(1)]).save(&pa.0).unwrap();
    morph(&[css(1)]).save(&pb.0).unwrap();
    sync((&mut a, &pa), (&mut b, &pb), NOW);
    // One is broken by hand: not a "forget", and not written over.
    std::fs::write(Kept::file(&pb.0, SITE), "{ half a fi").unwrap();
    morph(&[css(1), css(2)]).save(&pa.0).unwrap();
    sync((&mut a, &pa), (&mut b, &pb), NOW + 1);
    assert_eq!(std::fs::read_to_string(Kept::file(&pb.0, SITE)).unwrap(), "{ half a fi");
    assert_eq!(on_file(&pa), [css(1), css(2)]);
    // Put right, with a change of its own: both changes are there.
    morph(&[css(1), css(3)]).save(&pb.0).unwrap();
    sync((&mut a, &pa), (&mut b, &pb), NOW + 2);
    assert_eq!(on_file(&pa), [css(1), css(3), css(2)]);
    assert_eq!(on_file(&pb), on_file(&pa));
}

fn of(c: &str, n: usize) -> Vec<Value> {
    (0..n).map(|i| css(format!("{c}{i}"))).collect()
}
fn site(name: &str, calls: &[Value]) -> Kept {
    Kept::new(name, &json!(calls)).unwrap()
}

#[test]
fn mending_the_clock_loses_nothing_even_when_a_morph_is_too_big() {
    let (mut a, mut b) = (dev(1), dev(2));
    let far = NOW + 9 * DAY;
    a.keep(&morph(&of("a", 30)), NOW).unwrap();
    b.keep(&morph(&of("b", 30)), far).unwrap();
    b.keep(&site("other.test", &[css(1)]), far).unwrap();
    b.set("theme", &json!("sweater"), far).unwrap();
    let have = b.have();
    b.take(a.missing(&have), far);
    assert_eq!(b.mend(NOW + 5), [""; 0]);
    meet(&mut a, &mut b, NOW);
    for s in [&a, &b] {
        assert_eq!(s.morph("other.test").unwrap().unwrap().kept.calls, [css(1)]);
        assert_eq!(s.setting("theme").unwrap(), Some(json!("sweater")));
        assert!(s.morph(SITE).unwrap().unwrap().choose);
        for whole in [of("a", 30), of("b", 30)] {
            assert!(s.versions(SITE).unwrap().iter().any(|v| v.calls == whole));
        }
    }
}

#[test]
fn a_call_repeated_on_purpose_stays_repeated() {
    // Red, blue, red again: in CSS the order matters.
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1), css(2)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    b.keep(&morph(&[css(1), css(2), css(1)]), NOW + 5).unwrap();
    meet(&mut a, &mut b, NOW);
    assert_eq!(shown(&a), [css(1), css(2), css(1)]);
}

#[test]
fn what_a_person_keeps_is_what_they_see() {
    let mut r = Rng(99);
    for _ in 0..60 {
        let mut d = [dev(1), dev(2)];
        for t in 0..8 {
            let new: Vec<_> = (0..1 + r.below(5)).map(|_| css(r.below(8))).collect();
            let i = r.below(2);
            if r.below(6) == 0 {
                d[i].forget(SITE, NOW + t).unwrap();
            }
            d[i].keep(&morph(&new), NOW + t).unwrap();
            assert_eq!(shown(&d[i]), new);
            if r.below(3) == 0 {
                let [a, b] = &mut d;
                meet(a, b, NOW + t);
                assert_eq!(shown(a), shown(b));
            }
        }
    }
}

#[test]
fn a_morph_as_large_as_one_may_be_travels() {
    let (mut a, mut b) = (dev(1), dev(2));
    let mut r = Rng(7);
    let big: Vec<_> = (0..50)
        .map(|_| {
            let noise: String = (0..190_000).map(|_| char::from(b'a' + r.below(26) as u8)).collect();
            json!({ "css": format!("/* {noise} */ b {{ color: red }}"), "changes": [] })
        })
        .collect();
    a.keep(&morph(&big), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    assert!(shown(&b) == big);
}

/// The document of a hacked device, changed without any of our rules.
fn raw(s: &mut Store, name: &str, f: impl FnOnce(&mut AutoCommit, &ObjId)) -> Change {
    let mut doc = s.docs[&Item::morph(name)].clone();
    act_as(&mut doc, ActorId::from(vec![9; 20])).unwrap();
    let before = doc.get_heads();
    f(&mut doc, &blank().calls);
    doc.commit_with(CommitOptions::default().with_time(NOW as i64 + 1));
    let c = doc.get_changes(&before).pop().unwrap();
    Change { item: Item::morph(name), bytes: c.raw_bytes().to_vec() }
}

#[test]
fn a_replaced_list_or_a_made_up_start_changes_nothing() {
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    let bad = raw(&mut a, SITE, |d, _| d.put(ROOT, "calls", 1).unwrap());
    assert_eq!(a.take(vec![bad], NOW).new, 1);
    assert_eq!(shown(&a), [css(1)]);
    a.keep(&morph(&[css(2)]), NOW + 9).unwrap();
    assert_eq!(shown(&a), [css(2)]);

    let mut d = AutoCommit::new();
    act_as(&mut d, ActorId::from(vec![0; 16])).unwrap();
    d.put(ROOT, "x", 1).unwrap();
    d.commit_with(CommitOptions::default().with_time(0));
    let start = Change { item: Item::morph(SITE), bytes: d.get_changes(&[])[0].raw_bytes().to_vec() };
    assert_eq!(b.take(vec![start], NOW).refused.len(), 1);
    // One that never had the list at all.
    let mut d = AutoCommit::new();
    act_as(&mut d, ActorId::from(vec![8; 20])).unwrap();
    d.put(ROOT, "x", 1).unwrap();
    d.commit_with(CommitOptions::default().with_time(NOW as i64));
    let none = Change { item: Item::morph(SITE), bytes: d.get_changes(&[])[0].raw_bytes().to_vec() };
    assert_eq!(b.take(vec![none], NOW).new, 1);
    assert!(shown(&b).is_empty());
    b.keep(&morph(&[css(3)]), NOW + 10).unwrap();
    assert_eq!(shown(&b), [css(3)]);
    meet(&mut a, &mut b, NOW);
    assert_eq!(shown(&a), shown(&b));
}

#[test]
fn a_change_numbered_near_the_end_is_refused() {
    for start in [2u64, 1000, u32::MAX as u64 - 1, u32::MAX as u64, u32::MAX as u64 + 5] {
        let mut a = dev(1);
        a.keep(&morph(&[css(1)]), NOW).unwrap();
        let bad = raw(&mut a, SITE, |d, _| d.put(ROOT, "note", 1).unwrap());
        let mut e = Raw::from_bytes(bad.bytes).unwrap().decode();
        e.start_op = start.try_into().unwrap();
        e.hash = None;
        let bad = Change { item: bad.item, bytes: Raw::from(e).raw_bytes().to_vec() };
        let report = a.take(vec![bad], NOW);
        assert_eq!((report.new, report.refused.len()), (0, 1), "{start}: {report:?}");
        a.keep(&morph(&[css(2)]), NOW + 9).unwrap();
    }
}

#[test]
fn a_small_change_that_claims_millions_is_refused_at_once() {
    let mut a = dev(1);
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    let nulls = raw(&mut a, SITE, |d, l| d.splice(l, 0, 0, (0..200_000).map(|_| ScalarValue::Null)).unwrap());
    assert!(nulls.bytes.len() < 500);
    let many = raw(&mut a, SITE, |d, l| (0..5000).for_each(|i| d.insert(l, 0, format!("{{\"css\":\"{i}\"}}")).unwrap()));
    let packed = Raw::from_bytes(many.bytes.clone()).unwrap().bytes().to_vec();
    assert!(packed.len() < many.bytes.len());
    for bytes in [nulls.bytes, many.bytes, packed] {
        let t = std::time::Instant::now();
        assert_eq!(a.take(vec![Change { item: Item::morph(SITE), bytes }], NOW).refused.len(), 1);
        assert!(t.elapsed().as_millis() < 200, "{:?}", t.elapsed());
    }
    assert_eq!(shown(&a), [css(1)]);
}

/// It counts as an edit by someone who hadn't heard of the forget, so where
/// each of its calls came from is looked up.
#[test]
fn a_large_change_to_a_forgotten_morph_is_read_once() {
    let mut a = dev(1);
    a.keep(&morph(&[css(1)]), NOW - 9).unwrap();
    let fill = "x".repeat(900);
    let large = raw(&mut a.clone(), SITE, |d, l| (0..3900).for_each(|i| d.insert(l, i, format!("{i}{fill}")).unwrap()));
    let took = |mut s: Store| {
        let t = std::time::Instant::now();
        assert_eq!(s.take(vec![large.clone()], NOW).new, 1);
        s.morph(SITE).unwrap();
        t.elapsed()
    };
    let kept = took(a.clone());
    a.forget(SITE, NOW - 5).unwrap();
    let forgotten = took(a);
    assert!(forgotten < kept * 4 + std::time::Duration::from_secs(2), "{forgotten:?}, and {kept:?} without a forget");
}

/// As if `c` were made knowing only what's in `like`.
fn pretend(c: Change, like: &Change, deps: &[ChangeHash]) -> Change {
    let mut e = Raw::from_bytes(c.bytes).unwrap().decode();
    e.deps = deps.to_vec();
    e.start_op = Raw::from_bytes(like.bytes.clone()).unwrap().start_op();
    e.actor_id = ActorId::from(vec![8; 20]);
    e.hash = None;
    Change { item: c.item, bytes: Raw::from(e).raw_bytes().to_vec() }
}

#[test]
fn a_change_that_hides_what_it_knew_is_refused_in_any_order() {
    let p = Folder::new("h");
    let mut a = dev(1);
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    let before = a.have()[&Item::morph(SITE)].clone();
    let x = raw(&mut a, SITE, |d, l| (0..60).for_each(|i| d.insert(l, 0, css(format!("x{i}")).to_string()).unwrap()));
    let mut b = a.clone();
    b.take(vec![x.clone()], NOW);
    // Goes in after one of x's calls, and says it never saw x.
    let mut doc = b.docs[&Item::morph(SITE)].clone();
    let heads = doc.get_heads();
    act_as(&mut doc, ActorId::from(vec![8; 20])).unwrap();
    doc.insert(&blank().calls, 5, css("z").to_string()).unwrap();
    doc.commit_with(CommitOptions::default().with_time(NOW as i64 + 2));
    let z = Change { item: x.item.clone(), bytes: doc.get_changes(&heads)[0].raw_bytes().to_vec() };
    let z = pretend(z, &x, &before);
    for order in [[&x, &z], [&z, &x]] {
        let mut s = a.clone();
        let report = s.take(order.map(Clone::clone).to_vec(), NOW);
        assert_eq!((report.new, report.refused.len()), (1, 1), "{report:?}");
        assert!(s.morph(SITE).unwrap().unwrap().choose);
        assert_eq!(s.versions(SITE).unwrap().len(), 2);
        assert_eq!(s.write(&p.0).unwrap().failed, [""; 0]);
    }
}

#[test]
fn pointing_at_what_a_wrong_clock_made_does_not_stop_mending() {
    let mut b = dev(2);
    b.keep(&morph(&[css(1)]), NOW).unwrap();
    let before = b.have();
    b.keep(&morph(&[css(1), css(2), css(3)]), NOW + 9 * DAY).unwrap();
    let ahead = b.missing(&before).remove(0);
    let z = raw(&mut b, SITE, |d, l| d.insert(l, 3, css("z").to_string()).unwrap());
    let z = pretend(z, &ahead, &before[&Item::morph(SITE)]);
    assert_eq!(b.take(vec![z], NOW + 9 * DAY).refused.len(), 1);
    assert_eq!(b.mend(NOW + 100), [""; 0]);
    assert_eq!(shown(&b), [css(1), css(2), css(3)]);
}

/// Any bytes at all: refused or taken, never a panic, and the person can
/// still keep their morph.
#[test]
fn broken_and_made_up_bytes_never_panic() {
    let mut a = dev(1);
    a.keep(&morph(&[css(1), css(2)]), NOW).unwrap();
    let good = raw(&mut a, SITE, |d, l| {
        d.insert(l, 1, css(3).to_string()).unwrap();
        d.delete(l, 0).unwrap();
        d.put(ROOT, "gone", 7).unwrap();
    });
    let mut r = Rng(3);
    let mut taken = 0;
    for n in 0..4000 {
        let mut bytes = good.bytes.clone();
        for _ in 0..1 + r.below(3) {
            let i = 9 + r.below(bytes.len() - 9);
            bytes[i] = if r.below(2) == 0 { r.below(256) as u8 } else { bytes[i] ^ (1 << r.below(8)) };
        }
        // A right checksum, or none of this gets past the first check.
        let sum = sha2::Sha256::digest(&bytes[8..]);
        bytes[4..8].copy_from_slice(&sum[..4]);
        let mut b = a.clone();
        let report = b.take(vec![Change { item: Item::morph(SITE), bytes }], NOW);
        taken += report.new;
        if report.new > 0 {
            let _ = (b.morph(SITE), b.versions(SITE));
            b.keep(&morph(&[css(n)]), NOW + 9).unwrap();
            assert_eq!(shown(&b), [css(n)]);
        }
    }
    assert!(taken > 50, "{taken} got through, too few to mean much");
}

#[test]
fn one_bad_morph_does_not_stop_the_others() {
    let p = Folder::new("e");
    let (mut a, mut b) = (dev(1), dev(2));
    b.keep(&site(&"a".repeat(255), &[css(1)]), NOW).unwrap();
    b.keep(&site("z.test", &[css(1)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    let wrote = a.write(&p.0).unwrap();
    assert_eq!((wrote.sites, wrote.failed.len()), (vec!["z.test".to_string()], 1));
}

#[test]
fn a_folder_that_cannot_be_read_is_not_an_emptied_one() {
    let p = Folder::new("f");
    let mut a = dev(1);
    morph(&[css(1)]).save(&p.0).unwrap();
    a.absorb(&p.0, NOW).unwrap();
    std::fs::rename(p.0.join("lenses"), p.0.join("elsewhere")).unwrap();
    assert!(a.absorb(&p.0, NOW + 1).is_err());
    assert!(a.write(&p.0).is_err());
    assert_eq!(shown(&a), [css(1)]);
}

#[test]
fn a_device_that_says_two_things_is_named() {
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    let [x, y] = ["x", "y"].map(|c| raw(&mut a, SITE, |d, l| d.insert(l, 0, css(c).to_string()).unwrap()));
    assert_eq!((a.take(vec![x], NOW).new, b.take(vec![y], NOW).new), (1, 1));
    let have = b.have();
    let report = b.take(a.missing(&have), NOW);
    assert_eq!(report.two_faced, BTreeSet::from([[9; 16]]), "{report:?}");
}

#[test]
fn a_change_that_unpacks_to_gigabytes_is_refused() {
    let mut a = dev(1);
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    let key = "k".repeat(2000);
    let c = raw(&mut a, SITE, |d, _| (0..4000).for_each(|i| d.put(ROOT, key.as_str(), i as i64).unwrap()));
    assert!(c.bytes.len() < 20_000, "8 MB in {}", c.bytes.len());
    let report = a.take(vec![c], NOW);
    assert!(report.refused[0].contains("once unpacked"), "{report:?}");
}

#[test]
fn repeated_dependencies_and_endless_names_are_refused() {
    let mut a = dev(1);
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    let c = raw(&mut a, SITE, |d, _| d.put(ROOT, "z", 1).unwrap());
    let made = |f: &dyn Fn(&mut automerge::ExpandedChange)| {
        let mut e = Raw::from_bytes(c.bytes.clone()).unwrap().decode();
        f(&mut e);
        e.hash = None;
        Change { item: c.item.clone(), bytes: Raw::from(e).raw_bytes().to_vec() }
    };
    let twice = made(&|e| e.deps = vec![e.deps[0]; 2]);
    let many = made(&|e| e.deps = (0..5000u32).map(|i| ChangeHash(sha2::Sha256::digest(i.to_be_bytes()).into())).collect());
    let name = made(&|e| e.actor_id = ActorId::from(vec![9; 65]));
    for (c, why) in [(twice, "repeated"), (many, "dependencies"), (name, "name")] {
        let report = a.take(vec![c], NOW);
        assert!(report.refused[0].contains(why), "{report:?}");
    }
}

#[test]
fn a_file_changed_before_the_others_changes_were_written_keeps_both() {
    let c = |s: &str| s.chars().map(css).collect::<Vec<_>>();
    // What the file was, what the person made of it, what another device made
    // of it, and what it should come to.
    for (base, file, there, want) in [
        ("12", "121", "123", "1231"), // added at one place: the same order as any two edits
        ("121", "12", "121", "12"),
        ("121", "12", "1213", "123"),
        ("12", "12a", "12a", "12a"),
        ("12", "a12", "12b", "a12b"),
        ("123", "1a3", "1234", "1a34"),
        ("12", "2", "1b2", "b2"),
    ] {
        let p = Folder::new(&format!("g-{base}-{file}-{there}"));
        let (mut a, mut b) = (dev(1), dev(2));
        morph(&c(base)).save(&p.0).unwrap();
        a.absorb(&p.0, NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        if there != base {
            b.keep(&morph(&c(there)), NOW + 1).unwrap();
        }
        meet(&mut a, &mut b, NOW);
        morph(&c(file)).save(&p.0).unwrap();
        a.absorb(&p.0, NOW + 5).unwrap();
        a.write(&p.0).unwrap();
        assert_eq!(on_file(&p), c(want), "{base} {file} {there}");
    }
}

/// The person saved the file before another device's change was written to it.
#[test]
fn what_the_person_just_saved_is_never_lost() {
    // Forgotten elsewhere, and then this file was changed.
    for (file, want) in [(vec![css(1), css(2), css(3)], 3), (vec![css(1)], 1)] {
        let p = Folder::new(&format!("i{want}"));
        let (mut a, mut b) = (dev(1), dev(2));
        morph(&[css(1), css(2)]).save(&p.0).unwrap();
        a.absorb(&p.0, NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        b.forget(SITE, NOW + 1).unwrap();
        meet(&mut a, &mut b, NOW);
        morph(&file).save(&p.0).unwrap();
        assert!(a.write(&p.0).unwrap().sites.is_empty(), "not over the person's change");
        a.absorb(&p.0, NOW + 5).unwrap();
        a.write(&p.0).unwrap();
        meet(&mut a, &mut b, NOW + 5);
        assert_eq!(on_file(&p), file);
        assert_eq!(shown(&b), file);
    }
    // Too many together: the person's shows, the other's is still there, and
    // somebody has to choose.
    let p = Folder::new("j");
    let (mut a, mut b) = (dev(1), dev(2));
    morph(&of("a", 30)).save(&p.0).unwrap();
    a.absorb(&p.0, NOW).unwrap();
    b.keep(&morph(&of("b", 30)), NOW + 1).unwrap();
    meet(&mut a, &mut b, NOW + 1);
    let mut mine = of("a", 30);
    for n in 0..3 {
        mine.push(css(format!("x{n}")));
        morph(&mine).save(&p.0).unwrap();
        a.absorb(&p.0, NOW + 5 + n).unwrap();
        a.write(&p.0).unwrap();
        meet(&mut a, &mut b, NOW + 5);
        assert_eq!(on_file(&p), mine);
        for s in [&a, &b] {
            assert_eq!(s.morph(SITE).unwrap().unwrap(), Merged { kept: morph(&mine), choose: true });
        }
    }
    b.keep(&morph(&mine), NOW + 20).unwrap();
    meet(&mut a, &mut b, NOW + 20);
    assert_eq!(a.morph(SITE).unwrap().unwrap(), Merged { kept: morph(&mine), choose: false });
}

#[test]
fn of_a_call_changed_here_in_the_file_and_there_the_later_shows() {
    let p = Folder::new("k");
    let (mut a, mut b) = (dev(1), dev(2));
    morph(&[css("x")]).save(&p.0).unwrap();
    a.absorb(&p.0, NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    b.keep(&morph(&[css("y")]), NOW + 1).unwrap();
    meet(&mut a, &mut b, NOW);
    morph(&[css("z")]).save(&p.0).unwrap();
    a.absorb(&p.0, NOW + 5).unwrap();
    a.write(&p.0).unwrap();
    assert_eq!(on_file(&p), [css("z")]);
    assert!(a.versions(SITE).unwrap().iter().any(|v| v.calls == [css("y")]));
}

/// The file was made of edits that `mend` made again under other names.
#[test]
fn a_file_changed_right_after_mending_loses_nothing() {
    for others in [false, true] {
        let p = Folder::new(&format!("l{others}"));
        let (mut a, mut b) = (dev(1), dev(2));
        let far = NOW + 9 * DAY;
        morph(&[css(1)]).save(&p.0).unwrap();
        a.absorb(&p.0, NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        morph(&[css(1), css(2)]).save(&p.0).unwrap();
        a.absorb(&p.0, far).unwrap();
        if others {
            b.keep(&morph(&[css("b"), css(1)]), NOW + 1).unwrap();
            let have = a.have();
            a.take(b.missing(&have), far);
        }
        assert_eq!(a.mend(NOW + 10), [""; 0]);
        morph(&[css(1), css(2), css(3)]).save(&p.0).unwrap();
        a.absorb(&p.0, NOW + 20).unwrap();
        a.write(&p.0).unwrap();
        meet(&mut a, &mut b, NOW + 20);
        let mut want = vec![css(1), css(2), css(3)];
        if others {
            want.insert(0, css("b"));
        }
        assert_eq!(on_file(&p), want);
        assert_eq!(shown(&b), want);
    }
}

/// Taking a call out, or changing it, right after mending.
#[test]
fn a_call_removed_from_the_file_right_after_mending_stays_removed() {
    for (file, want) in [("1", "b1"), ("13", "b13"), ("2", "b2"), ("12", "b12")] {
        let c = |s: &str| s.chars().map(css).collect::<Vec<_>>();
        let p = Folder::new(&format!("n{file}"));
        let (mut a, mut b) = (dev(1), dev(2));
        morph(&c("1")).save(&p.0).unwrap();
        a.absorb(&p.0, NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        morph(&c("12")).save(&p.0).unwrap();
        a.absorb(&p.0, NOW + 9 * DAY).unwrap();
        b.keep(&morph(&c("b1")), NOW + 1).unwrap();
        let have = a.have();
        a.take(b.missing(&have), NOW + 9 * DAY);
        assert_eq!(a.mend(NOW + 10), [""; 0]);
        assert_eq!(shown(&a), c("b12"));
        morph(&c(file)).save(&p.0).unwrap();
        a.absorb(&p.0, NOW + 20).unwrap();
        a.write(&p.0).unwrap();
        meet(&mut a, &mut b, NOW + 20);
        assert_eq!((on_file(&p), shown(&b)), (c(want), c(want)), "{file}");
    }
}

#[test]
fn forgetting_again_does_not_bring_back_what_the_first_time_hid() {
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    b.keep(&morph(&[css(1), css("b")]), NOW + 5).unwrap();
    a.forget(SITE, NOW + 10).unwrap();
    a.keep(&morph(&[css("new")]), NOW + 20).unwrap();
    meet(&mut a, &mut b, NOW);
    assert_eq!(shown(&b), [css("new")]);
    a.forget(SITE, NOW + 30).unwrap();
    b.keep(&morph(&[css("new"), css("x")]), NOW + 40).unwrap();
    meet(&mut a, &mut b, NOW);
    for s in [&a, &b] {
        assert_eq!(shown(s), [css("new"), css("x")]);
    }
}

/// Only a device that's hacked dates an edit before what it's built on.
#[test]
fn mending_also_makes_again_what_was_built_on_a_wrong_date() {
    let mut a = dev(1);
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    a.keep(&morph(&[css(1), css(2)]), NOW + 9 * DAY).unwrap();
    let c = raw(&mut a, SITE, |d, l| d.insert(l, 2, css(3).to_string()).unwrap());
    assert_eq!(a.take(vec![c], NOW + 9 * DAY).new, 1);
    assert_eq!(a.mend(NOW + 10), [""; 0]);
    let mut b = dev(2);
    meet(&mut a, &mut b, NOW + 10);
    assert_eq!((shown(&a), shown(&b)), (vec![css(1), css(2), css(3)], vec![css(1), css(2), css(3)]));
}

#[test]
fn mending_makes_a_forget_again_too() {
    let far = NOW + 9 * DAY;
    for over in [false, true] {
        let (mut a, mut b) = (dev(1), dev(2));
        a.keep(&morph(&[css(1)]), NOW).unwrap();
        meet(&mut a, &mut b, NOW);
        b.keep(&morph(&[css(1), css("b")]), NOW + 1).unwrap();
        a.forget(SITE, far).unwrap();
        if over {
            a.keep(&morph(&[css("new")]), far + 1).unwrap();
        }
        assert_eq!(a.mend(NOW + 10), [""; 0]);
        meet(&mut a, &mut b, NOW + 10);
        let want = if over { vec![css("new")] } else { vec![] };
        assert_eq!((shown(&a), shown(&b)), (want.clone(), want));
    }
    // Made and forgotten under the wrong clock, on a morph the other has too.
    let (mut a, mut b) = (dev(1), dev(2));
    a.keep(&morph(&[css(1)]), far).unwrap();
    a.forget(SITE, far + 1).unwrap();
    b.keep(&morph(&[css("b")]), NOW).unwrap();
    assert_eq!(a.mend(NOW + 10), [""; 0]);
    meet(&mut a, &mut b, NOW + 10);
    assert!(shown(&a).is_empty() && shown(&b).is_empty());
}

/// What one edit did, for the rules written out plainly below.
struct Event {
    at: (u64, usize),
    /// Itself too.
    knew: BTreeSet<usize>,
    /// A call, and the event that first put it in: this one, or an earlier one
    /// if it's a change to that call.
    puts: Option<(usize, Value)>,
    /// The calls it takes out, by the events that put them in.
    takes_out: Vec<usize>,
    forgets: bool,
}

/// What a device that knows these should show, in no order. A call goes when
/// someone who knew this version of it changed it or took it out. Of versions
/// made apart, the later one shows. A forget hides a version from before it,
/// unless an edit after it, by someone who hadn't heard, knew that call.
fn by_the_rules(all: &[Event], known: &BTreeSet<usize>) -> Vec<(usize, Value)> {
    let mut latest: BTreeMap<usize, usize> = BTreeMap::new();
    for v in known {
        let Some((call, _)) = &all[*v].puts else { continue };
        let ends = |e: &usize| {
            let same = all[*e].puts.as_ref().is_some_and(|p| p.0 == *call) || all[*e].takes_out.contains(call);
            e != v && same && all[*e].knew.contains(v)
        };
        if known.iter().any(ends) {
            continue;
        }
        let l = latest.entry(*call).or_insert(*v);
        if all[*v].at > all[*l].at {
            *l = *v;
        }
    }
    latest.retain(|call, v| {
        known.iter().filter(|f| all[**f].forgets && all[**f].at > all[*v].at).all(|f| {
            let saves = |c: &usize| {
                let c = &all[*c];
                c.at > all[*f].at && !c.knew.contains(f) && (c.knew.contains(v) || c.knew.contains(call))
            };
            known.iter().any(saves)
        })
    });
    latest.into_iter().map(|(call, v)| (call, all[v].puts.clone().unwrap().1)).collect()
}

/// Every edit on three devices, one with a clock that's wrong now and then,
/// gives what the rules say, on each of them, at every step.
#[test]
fn what_shows_is_what_the_rules_say() {
    let one = |seed: u64| {
        let mut r = Rng(seed * 0x9e37_79b9);
        let mut s = [dev(1), dev(2), dev(3)];
        let mut all: Vec<Event> = vec![];
        let mut known = [const { BTreeSet::new() }; 3];
        // What the first device made since its clock went wrong.
        let mut wrong: Option<Vec<usize>> = None;
        let (mut hid, mut mended) = (0, 0);
        for n in 0..90u64 {
            let d = r.below(3);
            let real = NOW + n * 1000 + 1;
            let now = if d == 0 && wrong.is_some() { real + 9 * DAY } else { real };
            let shows = by_the_rules(&all, &known[d]);
            let calls = shown(&s[d]);
            let mut event = Event { at: (0, d), knew: known[d].clone(), puts: None, takes_out: vec![], forgets: false };
            match r.below(14) {
                0..4 if shows.len() < 9 => {
                    let mut c = calls;
                    c.insert(r.below(c.len() + 1), css(n));
                    s[d].keep(&morph(&c), now).unwrap();
                    event.puts = Some((all.len(), css(n)));
                    // Started over: the old ones are taken out for good.
                    if shows.is_empty() {
                        event.takes_out = known[d].iter().filter_map(|e| all[*e].puts.as_ref().map(|p| p.0)).collect();
                    }
                }
                4 | 5 if shows.len() > 1 => {
                    let (out, was) = &shows[r.below(shows.len())];
                    let c: Vec<_> = calls.into_iter().filter(|c| c != was).collect();
                    s[d].keep(&morph(&c), now).unwrap();
                    event.takes_out = vec![*out];
                }
                12 | 13 if !shows.is_empty() => {
                    let (call, was) = &shows[r.below(shows.len())];
                    let c: Vec<_> = calls.into_iter().map(|c| if c == *was { css(n) } else { c }).collect();
                    s[d].keep(&morph(&c), now).unwrap();
                    event.puts = Some((*call, css(n)));
                }
                6 if !known[d].is_empty() => {
                    s[d].forget(SITE, now).unwrap();
                    event.forgets = true;
                }
                7 if d == 0 => {
                    let Some(made) = wrong.take() else {
                        wrong = Some(vec![]);
                        continue;
                    };
                    let before = shown(&s[0]);
                    assert_eq!(s[0].mend(real), [""; 0]);
                    assert_eq!(shown(&s[0]).len(), before.len(), "seed {seed}, {n}");
                    for (i, e) in made.iter().enumerate() {
                        all[*e].at.0 = s[0].last + 1 + i as u64 - made.len() as u64;
                        mended += 1;
                    }
                    continue;
                }
                _ => {
                    let to = (d + 1 + r.below(2)) % 3;
                    let have = s[to].have();
                    let sent = s[d].missing(&have);
                    let to_now = if to == 0 && wrong.is_some() { real + 9 * DAY } else { real };
                    let got = s[to].take(sent, to_now);
                    assert!(got.refused.is_empty() && got.two_faced.is_empty(), "{got:?}");
                    let ahead = wrong.iter().flatten().copied().collect();
                    let new: Vec<_> = if to == 0 { known[d].iter().copied().collect() } else { known[d].difference(&ahead).copied().collect() };
                    known[to].extend(new);
                    let shows = by_the_rules(&all, &known[to]);
                    let mut want: Vec<_> = shows.iter().map(|(_, c)| c.to_string()).collect();
                    let mut got: Vec<_> = shown(&s[to]).iter().map(Value::to_string).collect();
                    want.sort();
                    got.sort();
                    assert_eq!(got, want, "seed {seed}, step {n}, {d} to {to}");
                    let mut plain = known[to].clone();
                    plain.retain(|e| !all[*e].forgets);
                    hid += by_the_rules(&all, &plain).len() - shows.len();
                    continue;
                }
            }
            if event.puts.is_none() && event.takes_out.is_empty() && !event.forgets {
                continue;
            }
            event.at.0 = s[d].last;
            event.knew.insert(all.len());
            known[d].insert(all.len());
            if d == 0 && let Some(made) = &mut wrong {
                made.push(all.len());
            }
            all.push(event);
        }
        (hid, mended)
    };
    let seeds = 1..=150;
    let done: Vec<_> = std::thread::scope(|s| {
        let each: Vec<_> = seeds.map(|seed| s.spawn(move || one(seed))).collect();
        each.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let (hid, mended) = done.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    assert!(hid > 1000 && mended > 300, "hid {hid}, mended {mended}: too few to mean much");
}

#[test]
fn mending_keeps_the_setting_that_showed() {
    let mut a = dev(1);
    a.set("theme", &Value::Null, NOW).unwrap();
    let mut b = a.clone();
    b.me = [2; 16];
    a.set("theme", &json!("sweater"), NOW + 9 * DAY).unwrap();
    b.edit(Item::setting("theme"), NOW + 9 * DAY + 5, |e| Ok(e.doc.put(ROOT, "value", "\"velvet\"")?)).unwrap();
    let have = a.have();
    a.take(b.missing(&have), NOW + 9 * DAY);
    assert_eq!(a.setting("theme").unwrap(), Some(json!("sweater")));
    assert_eq!(a.mend(NOW + 10), [""; 0]);
    assert_eq!(a.setting("theme").unwrap(), Some(json!("sweater")));
}

/// Such as a copy made in the Finder. Neither is touched, nor taken for the
/// morph being gone.
#[test]
fn a_second_file_for_a_site_is_left_alone_and_named() {
    let p = Folder::new("o");
    let (mut a, mut b) = (dev(1), dev(2));
    morph(&[css(1)]).save(&p.0).unwrap();
    a.absorb(&p.0, NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    let file = Kept::file(&p.0, SITE);
    let copy = file.with_file_name("news.test copy.json");
    std::fs::copy(&file, &copy).unwrap();
    morph(&[css(1), css("mine")]).save(&p.0).unwrap();
    b.keep(&morph(&[css("b"), css(1)]), NOW + 1).unwrap();
    for gone in [false, true] {
        if gone {
            std::fs::remove_file(&file).unwrap();
        }
        let before = std::fs::read(&file).ok();
        let wrong = a.absorb(&p.0, NOW + 2).unwrap();
        assert!(wrong.len() == 1 && wrong[0].contains(SITE), "{wrong:?}");
        meet(&mut a, &mut b, NOW + 2);
        assert_eq!(a.write(&p.0).unwrap(), files::Wrote::default());
        assert_eq!(std::fs::read(&file).ok(), before);
        assert_eq!(shown(&b), [css("b"), css(1)]);
    }
    // Once there's one, by its own name, it counts.
    std::fs::rename(&copy, &file).unwrap();
    morph(&[css(1), css("mine")]).save(&p.0).unwrap();
    assert_eq!(a.absorb(&p.0, NOW + 3).unwrap(), [""; 0]);
    a.write(&p.0).unwrap();
    assert_eq!(on_file(&p), [css("b"), css(1), css("mine")]);
}

/// The next edit there would have to name them all, and be too large to send.
#[test]
fn a_change_that_sets_one_place_many_times_is_refused() {
    // `raw` dates its change NOW + 1, so this device's next one is NOW + 2.
    let next = format!("{GONE} {}", NOW + 2);
    let puts: [&dyn Fn(&mut AutoCommit, i64); 2] = [&|d, i| d.put(&blank().calls, 0, i).unwrap(), &|d, i| d.put(ROOT, next.as_str(), i).unwrap()];
    for put in puts {
        let mut a = dev(1);
        a.keep(&morph(&[css(1)]), NOW).unwrap();
        let c = raw(&mut a, SITE, |d, _| (1..=4096).for_each(|i| put(d, i)));
        // As if none of them knew of the one before.
        let mut e = Raw::from_bytes(c.bytes).unwrap().decode();
        e.operations.iter_mut().for_each(|o| o.pred = vec![].into());
        e.hash = None;
        let c = Change { item: c.item, bytes: Raw::from(e).raw_bytes().to_vec() };
        let report = a.take(vec![c], NOW);
        assert_eq!((report.new, report.refused.len()), (0, 1), "{report:?}");
        a.keep(&morph(&[css(2)]), NOW + 2).unwrap();
        a.forget(SITE, NOW + 2).unwrap();
        assert!(shown(&a).is_empty());
    }
}

/// It would be read as a file, and on Windows even from another computer.
#[test]
fn a_morph_for_something_that_is_not_a_site_never_reaches_the_files() {
    let p = Folder::new("p");
    let mut a = dev(1);
    let outside = p.0.join("outside");
    let start = blank().start.raw_bytes().to_vec();
    for name in [outside.to_str().unwrap(), "../outside", "\\\\host\\share\\x", "a/b"] {
        let c = Change { item: Item::morph(name), bytes: start.clone() };
        assert_eq!(a.take(vec![c], NOW).new, 1, "still passed on");
    }
    assert_eq!(a.morphs().count(), 0);
    assert_eq!(a.write(&p.0).unwrap(), files::Wrote::default());
    assert_eq!(a.missing(&Have::new()).len(), 4);
}

/// Files saved, taken away and written at any moment, on three devices.
#[test]
fn whatever_happens_to_the_files_all_devices_agree_and_nothing_is_lost() {
    for seed in 1..=12 {
        let mut r = Rng(seed * 0x9e37_79b9);
        let p = [0, 1, 2].map(|i| Folder::new(&format!("m{seed}-{i}")));
        let mut s = [dev(1), dev(2), dev(3)];
        let (mut added, mut removed) = (vec![], BTreeSet::new());
        let mut last_forget = 0;
        // One taken out and one put in between two looks at the file is a call
        // changed, and of two changes to one call only the later one shows.
        let mut took_out = [None; 3];
        for n in 0..150u64 {
            let (d, now) = (r.below(3), NOW + n * 1000);
            match r.below(6) {
                0 | 1 => {
                    let mut c = on_file(&p[d]);
                    let out = c.len() > 2 && r.below(2) == 0;
                    if *took_out[d].get_or_insert(out) != out {
                        continue;
                    }
                    if out {
                        removed.insert(c.remove(r.below(c.len())).to_string());
                    } else if c.len() < 9 {
                        c.insert(r.below(c.len() + 1), css(n));
                        added.push((n, css(n)));
                    }
                    if !c.is_empty() {
                        morph(&c).save(&p[d].0).unwrap();
                    }
                }
                2 if r.below(12) == 0 => {
                    removed.extend(on_file(&p[d]).iter().map(Value::to_string));
                    if Kept::forget(&p[d].0, SITE) {
                        last_forget = n;
                    }
                }
                2 => _ = s[d].write(&p[d].0).unwrap(),
                3 => {
                    assert!(s[d].absorb(&p[d].0, now).unwrap().is_empty());
                    took_out[d] = None;
                }
                _ => {
                    let to = (d + 1 + r.below(2)) % 3;
                    let have = s[to].have();
                    let sent = s[d].missing(&have);
                    let got = s[to].take(sent, now);
                    assert!(got.refused.is_empty() && got.two_faced.is_empty(), "{got:?}");
                }
            }
        }
        for (i, d) in s.iter_mut().enumerate() {
            d.absorb(&p[i].0, NOW + 200_000 + i as u64).unwrap();
        }
        let [a, b, c] = &mut s;
        for _ in 0..2 {
            meet(a, b, NOW + 300_000);
            meet(b, c, NOW + 300_000);
            meet(a, c, NOW + 300_000);
        }
        assert_eq!((a.morph(SITE).unwrap(), b.morph(SITE).unwrap()), (b.morph(SITE).unwrap(), c.morph(SITE).unwrap()));
        for (i, d) in s.iter_mut().enumerate() {
            d.write(&p[i].0).unwrap();
            assert_eq!(on_file(&p[i]), shown(d), "seed {seed}");
        }
        let m = s[0].morph(SITE).unwrap();
        let history = s[0].versions(SITE).unwrap();
        for (n, call) in added.iter().filter(|(_, c)| !removed.contains(&c.to_string())) {
            assert!(history.iter().any(|v| v.calls.contains(call)), "seed {seed}: {call} is in the history");
            if last_forget == 0 && m.as_ref().is_some_and(|m| !m.choose) {
                assert!(shown(&s[0]).contains(call), "seed {seed}, {n}: {call} is gone, and nobody removed it");
            }
        }
    }
}

#[test]
fn mending_leaves_what_it_does_not_know_alone() {
    let mut a = dev(1);
    let item = Item { kind: "hologram".into(), name: "x".into() };
    let mut d = AutoCommit::new();
    d.put(ROOT, "value", 5).unwrap();
    d.commit_with(CommitOptions::default().with_time((NOW + 9 * DAY) as i64));
    a.docs.insert(item, d);
    let before = a.missing(&Have::new());
    assert_eq!(a.mend(NOW), [""; 0]);
    assert_eq!(a.missing(&Have::new()), before);
}
