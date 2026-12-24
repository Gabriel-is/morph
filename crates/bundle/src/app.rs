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
