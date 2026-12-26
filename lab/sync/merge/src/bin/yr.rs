use yrs::{Doc, GetString, ReadTxn, StateVector, Text, TextRef, Transact, Update, updates::decoder::Decode};
struct D(Doc, TextRef);
impl morph_lab_merge::Doc for D {
    fn new() -> Self { let d = Doc::new(); let t = d.get_or_insert_text("t"); D(d, t) }
    fn insert(&mut self, at: usize, s: &str) { self.1.insert(&mut self.0.transact_mut(), at as u32, s); }
    fn remove(&mut self, at: usize, n: usize) { self.1.remove_range(&mut self.0.transact_mut(), at as u32, n as u32); }
    fn text(&self) -> String { self.1.get_string(&self.0.transact()) }
    fn save(&mut self) -> Vec<u8> { self.0.transact().encode_state_as_update_v1(&StateVector::default()) }
    fn load(b: &[u8]) -> Self { let mut d = Self::new(); morph_lab_merge::Doc::take(&mut d, b); d }
    fn since(&mut self, other: &mut Self) -> Vec<u8> { let v = other.0.transact().state_vector(); self.0.transact().encode_state_as_update_v1(&v) }
    fn take(&mut self, c: &[u8]) { self.0.transact_mut().apply_update(Update::decode_v1(c).unwrap()).unwrap(); }
}
fn main() { morph_lab_merge::run::<D>("Yrs"); }
