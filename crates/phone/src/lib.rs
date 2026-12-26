//! What the iPhone app (`ios/`) uses of Morph's Rust code: the same checks and
//! the same file for a kept lens as on the Mac. JSON in, JSON out, through one
//! C function, so there's a single place where Swift and Rust meet.

mod import;

use morph_lens::{Kept, LENS_JS, script};
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char};
use std::path::Path;

/// `{"do": …}` to the answer, or `{"error": "why"}`. Never panics.
pub fn answer(ask: &str) -> Value {
    let run = || -> Result<Value, String> {
        let v: Value = serde_json::from_str(ask).map_err(|e| e.to_string())?;
        let text = |k: &str| v[k].as_str().ok_or_else(|| format!("needs `{k}`"));
        let lens = || Kept::new(text("site")?, &v["calls"]).map_err(|e| format!("{e:#}"));
        let describe = |k: &Kept| json!({ "site": k.site, "calls": k.calls, "question": k.question() });
        match text("do")? {
            "lens_js" => Ok(json!(LENS_JS)),
            // A lens as it would be kept, and what the person agrees to.
            "check" => Ok(describe(&lens()?)),
            // The kept lenses that pass, what's wrong with the others, and
            // the script that puts them on. Themes stay out until the phone
            // has them; a file that has one is left as it is.
            "load" => {
                let (kept, wrong) = Kept::load_all(Path::new(text("dir")?));
                let kept: Vec<Kept> = kept.iter().filter_map(Kept::without_themes).collect();
                Ok(json!({ "kept": kept.iter().map(describe).collect::<Vec<_>>(), "wrong": wrong, "script": script(&kept) }))
            }
            "save" => {
                let (dir, lens) = (Path::new(text("dir")?), lens()?);
                // A theme you can't see here isn't what you replaced.
                let lens = match Kept::load_all(dir).0.into_iter().find(|k| k.site == lens.site) {
                    Some(old) => lens.with_themes_of(&old),
                    None => lens,
                };
                lens.save(dir).map(|()| json!(true)).map_err(|e| format!("{e:#}"))
            }
            "forget" => {
                let (dir, site) = (Path::new(text("dir")?), text("site")?);
                let find = || Kept::load_all(dir).0.into_iter().find(|k| k.site == site);
                // Nor is it what you stopped.
                let themes = find().map(|k| json!(k.calls.iter().filter(|c| c["theme"].is_string()).collect::<Vec<_>>()));
                let gone = Kept::forget(dir, site);
                if !gone && find().is_some() {
                    return Err("The file couldn't be changed, so nothing was.".into());
                }
                if let Some(Ok(themes)) = themes.map(|t| Kept::new(site, &t)) {
                    themes.save(dir).map_err(|e| format!("{e:#}"))?;
                }
                Ok(json!(gone))
            }
            // Bookmarks and history in a file from another browser.
            "import" => import::read(Path::new(text("file")?)),
            other => Err(format!("can't do {other:?}")),
        }
    };
    let e = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(Ok(v)) => return json!({ "ok": v }),
        Ok(Err(e)) => e,
        Err(_) => "Morph's own code failed".into(),
    };
    json!({ "error": e })
}

/// The answer to a question in JSON. Give it back to `morph_free`.
///
/// # Safety
/// `ask` is null or a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn morph_ask(ask: *const c_char) -> *mut c_char {
    let ask = if ask.is_null() { "".into() } else { unsafe { CStr::from_ptr(ask) }.to_string_lossy() };
    // JSON has no zero bytes: they're written as \u0000.
    CString::new(answer(&ask).to_string()).unwrap_or_default().into_raw()
}

/// # Safety
/// `answer` is null or came from `morph_ask`, and isn't used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn morph_free(answer: *mut c_char) {
    if !answer.is_null() {
        drop(unsafe { CString::from_raw(answer) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(v: Value) -> Value {
        let c = CString::new(v.to_string()).unwrap();
        unsafe {
            let p = morph_ask(c.as_ptr());
            let v = serde_json::from_str(CStr::from_ptr(p).to_str().unwrap()).unwrap();
            morph_free(p);
            v
        }
    }

    #[test]
    fn keeps_checks_and_forgets() {
        let dir = std::env::temp_dir().join(format!("morph-phone-test-{}", std::process::id()));
        let css = json!([{ "css": "p { color: red }", "changes": [] }]);
        let bad = json!([{ "css": "p { background: url(x) }" }]);
        assert!(ask(json!({ "do": "save", "dir": dir, "site": "a.test", "calls": bad }))["error"].as_str().unwrap().contains("can't load"));
        assert_eq!(ask(json!({ "do": "save", "dir": dir, "site": "a.test", "calls": css })), json!({ "ok": true }));
        std::fs::write(dir.join("lenses/evil.json"), json!({ "version": 1, "site": "b.test", "calls": bad }).to_string()).unwrap();
        let got = &ask(json!({ "do": "load", "dir": dir }))["ok"];
        assert_eq!(got["kept"][0]["calls"], css);
        assert_eq!(got["kept"].as_array().unwrap().len(), 1);
        assert_eq!(got["wrong"].as_array().unwrap().len(), 1);
        assert!(got["script"].as_str().unwrap().contains("a.test") && !got["script"].as_str().unwrap().contains("b.test"));
        assert_eq!(ask(json!({ "do": "forget", "dir": dir, "site": "a.test" })), json!({ "ok": true }));
        assert_eq!(ask(json!({ "do": "load", "dir": dir }))["ok"]["script"], "");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_theme_from_the_mac_stays_in_the_file() {
        let dir = std::env::temp_dir().join(format!("morph-phone-theme-{}", std::process::id()));
        let css = |c: &str| json!({ "css": format!("p {{ color: {c} }}"), "changes": [] });
        Kept::new("a.test", &json!([{ "theme": "sweater" }, css("red")])).unwrap().save(&dir).unwrap();
        assert_eq!(ask(json!({ "do": "load", "dir": dir }))["ok"]["kept"][0]["calls"], json!([css("red")]));
        ask(json!({ "do": "save", "dir": dir, "site": "a.test", "calls": [css("blue")] }));
        assert_eq!(Kept::load_all(&dir).0[0].calls, [json!({ "theme": "sweater" }), css("blue")]);
        // Stopping leaves it too, and says so when it can't.
        assert_eq!(ask(json!({ "do": "forget", "dir": dir, "site": "a.test" })), json!({ "ok": true }));
        assert_eq!(Kept::load_all(&dir).0[0].calls, [json!({ "theme": "sweater" })]);
        ask(json!({ "do": "save", "dir": dir, "site": "a.test", "calls": [css("blue")] }));
        let forgotten = dir.join("lenses/a.test.json.forgotten");
        std::fs::remove_file(&forgotten).unwrap();
        std::fs::create_dir_all(forgotten.join("in the way")).unwrap();
        assert!(ask(json!({ "do": "forget", "dir": dir, "site": "a.test" }))["error"].is_string());
        assert_eq!(Kept::load_all(&dir).0[0].calls.len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nonsense_gets_a_reason() {
        for v in [json!(null), json!({}), json!({ "do": "rm" }), json!({ "do": "save", "site": "a.test" }), json!({ "do": "forget", "dir": "/tmp", "site": "../x\u{0}" })] {
            let a = ask(v.clone());
            assert!(a["error"].is_string() || a["ok"] == false, "{v}: {a}");
        }
        assert!(unsafe { !morph_ask(std::ptr::null()).is_null() });
    }
}
