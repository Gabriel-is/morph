//! Give Morph its own Keychain item (docs/design/daily-driver.md, decision 3).
//!
//! Chromium keeps the key for saved cookies and passwords in a Keychain item
//! whose name is a constant in the framework, and CEF has no setting for it.
//! Left alone, Morph would share the key with any Chromium on the Mac. So the
//! bundler renames it in Morph's copy, before signing. The new name has the
//! same length, because the code that reads it has the length built in.

use std::path::Path;

const CHROMIUM: &[u8] = b"Chromium Safe Storage\0";
/// Changing this makes everyone's saved cookies and passwords unreadable.
/// The shell looks the item up by the same name (crates/shell/src/keychain.rs).
const MORPH: &[u8] = b"MorphApp Safe Storage\0";
const _: () = assert!(CHROMIUM.len() == MORPH.len());

pub fn rename(framework: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::FileExt;
    let at = only(&std::fs::read(framework)?)?;
    std::fs::OpenOptions::new().write(true).open(framework)?.write_all_at(MORPH, at as u64)?;
    Ok(())
}

/// Where the name is. Anything but one copy means Chromium changed, and a
/// person has to look: a miss would quietly put Morph on Chromium's key.
fn only(data: &[u8]) -> anyhow::Result<usize> {
    let mut found = data.windows(CHROMIUM.len()).enumerate().filter(|(_, w)| *w == CHROMIUM).map(|(i, _)| i);
    match (found.next(), found.next()) {
        (Some(at), None) => Ok(at),
        (None, _) => anyhow::bail!("Chromium's Keychain name isn't in the framework any more; see crates/bundle/src/keychain.rs"),
        _ => anyhow::bail!("Chromium's Keychain name is in the framework more than once; see crates/bundle/src/keychain.rs"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_exactly_one_copy() {
        let one = [b"abc\0".as_slice(), CHROMIUM, b"def"].concat();
        assert_eq!(only(&one).unwrap(), 4);
        assert!(only(b"nothing here").is_err());
        assert!(only(&[one.as_slice(), CHROMIUM].concat()).is_err());
    }
}
