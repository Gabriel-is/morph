use super::*;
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
    a.set("theme", &json!("plain"), NOW).unwrap();
    a.keep(&morph(&[css(1)]), NOW).unwrap();
    meet(&mut a, &mut b, NOW);
    // b's clock is a year ahead.
    b.set("theme", &json!("sweater"), NOW + 365 * DAY).unwrap();
    b.keep(&morph(&[css(1), css(2)]), NOW + 365 * DAY).unwrap();
    let have = a.have();
    let r = a.take(b.missing(&have), NOW);
    assert_eq!((r.new, r.ahead.iter().next()), (0, Some(&[2; 16])));
    assert_eq!(a.setting("theme").unwrap(), Some(json!("plain")));
    a.set("theme", &json!("night"), NOW + 5).unwrap();
    // The clock is put right, and b makes its changes again.
    b.mend(NOW + 10).unwrap();
    assert_eq!(b.setting("theme").unwrap(), Some(json!("sweater")));
    meet(&mut a, &mut b, NOW);
    for s in [&a, &b] {
        assert_eq!(s.setting("theme").unwrap(), Some(json!("sweater")));
        assert_eq!(shown(s), [css(1), css(2)]);
    }
    // And doesn't win for ever after.
    a.set("theme", &json!("day"), NOW + 20).unwrap();
    meet(&mut a, &mut b, NOW);
    assert_eq!(b.setting("theme").unwrap(), Some(json!("day")));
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
        let list = calls(d)?;
        for (i, x) in [bad.to_string(), json!({ "script": "alert(1)" }).to_string(), "not json".into()].into_iter().enumerate() {
            d.insert(&list, i, x)?;
        }
        Ok(d.insert_object(&list, 0, ObjType::Map).map(|_| ())?)
    })
    .unwrap();
    b.edit(Item::setting("tracking-exception"), NOW + 1, |d| Ok(d.put(ROOT, "value", "\"news.test\"")?)).unwrap();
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
    let huge = Change { item: Item::morph(SITE), bytes: vec![0; MAX_CHANGE + 1] };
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
        let mut fresh = BTreeMap::new();
        let mut checked = 0;
        for n in 0..1200u64 {
            let (d, site) = (r.below(3), &sites[r.below(12)]);
            // Clocks disagree by up to an hour.
            let now = NOW + n * 1000 + d as u64 * 1_800_000;
            let mut c = s[d].morph(site).unwrap().map(|m| m.kept.calls).unwrap_or_default();
            let started_over = c.is_empty() && s[d].docs.contains_key(&Item::morph(site));
            match r.below(10) {
                0..4 if c.len() < 12 => {
                    let new = css(n);
                    added.push((site.clone(), new.clone(), Some(n)));
                    if started_over {
                        fresh.insert(site.clone(), n);
                    }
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
                let when = whens(&mut doc);
                (x.clone(), rows(&doc, &when).unwrap())
            })
            .collect();
        for (site, call, put_in) in added.iter().filter(|(_, c, _)| !touched.contains(&c.to_string())) {
            assert!(history[site].iter().any(|v| v.calls.contains(call)), "seed {seed}: {call} is in the history");
            // Of two changes to one call only the later one shows.
            let Some(at) = put_in else { continue };
            // A morph started over after a forget leaves out what came before.
            if fresh.get(site).is_some_and(|f| at < f) {
                continue;
            }
            checked += 1;
            assert!(now[site].iter().any(|r| r.call == *call), "seed {seed}: {call} is gone from {site}, and nobody removed it");
        }
        assert!(checked > 50, "{checked}");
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
fn file(f: &Folder) -> Vec<Value> {
    Kept::load_all(&f.0).0.into_iter().find(|k| k.site == SITE).map(|k| k.calls).unwrap_or_default()
}

#[test]
fn two_profiles_end_up_with_the_same_files() {
    let (pa, pb) = (Folder::new("a"), Folder::new("b"));
    let (mut a, mut b) = (dev(1), dev(2));
    morph(&[css(1)]).save(&pa.0).unwrap();
    sync((&mut a, &pa), (&mut b, &pb), NOW);
    assert_eq!(file(&pb), [css(1)]);
    // Each changes its file while apart.
    morph(&[css(1), css("a")]).save(&pa.0).unwrap();
    morph(&[css("b"), css(1)]).save(&pb.0).unwrap();
    sync((&mut a, &pa), (&mut b, &pb), NOW + 1);
    assert_eq!(file(&pa), [css("b"), css(1), css("a")]);
    assert_eq!(file(&pb), file(&pa));
    assert_eq!(a.write(&pa.0).unwrap(), [""; 0], "nothing more to do");
    Kept::forget(&pb.0, SITE);
    sync((&mut a, &pa), (&mut b, &pb), NOW + 2);
    assert!(file(&pa).is_empty());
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
    assert_eq!(file(&pa), [css(1), css(2)]);
    // Put right, with a change of its own: both changes are there.
    morph(&[css(1), css(3)]).save(&pb.0).unwrap();
    sync((&mut a, &pa), (&mut b, &pb), NOW + 2);
    assert_eq!(file(&pa), [css(1), css(3), css(2)]);
    assert_eq!(file(&pb), file(&pa));
}
