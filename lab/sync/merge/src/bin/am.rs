use automerge::{AutoCommit, ObjId, ObjType, ROOT, ReadDoc, transaction::Transactable};
struct D(AutoCommit, ObjId);
impl morph_lab_merge::Doc for D {
    fn new() -> Self {
        let mut d = AutoCommit::new();
        let t = d.put_object(ROOT, "t", ObjType::Text).unwrap();
        D(d, t)
    }
    fn insert(&mut self, at: usize, s: &str) { self.0.splice_text(&self.1, at, 0, s).unwrap(); }
    fn remove(&mut self, at: usize, n: usize) { self.0.splice_text(&self.1, at, n as isize, "").unwrap(); }
    fn text(&self) -> String { self.0.text(&self.1).unwrap() }
    fn save(&mut self) -> Vec<u8> { self.0.save() }
    fn load(b: &[u8]) -> Self {
        let d = AutoCommit::load(b).unwrap();
        let t = d.get(ROOT, "t").unwrap().unwrap().1;
        D(d, t)
    }
    fn since(&mut self, other: &mut Self) -> Vec<u8> { let h = other.0.get_heads(); self.0.save_after(&h) }
    fn take(&mut self, c: &[u8]) { self.0.load_incremental(c).unwrap(); }
}
fn main() { morph_lab_merge::run::<D>("Automerge"); }
