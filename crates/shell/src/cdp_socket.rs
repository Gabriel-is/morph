//! CDP on a private unix socket (docs/design/security.md, decision S2).
//!
//! The shell drives its own browser through CEF's in-process DevTools API
//! (`send_dev_tools_message` + a message observer) and serves that on a unix
//! socket, so no TCP debugging port is needed. `--cdp-socket=<path>`: the
//! parent folder is made 0700 and the socket 0600. Newline-delimited JSON
//! both ways. One controller at a time: while a client is connected, others
//! get an error and are closed (no hijacking a session).

use cef::*;
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static PATH: OnceLock<PathBuf> = OnceLock::new();
static CLIENT: Mutex<Option<UnixStream>> = Mutex::new(None);
/// When the socket last became idle (no client); None while one is connected.
static IDLE_SINCE: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// How long the socket has had no client, or None if one is connected (or
/// the socket isn't serving yet).
pub fn idle_since() -> Option<std::time::Instant> {
    *IDLE_SINCE.lock().unwrap()
}

thread_local! {
    /// Keeps the observer registered for the browser's lifetime (UI thread).
    static REGISTRATION: RefCell<Option<Registration>> = const { RefCell::new(None) };
}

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
                    if stream.write_all(msg).and_then(|_| stream.write_all(b"\n")).is_err() {
                        *guard = None;
                    }
                }
            }
            1 // forwarded raw; CEF needn't parse it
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

/// UI thread, once the first browser exists.
pub fn start(host: &BrowserHost) {
    let Some(path) = PATH.get().cloned() else { return };
    let mut observer = SocketObserver::new();
    let registration = host.add_dev_tools_message_observer(Some(&mut observer));
    REGISTRATION.with(|r| *r.borrow_mut() = registration);

    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            log!("morph: cdp socket disabled: {e}");
            return;
        }
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    *IDLE_SINCE.lock().unwrap() = Some(std::time::Instant::now());
    let tcp = crate::CDP_TCP_PORT.get().copied().unwrap_or(0);
    if tcp == 0 {
        log!("morph: CDP on unix socket {} (no TCP port)", path.display());
    } else {
        log!("morph: CDP on unix socket {} (TCP also on 127.0.0.1:{tcp})", path.display());
    }
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut stream) = conn else { continue };
            // Same user only (peer credentials from the kernel).
            if !same_uid(&stream) {
                let _ = stream.write_all(b"{\"error\":{\"code\":-32000,\"message\":\"wrong user\"}}\n");
                continue;
            }
            // First line must be {"morph.auth": "<token>"} (from the discovery file).
            let mut reader = match stream.try_clone() {
                Ok(r) => BufReader::new(r),
                Err(_) => continue,
            };
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(3)));
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let _ = stream.set_read_timeout(None);
            match auth_line(&first) {
                Auth::Ok => {}
                Auth::Missing => {
                    let _ = stream.write_all(b"{\"error\":{\"code\":-32001,\"message\":\"auth required: send {\\\"morph.auth\\\": token} first\"}}\n");
                    continue;
                }
                Auth::Bad => {
                    let _ = stream.write_all(b"{\"error\":{\"code\":-32001,\"message\":\"bad token\"}}\n");
                    continue;
                }
            }
            {
                let mut slot = CLIENT.lock().unwrap();
                if slot.is_some() {
                    let _ = stream.write_all(b"{\"error\":{\"code\":-32000,\"message\":\"another client is connected\"}}\n");
                    continue; // dropping the stream closes it
                }
                let _ = stream.write_all(b"{\"morph.auth\":\"ok\"}\n");
                let Ok(writer) = stream.try_clone() else { continue };
                *slot = Some(writer);
                *IDLE_SINCE.lock().unwrap() = None;
            }
            // Serve the controller on its own thread so further connection
            // attempts are answered (refused) immediately.
            std::thread::spawn(move || {
                for line in reader.lines() {
                    let Ok(line) = line else { break };
                    if !line.trim().is_empty() {
                        let mut task = SendTask::new(line.into_bytes());
                        post_task(ThreadId::UI, Some(&mut task));
                    }
                }
                *CLIENT.lock().unwrap() = None;
                *IDLE_SINCE.lock().unwrap() = Some(std::time::Instant::now());
            });
        }
    });
}

enum Auth {
    Ok,
    Missing,
    Bad,
}

fn auth_line(line: &str) -> Auth {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else { return Auth::Missing };
    match v.get("morph.auth").and_then(|t| t.as_str()) {
        Some(t) if crate::runtime::token_matches(t) => Auth::Ok,
        Some(_) => Auth::Bad,
        None => Auth::Missing,
    }
}

fn same_uid(stream: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: getpeereid writes the peer's credentials into our locals.
    let ok = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } == 0;
    // SAFETY: getuid has no preconditions.
    ok && uid == unsafe { libc::getuid() }
}

/// Remove the socket file on shutdown.
pub fn cleanup() {
    if let Some(p) = PATH.get() {
        let _ = std::fs::remove_file(p);
    }
    crate::runtime::cleanup();
}
