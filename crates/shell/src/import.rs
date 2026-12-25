//! `--import-from=<folder>`: bring bookmarks and history over from another
//! Chromium browser's profile folder (docs/design/daily-driver.md, D6 and D7).
//!
//! Runs before Chromium starts, while nothing else has our profile open. It
//! reads only that folder's bookmarks (`Bookmarks`, and `AccountBookmarks` for
//! those kept in a signed-in account) and `History`; cookies and passwords are
//! never looked at. Everything is read and checked before anything is
//! written, and importing twice adds nothing.

use rusqlite::Connection;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub struct Imported {
    pub bookmarks: usize,
    pub visits: usize,
}

/// Import from the profile folder `from` into our profile (`<root>/default`).
pub fn run(from: &Path, root: &Path) -> Result<Imported, String> {
    // Through links, so the lock below is looked for in the right place.
    let from = &from.canonicalize().map_err(|e| format!("can't open {}: {e}", from.display()))?;
    let marks: Vec<_> = ["Bookmarks", "AccountBookmarks"].iter().map(|f| from.join(f)).filter(|f| f.is_file()).collect();
    let history = from.join("History");
    if marks.is_empty() && !history.is_file() {
        return Err(format!(
            "there are no bookmarks or history in {}. Give --import-from the profile folder itself; \
             the other browser shows it as \"Profile Path\" on its chrome://version page",
            from.display()
        ));
    }
    // The lock is one folder up, or here in browsers with a single profile.
    if browser_open(from) || from.parent().is_some_and(browser_open) {
        return Err("quit the browser you're importing from first, so its files are complete".into());
    }
    let to = root.join("default");
    std::fs::create_dir_all(&to).map_err(|e| format!("can't create {}: {e}", to.display()))?;

    // Merged in memory; written last, after the history went in.
    let mut added = 0;
    let ours = to.join("Bookmarks");
    let mut merged = if !marks.is_empty() && ours.exists() { read_bookmarks(&ours)? } else { empty_bookmarks() };
    for file in &marks {
        added += merge_bookmarks(&mut merged, &read_bookmarks(file)?);
    }
    let visits = if history.is_file() { import_history(&history, &to)? } else { 0 };
    if added > 0 {
        write_bookmarks(&to, &merged).map_err(|e| format!("{e}. The history did come over ({visits} visits); importing again is safe"))?;
    }
    Ok(Imported { bookmarks: added, visits })
}

/// Is a browser running on this folder? See `profile::in_use` for the lock.
fn browser_open(dir: &Path) -> bool {
    let Ok(lock) = std::fs::read_link(dir.join("SingletonLock")) else { return false };
    let pid = lock.to_string_lossy().rsplit('-').next().and_then(|p| p.parse::<i32>().ok());
    // After a crash the number may be some other program's by now.
    pid.and_then(crate::approval::exe_path).is_some_and(|exe| exe.contains(".app/Contents/MacOS/"))
}

fn read_bookmarks(file: &Path) -> Result<Value, String> {
    let bad = |e: String| format!("can't read the bookmarks in {}: {e}", file.display());
    let v: Value = serde_json::from_slice(&std::fs::read(file).map_err(|e| bad(e.to_string()))?).map_err(|e| bad(e.to_string()))?;
    if !v["roots"].is_object() {
        return Err(bad("not a bookmarks file".into()));
    }
    Ok(v)
}

fn empty_bookmarks() -> Value {
    json!({ "roots": {}, "version": 1 })
}

/// Add what's missing, folder by folder. Returns how many bookmarks were new.
fn merge_bookmarks(ours: &mut Value, theirs: &Value) -> usize {
    let Some(roots) = ours["roots"].as_object_mut() else { return 0 };
    // Chromium wants all three, with these names for the ones it lacks.
    for (key, name) in [("bookmark_bar", "Bookmarks Bar"), ("other", "Other Bookmarks"), ("synced", "Mobile Bookmarks")] {
        roots.entry(key).or_insert_with(|| json!({ "children": [], "name": name, "type": "folder" }));
    }
    // "Mobile" is only shown when it syncs, so those go to Other.
    let added = [("bookmark_bar", "bookmark_bar"), ("other", "other"), ("synced", "other")]
        .iter()
        .map(|(from, to)| merge_folder(&mut roots[*to], &theirs["roots"][*from]))
        .sum();
    // Chromium's check on the old contents. Without it Chromium accepts the
    // file and gives the new entries their IDs.
    if let Some(o) = ours.as_object_mut() {
        o.remove("checksum");
    }
    added
}

fn merge_folder(ours: &mut Value, theirs: &Value) -> usize {
    let Some(theirs) = theirs["children"].as_array() else { return 0 };
    if !ours["children"].is_array() {
        ours["children"] = json!([]);
    }
    let Some(ours) = ours["children"].as_array_mut() else { return 0 };
    let mut added = 0;
    for node in theirs {
        let name = node["name"].as_str().unwrap_or_default();
        if node["type"] == "folder" {
            let at = ours.iter().position(|o| o["type"] == "folder" && o["name"] == name).unwrap_or_else(|| {
                ours.push(copy(node, &["name", "type", "date_added", "date_modified"]));
                ours.len() - 1
            });
            added += merge_folder(&mut ours[at], node);
        } else if let Some(url) = node["url"].as_str()
            && !ours.iter().any(|o| o["url"] == url && o["name"] == name)
        {
            ours.push(copy(node, &["name", "type", "url", "date_added"]));
            added += 1;
        }
    }
    added
}

/// Only these fields: IDs would clash with ours, and the rest is about syncing.
fn copy(node: &Value, fields: &[&str]) -> Value {
    Value::Object(fields.iter().filter_map(|f| Some((f.to_string(), node.get(*f)?.clone()))).collect::<Map<_, _>>())
}

