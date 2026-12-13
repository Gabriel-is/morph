//! `cargo run -p morph-bundle` builds `morph` + `morph_helper` and lays out a
//! runnable bundle under `target/bundle`.
use std::path::PathBuf;

#[cfg(target_os = "macos")]
fn main() -> anyhow::Result<()> {
    use cef::build_util::mac::{BundleInfo, build_bundle};
    let output = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/bundle"));
    std::fs::create_dir_all(&output)?;
    let info = BundleInfo {
        name: "morph".into(),
        identifier: "ai.my2b.morph".into(),
        display_name: "Morph".into(),
        development_region: "English".into(),
        version: semver::Version::parse(env!("CARGO_PKG_VERSION"))?,
    };
    let path = build_bundle(&output, "morph", info)?;
    println!("{}", path.display());
    Ok(())
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    use cef::build_util::linux::build_bundle;
    let output = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/bundle"));
    let path = build_bundle(&output, "morph", false)?;
    println!("{}", path.display());
    Ok(())
}

#[cfg(target_os = "windows")]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Windows bundling is not wired up yet")
}
