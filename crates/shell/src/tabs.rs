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

/// Answers even if the tab never comes: CEF then drops the client this is in.
struct Answer(Option<Reply>);

impl Answer {
    fn send(mut self, made: Result<String, String>) {
        if let Some(f) = self.0.take() {
            f(made);
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f(Err("the tab could not be opened".into()));
        }
    }
}

static CONFIG: OnceLock<Config> = OnceLock::new();
static WANTED: Mutex<Vec<(String, Reply)>> = Mutex::new(Vec::new());

pub fn configure(config: &Config) {
    let _ = CONFIG.set(config.clone());
}

wrap_task! {
    struct OpenTask;

    impl Task {
        fn execute(&self) {
            let wanted = std::mem::take(&mut *WANTED.lock().unwrap());
            for (url, reply) in wanted {
                let answer = Answer(Some(reply));
                let Some(config) = CONFIG.get() else {
                    answer.send(Err("not ready".into()));
                    continue;
                };
                // Nothing would close it, so Morph couldn't quit.
                if crate::app::closing() {
                    answer.send(Err("Morph is quitting".into()));
                    continue;
                }
                let mut client = crate::app::client(Some(Box::new(move |browser| {
                    crate::marks::target_id(browser, move |id| answer.send(id.ok_or_else(|| "the tab closed at once".into())));
                })));
                if !crate::surface::create_browser(&Config { url, ..config.clone() }, &mut client) {
                    log!("morph: CEF would not open a tab");
                }
            }
        }
    }
}

/// Open an off-screen tab. `reply` gets its DevTools target id. Any thread.
pub fn open(url: String, reply: impl FnOnce(Result<String, String>) + Send + 'static) {
    WANTED.lock().unwrap().push((url, Box::new(reply)));
    post_task(ThreadId::UI, Some(&mut OpenTask::new()));
}
