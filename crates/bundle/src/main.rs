//! `cargo run -p morph-bundle` builds `morph` + `morph_helper` and lays out a
//! runnable bundle under `target/bundle`.
use std::path::{Path, PathBuf};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod filters;

const LISTS: &str = ".cef/lists";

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
    // Before signing: the signature covers Resources.
    filters::bundle(Path::new(LISTS), &path.join("Contents/Resources/filters"))?;
    sign(&path)?;
    println!("{}", path.display());
    Ok(())
}

/// Sign the finished bundle (helpers included). Apple Silicon kills any
/// binary whose signature doesn't match its bundle ("code has no resources but
/// signature indicates they must be present" -> SIGKILL at launch), and the
/// linker's automatic signature becomes invalid once the binary sits in an
/// .app. Ad-hoc ("-") for development; MORPH_SIGN_IDENTITY overrides it
/// (decision S4: Gabe's Apple Development certificate).
#[cfg(target_os = "macos")]
fn sign(app: &std::path::Path) -> anyhow::Result<()> {
    let identity = std::env::var("MORPH_SIGN_IDENTITY").unwrap_or_else(|_| "-".into());
    let status = std::process::Command::new("codesign")
        .args(["--force", "--deep", "--sign", &identity])
        .arg(app)
        .status()?;
    anyhow::ensure!(status.success(), "codesign failed for {}", app.display());
    let verify = std::process::Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(app).status()?;
    anyhow::ensure!(verify.success(), "signature verification failed for {}", app.display());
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
    filters::bundle(Path::new(LISTS), &path.join("filters"))?;
    println!("{}", path.display());
    Ok(())
}

#[cfg(target_os = "windows")]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Windows bundling is not wired up yet")
}
