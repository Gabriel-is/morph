//! `Target.createTarget` for off-screen Morph.
//!
//! Chromium answers it with a Chrome window: a real one, on the screen of
//! whoever is there, outside Morph's own handlers (so without its request
//! blocker), and never closed when Morph quits, which then took the full
//! shutdown deadline. So off-screen the CDP hub sends the request here, and
//! the tab is made like Morph's first one.

use crate::config::Config;
use cef::*;
use std::sync::{Mutex, OnceLock};

type Reply = Box<dyn FnOnce(Result<String, String>) + Send>;

static CONFIG: OnceLock<Config> = OnceLock::new();
static WANTED: Mutex<Vec<(String, Reply)>> = Mutex::new(Vec::new());

pub fn configure(config: &Config) {
    let _ = CONFIG.set(config.clone());
}

wrap_task! {
    struct OpenTask;

    impl Task {
        fn execute(&self) {
            for (url, reply) in std::mem::take(&mut *WANTED.lock().unwrap()) {
                let Some(config) = CONFIG.get() else {
                    reply(Err("not ready".into()));
                    continue;
                };
                let mut client = crate::app::client(Some(Box::new(move |browser| {
                    crate::marks::target_id(browser, move |id| reply(id.ok_or_else(|| "the tab closed at once".into())));
                })));
                crate::surface::create_browser(&Config { url, ..config.clone() }, &mut client);
            }
        }
    }
}

/// Open an off-screen tab. `reply` gets its DevTools target id. Any thread.
pub fn open(url: String, reply: impl FnOnce(Result<String, String>) + Send + 'static) {
    WANTED.lock().unwrap().push((url, Box::new(reply)));
    post_task(ThreadId::UI, Some(&mut OpenTask::new()));
}
