//! `cargo run -p morph-bundle` builds `morph` + `morph_helper` and lays out a
//! runnable bundle under `target/bundle`.
use std::path::{Path, PathBuf};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod filters;
#[cfg(target_os = "macos")]
mod ios;
#[cfg(target_os = "macos")]
mod keychain;
#[cfg(target_os = "macos")]
mod names;
#[cfg(target_os = "macos")]
mod newtab;
#[cfg(target_os = "macos")]
mod pak;
#[cfg(target_os = "macos")]
mod app;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod websockets;

const LISTS: &str = ".cef/lists";
/// Morph's built-in tracker list, always covered (the shell compiles it in).
const FLOOR: &str = include_str!("../../shell/src/tracker-floor.txt");

/// Everything Morph blocks with, into the bundle's resources folder.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn blocking(resources: &Path) -> anyhow::Result<()> {
    let lists = filters::read(Path::new(LISTS))?;
    filters::bundle(lists.as_deref(), &resources.join("filters"))?;
    websockets::bundle(&lists.unwrap_or_default(), FLOOR, &resources.join("websocket-blocking"))
}

#[cfg(target_os = "macos")]
fn main() -> anyhow::Result<()> {
    use cef::build_util::mac::{BundleInfo, build_bundle};
    if std::env::args().nth(1).as_deref() == Some("--ios-rules") {
        let out = std::env::args().nth(2).unwrap_or_else(|| "ios/App/Rules".into());
        return ios::bundle(filters::read(Path::new(LISTS))?.as_deref(), FLOOR, Path::new(&out));
    }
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
    app::describe(&path.join("Contents/Info.plist"))?;
    app::reasons(&path.join("Contents"))?;
    keychain::rename(&path.join("Contents/Frameworks/Chromium Embedded Framework.framework/Chromium Embedded Framework"))?;
    let chromium = path.join("Contents/Frameworks/Chromium Embedded Framework.framework/Resources");
    names::say_morph(&chromium)?;
    newtab::ours(&chromium)?;
    // Before signing: the signature covers Resources.
    blocking(&path.join("Contents/Resources"))?;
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
    blocking(&path)?;
    println!("{}", path.display());
    Ok(())
}

#[cfg(target_os = "windows")]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Windows bundling is not wired up yet")
}
