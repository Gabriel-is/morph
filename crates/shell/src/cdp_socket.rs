//! LAB (lab/cdp-socket): serve CDP on a private Unix socket using CEF's
//! in-process DevTools API, so no TCP debugging port is needed.
//! `--cdp-socket=<path>`: parent dir is created 0700, socket file 0600.
//! One client at a time; newline-delimited JSON both ways.

use cef::*;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static PATH: OnceLock<PathBuf> = OnceLock::new();
static CLIENT: Mutex<Option<UnixStream>> = Mutex::new(None);

pub fn configure(path: PathBuf) {
    let _ = PATH.set(path);
}

pub fn enabled() -> bool {
    PATH.get().is_some()
}

wrap_dev_tools_message_observer! {
    pub struct SocketObserver;

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(&self, _browser: Option<&mut Browser>, message: Option<&[u8]>) -> ::std::os::raw::c_int {
            if let (Some(msg), Ok(mut guard)) = (message, CLIENT.lock()) {
                if let Some(stream) = guard.as_mut() {
                    let ok = stream.write_all(msg).and_then(|_| stream.write_all(b"\n"));
                    if ok.is_err() {
                        *guard = None;
                    }
                }
            }
            1 // handled: we forward the raw message ourselves
        }
    }
}

wrap_task! {
    pub struct SendTask {
        message: Vec<u8>,
    }

    impl Task {
        fn execute(&self) {
            if let Some(host) = crate::app::first_browser_host() {
                host.send_dev_tools_message(Some(&self.message));
            }
        }
    }
}

/// Called on the UI thread once the browser exists. Keeps the observer
/// registration alive for the life of the process.
pub fn start(host: &BrowserHost) {
    let Some(path) = PATH.get().cloned() else { return };
    let mut observer = SocketObserver::new();
    let registration = host.add_dev_tools_message_observer(Some(&mut observer));
    std::mem::forget(registration);

    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("morph: cdp socket disabled: {e}");
            return;
        }
    };
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    eprintln!("morph: CDP on unix socket {}", path.display());
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(stream) = conn else { continue };
            let Ok(writer) = stream.try_clone() else { continue };
            *CLIENT.lock().unwrap() = Some(writer);
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                let mut task = SendTask::new(line.into_bytes());
                post_task(ThreadId::UI, Some(&mut task));
            }
            *CLIENT.lock().unwrap() = None;
        }
    });
}