fn write_bookmarks(to: &Path, merged: &Value) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let new = to.join("Bookmarks.morph-import");
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
        std::io::Write::write_all(&mut f, &serde_json::to_vec_pretty(merged)?)?;
        f.sync_all()?;
        std::fs::rename(&new, to.join("Bookmarks"))
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("can't save the bookmarks: {e}")
    })
}

/// Remove what an import that was killed left behind: a copy of a history.
pub fn clean(root: &Path) {
    let _ = std::fs::remove_dir_all(root.join("default/morph-import"));
}

/// A copy of their database, removed again when done (or by `clean`).
struct Copy(PathBuf);

impl Copy {
    fn of(history: &Path, to: &Path) -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let dir = to.join("morph-import");
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let copy = Self(dir);
        std::fs::copy(history, copy.0.join("History"))?;
        // Changes a crashed browser hadn't finished; SQLite sorts them out.
        for part in ["History-journal", "History-wal"] {
            let part = history.with_file_name(part);
            if let Some(name) = part.file_name().filter(|_| part.is_file()) {
                std::fs::copy(&part, copy.0.join(name))?;
            }
        }
        Ok(copy)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn import_history(history: &Path, to: &Path) -> Result<usize, String> {
    let copy = Copy::of(history, to).map_err(|e| format!("can't copy {}: {e}", history.display()))?;
    merge_history(&copy.0.join("History"), &to.join("History")).map_err(|e| format!("can't import the history in {}: {e}", history.display()))
}

/// Web pages only: a `file:` or `javascript:` entry would open or run
/// something local when clicked.
const PAGES: &str = "CREATE TEMP TABLE pages AS
    SELECT url, max(title) AS title, max(visit_count) AS visit_count, max(typed_count) AS typed_count,
           max(last_visit_time) AS last_visit_time, min(hidden) AS hidden
    FROM theirs.urls WHERE url LIKE 'http://%' OR url LIKE 'https://%' GROUP BY url;";

const MERGE: &str = "
    UPDATE main.urls SET visit_count = max(main.urls.visit_count, p.visit_count),
                         typed_count = max(main.urls.typed_count, p.typed_count),
                         last_visit_time = max(main.urls.last_visit_time, p.last_visit_time)
        FROM temp.pages p WHERE p.url = main.urls.url;
    INSERT INTO main.urls (url, title, visit_count, typed_count, last_visit_time, hidden)
        SELECT url, title, visit_count, typed_count, last_visit_time, hidden FROM temp.pages p
        WHERE NOT EXISTS (SELECT 1 FROM main.urls o WHERE o.url = p.url);";

const VISITS: &str = "
    INSERT INTO main.visits (url, visit_time, from_visit, transition, visit_duration)
        SELECT o.id, v.visit_time, 0, v.transition, v.visit_duration
        FROM theirs.visits v JOIN theirs.urls t ON t.id = v.url JOIN temp.pages p ON p.url = t.url JOIN main.urls o ON o.url = t.url
        WHERE NOT EXISTS (SELECT 1 FROM main.visits m WHERE m.url = o.id AND m.visit_time = v.visit_time)
        GROUP BY o.id, v.visit_time;";

fn merge_history(theirs: &Path, ours: &Path) -> rusqlite::Result<usize> {
    let new = !ours.exists();
    let mut db = Connection::open(ours)?;
    let result = (|| {
        db.execute("ATTACH ?1 AS theirs", [theirs.to_string_lossy()])?;
        let tx = db.transaction()?;
        if new {
            tx.execute_batch(include_str!("history.sql"))?;
        }
        tx.execute_batch(PAGES)?;
        tx.execute_batch(MERGE)?;
        let visits = tx.execute(VISITS, [])?;
        tx.commit()?;
        Ok(visits)
    })();
    if new && result.is_err() {
        drop(db);
        let _ = std::fs::remove_file(ours); // an empty file isn't a history
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(name: &str, url: &str) -> Value {
        json!({ "type": "url", "name": name, "url": url, "id": "5", "guid": "x", "date_added": "1" })
    }
    fn folder(name: &str, children: Value) -> Value {
        json!({ "type": "folder", "name": name, "children": children, "id": "6" })
    }

    #[test]
    fn bookmarks_merge_by_folder_and_only_once() {
        let theirs = json!({ "roots": {
            "bookmark_bar": folder("Bar", json!([page("A", "https://a.test/"), folder("Deep", json!([page("Ünï \"q\"", "https://b.test/"), folder("Empty", json!([]))]))])),
            "synced": folder("Phone", json!([page("C", "https://c.test/")])),
        }});
        let mut ours = empty_bookmarks();
        ours["checksum"] = json!("old");
        ours["roots"]["bookmark_bar"] = folder("Bookmarks Bar", json!([folder("Deep", json!([page("mine", "https://mine.test/")]))]));
        assert_eq!(merge_bookmarks(&mut ours, &theirs), 3);
        let bar = &ours["roots"]["bookmark_bar"]["children"];
        assert_eq!(bar.as_array().unwrap().len(), 2, "the two Deep folders became one: {bar}");
        assert_eq!(bar[0]["children"][0]["name"], "mine");
        assert_eq!(bar[0]["children"][1]["name"], "Ünï \"q\"");
        assert!(bar[1].get("id").is_none() && bar[1].get("guid").is_none());
        assert_eq!(ours["roots"]["other"]["children"][0]["name"], "C");
        assert!(ours.get("checksum").is_none());
        let before = ours.clone();
        assert_eq!(merge_bookmarks(&mut ours, &theirs), 0);
        assert_eq!(ours, before);
    }
}
