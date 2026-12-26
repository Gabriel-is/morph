//! What macOS is told about the app (docs/design/daily-driver.md, decision 2).
//!
//! - It can open web links and HTML files, so it can be picked as the default
//!   browser. Morph never makes itself the default; that's the person's call,
//!   in System Settings.
//! - macOS puts `LSEnvironment` in the environment only when the app is opened
//!   as an app (Finder, Dock, `open`, a clicked link), so the mark tells the
//!   shell to show a window. Running the binary stays off-screen.

use plist::{Dictionary, Value};
use std::path::Path;

/// Read, and cleared, by the shell (crates/shell/src/profile.rs).
const MARK: &str = "MORPH_OPENED_AS_APP";

/// What macOS shows under "Morph would like to ...", its one question for the
/// whole app. Which site it is, the window asks first, by name, each time a
/// new site wants something.
const REASONS: [(&str, &str); 6] = [
    ("NSCameraUsageDescription", "Sites you allow can then use the camera, for things like video calls. Morph asks you about each site first."),
    ("NSMicrophoneUsageDescription", "Sites you allow can then use the microphone, for things like calls and voice typing. Morph asks you about each site first."),
    ("NSLocationUsageDescription", "Sites you allow can then see where you are, for things like maps. Morph asks you about each site first."),
    ("NSBluetoothAlwaysUsageDescription", "Sites you allow can then connect to a Bluetooth device you pick. Morph asks you about each site first."),
    ("NSLocalNetworkUsageDescription", "Morph can then open pages from devices on your network, like a router or a printer."),
    ("NSWebBrowserPublicKeyCredentialUsageDescription", "You can then sign in to sites with passkeys saved on this Mac."),
];

/// Give the app, and the helper apps inside it, those reasons.
pub fn reasons(contents: &Path) -> anyhow::Result<()> {
    let mut plists = vec![contents.join("Info.plist")];
    for entry in std::fs::read_dir(contents.join("Frameworks"))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "app") {
            plists.push(path.join("Contents/Info.plist"));
        }
    }
    for path in plists {
        let mut plist: Dictionary = plist::from_file(&path)?;
        for (key, why) in REASONS {
            plist.insert(key.into(), why.into());
        }
        plist::to_file_xml(&path, &plist)?;
    }
    Ok(())
}

pub fn describe(info: &Path) -> anyhow::Result<()> {
    let mut plist: Dictionary = plist::from_file(info)?;
    add(&mut plist)?;
    plist::to_file_xml(info, &plist)?;
    Ok(())
}

fn dict(entries: &[(&str, Value)]) -> Value {
    Value::Dictionary(entries.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

fn strings(items: &[&str]) -> Value {
    Value::Array(items.iter().map(|s| Value::from(*s)).collect())
}

fn add(plist: &mut Dictionary) -> anyhow::Result<()> {
    let env = plist
        .get_mut("LSEnvironment")
        .and_then(Value::as_dictionary_mut)
        .ok_or_else(|| anyhow::anyhow!("no LSEnvironment in Info.plist"))?;
    env.insert(MARK.into(), "1".into());
    plist.insert(
        "CFBundleURLTypes".into(),
        Value::Array(vec![dict(&[
            ("CFBundleURLName", "Web site URL".into()),
            ("CFBundleTypeRole", "Viewer".into()),
            ("CFBundleURLSchemes", strings(&["http", "https"])),
        ])]),
    );
    plist.insert(
        "CFBundleDocumentTypes".into(),
        Value::Array(vec![dict(&[
            ("CFBundleTypeName", "Web page".into()),
            ("CFBundleTypeRole", "Viewer".into()),
            // Never take HTML files over from the app that has them now.
            ("LSHandlerRank", "Alternate".into()),
            ("LSItemContentTypes", strings(&["public.html", "public.xhtml"])),
        ])]),
    );
    plist.insert("LSApplicationCategoryType".into(), "public.app-category.productivity".into());
    Ok(())
}
