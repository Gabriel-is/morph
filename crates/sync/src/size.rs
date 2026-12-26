//! How much a change says it holds, counted before Automerge unpacks it. Its
//! format packs a run of equal values into a few bytes, so 150 bytes can claim
//! millions of operations, and only reading them would take minutes.
//! The format: https://alexjg.github.io/automerge-storage-docs/#change-chunks

use anyhow::{Context, Result, ensure};

pub const MAX_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_OPS: u64 = 4096;

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: u64) -> Result<&'a [u8]> {
        let n = usize::try_from(n).ok().filter(|n| *n <= self.0.len()).context("cut short")?;
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    /// A number in 7-bit pieces: its bits, and the sign if it's read as signed.
    fn number(&mut self) -> Result<(u64, i64)> {
        let (mut n, mut shift) = (0u64, 0);
        loop {
            let b = self.take(1)?[0];
            ensure!(shift < 63 || b <= 1 || b == 0x7f, "a number that's too large");
            n |= u64::from(b & 0x7f) << shift;
            shift += 7;
            if b & 0x80 == 0 {
                let negative = b & 0x40 != 0 && shift < 64;
                return Ok((n, if negative { (n | (!0u64 << shift)) as i64 } else { n as i64 }));
            }
        }
    }
    fn unsigned(&mut self) -> Result<u64> {
        Ok(self.number()?.0)
    }
}

/// Refuse what's too large, packed (we never send that), or not a change.
pub fn check(bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() <= MAX_BYTES, "larger than {MAX_BYTES} bytes");
    let mut b = Bytes(bytes);
    ensure!(b.take(4)? == [0x85, 0x6f, 0x4a, 0x83], "not a change");
    b.take(4)?; // the checksum, which Automerge checks
    ensure!(b.take(1)?[0] == 1, "not a plain change");
    let len = b.unsigned()?;
    let mut b = Bytes(b.take(len)?);
    let deps = b.unsigned()?;
    b.take(deps.checked_mul(32).context("too many dependencies")?)?;
    let actor = b.unsigned()?;
    b.take(actor)?;
    b.unsigned()?; // its number
    b.unsigned()?; // the first operation's number
    b.number()?; // the time
    let message = b.unsigned()?;
    b.take(message)?;
    for _ in 0..b.unsigned()? {
        let actor = b.unsigned()?;
        b.take(actor)?;
    }
    let mut columns = vec![];
    for _ in 0..b.unsigned()? {
        columns.push((b.unsigned()?, b.unsigned()?));
    }
    for (kind, len) in columns {
        ensure!(kind & 8 == 0, "a packed column");
        let n = count(Bytes(b.take(len)?), kind & 7)?;
        ensure!(n <= MAX_OPS, "more than {MAX_OPS} operations");
    }
    Ok(())
}

/// The values in one column.
fn count(mut b: Bytes, kind: u64) -> Result<u64> {
    // One value: how many it stands for. A group says how many follow in
    // other columns.
    let one = |b: &mut Bytes| -> Result<u64> {
        let v = b.unsigned()?;
        if kind == 5 {
            b.take(v)?;
        }
        Ok(if kind == 0 { v.max(1) } else { 1 })
    };
    let mut n = 0u64;
    while !b.0.is_empty() && n <= MAX_OPS {
        let more = match kind {
            7 => return Ok(0), // the values' own bytes
            4 => b.unsigned()?,
            // A run of one value, that many single ones, or nothings.
            _ => match b.number()?.1 {
                0 => b.unsigned()?,
                run @ 1.. => one(&mut b)?.saturating_mul(run as u64),
                single => {
                    let mut sum = 0u64;
                    for _ in 0..single.unsigned_abs() {
                        sum = sum.saturating_add(one(&mut b)?);
                    }
                    sum
                }
            },
        };
        n = n.saturating_add(more);
    }
    Ok(n)
}
