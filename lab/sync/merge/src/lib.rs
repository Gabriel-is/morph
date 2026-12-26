//! The same work for each merge library: a note typed letter by letter, then
//! edited on two devices while apart, then merged; and a thousand small items.
use std::time::Instant;

pub trait Doc: Sized {
    fn new() -> Self;
    fn insert(&mut self, at: usize, s: &str);
    fn remove(&mut self, at: usize, n: usize);
    fn text(&self) -> String;
    fn save(&mut self) -> Vec<u8>;
    fn load(b: &[u8]) -> Self;
    /// What `other` (a saved copy) doesn't have.
    fn since(&mut self, other: &mut Self) -> Vec<u8>;
    fn take(&mut self, changes: &[u8]);
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// People type a run of letters somewhere, and sometimes delete a few.
fn edit<D: Doc>(d: &mut D, r: &mut Rng, edits: usize, len: &mut usize) {
    let mut at = r.below(*len + 1);
    for i in 0..edits {
        if i % 40 == 0 {
            at = r.below(*len + 1);
        }
        if i % 40 > 35 && at > 0 {
            at -= 1;
            d.remove(at, 1);
            *len -= 1;
        } else {
            d.insert(at, ["a", "e", "t", " "][r.below(4)]);
            at += 1;
            *len += 1;
        }
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

pub fn run<D: Doc>(name: &str) {
    let mut r = Rng(42);
    let (mut a, mut len) = (D::new(), 0);
    let t = Instant::now();
    edit(&mut a, &mut r, 50_000, &mut len);
    let typing = ms(t);
    let saved = a.save();
    let t = Instant::now();
    let mut b = D::load(&saved);
    let loading = ms(t);
    let (mut la, mut lb) = (len, len);
    edit(&mut a, &mut r, 2_000, &mut la);
    edit(&mut b, &mut r, 2_000, &mut lb);
    let (to_b, to_a) = (a.since(&mut b), b.since(&mut a));
    let t = Instant::now();
    a.take(&to_a);
    let merging = ms(t);
    b.take(&to_b);
    assert_eq!(a.text(), b.text(), "both ends agree");
    assert_eq!(a.text().len(), la + lb - len, "nothing lost");

    let small: Vec<Vec<u8>> = (0..1000)
        .map(|_| {
            let mut d = D::new();
            d.insert(0, "https://example.test/page?x=1 ");
            d.insert(5, "a note about it");
            d.save()
        })
        .collect();
    let t = Instant::now();
    let total: usize = small.iter().map(|b| D::load(b).text().len()).sum();
    assert_eq!(total, 45_000);
    println!(
        "{name}: 50,000 edits in {typing:.0} ms; saved {:.1} KB for {:.1} KB of text; load {loading:.1} ms; merge 2,000 edits {merging:.1} ms ({:.1} KB sent); small item {} bytes; load 1,000 of them {:.1} ms",
        saved.len() as f64 / 1e3,
        len as f64 / 1e3,
        to_a.len() as f64 / 1e3,
        small[0].len(),
        ms(t)
    );
}
