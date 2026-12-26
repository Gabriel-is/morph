use loro::{ExportMode, LoroDoc};
struct D(LoroDoc);
impl morph_lab_merge::Doc for D {
    fn new() -> Self { D(LoroDoc::new()) }
    fn insert(&mut self, at: usize, s: &str) { self.0.get_text("t").insert(at, s).unwrap(); }
    fn remove(&mut self, at: usize, n: usize) { self.0.get_text("t").delete(at, n).unwrap(); }
    fn text(&self) -> String { self.0.get_text("t").to_string() }
    fn save(&mut self) -> Vec<u8> { self.0.commit(); self.0.export(ExportMode::Snapshot).unwrap() }
    fn load(b: &[u8]) -> Self { let d = LoroDoc::new(); d.import(b).unwrap(); D(d) }
    fn since(&mut self, other: &mut Self) -> Vec<u8> { self.0.commit(); other.0.commit(); self.0.export(ExportMode::updates(&other.0.oplog_vv())).unwrap() }
    fn take(&mut self, c: &[u8]) { self.0.import(c).unwrap(); }
}
fn main() { morph_lab_merge::run::<D>("Loro"); }
