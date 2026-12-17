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

    // Never chmod the parent: with --cdp-socket it may be a folder of yours.
    // Replace only a stale *socket* at the path, never another file type.
    {
        use std::os::unix::fs::FileTypeExt;
        if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_socket()) {
            let _ = std::fs::remove_file(&path);
        }
    }
    // Bind under umask 0177 so the socket is 0600 from birth (no window).
    // SAFETY: umask only changes this process's file-creation mask.
    let old_umask = unsafe { libc::umask(0o177) };
    let bound = UnixListener::bind(&path);
    // SAFETY: restoring the previous mask.
    unsafe { libc::umask(old_umask) };
    let listener = match bound {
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
            let Ok(stream) = conn else { continue };
            // Each connection is handled on its own thread, so a slow or
            // hostile client can never hold up the accept loop.
            std::thread::spawn(move || handle(stream));
        }
    });
}

/// Auth handshake limits: the whole first line within 3 s, at most 4 KiB.
const AUTH_DEADLINE: std::time::Duration = std::time::Duration::from_secs(3);
const AUTH_MAX: usize = 4096;

fn refuse(stream: &mut UnixStream, code: i32, msg: &str) {
    let line = serde_json::json!({ "error": { "code": code, "message": msg } }).to_string();
    let _ = stream.write_all(line.as_bytes()).and_then(|_| stream.write_all(b"\n"));
}

/// Read one line within a total deadline and size cap (no slow-drip stalls).
fn read_auth_line(stream: &mut UnixStream) -> Option<String> {
    use std::io::Read;
    let deadline = std::time::Instant::now() + AUTH_DEADLINE;
    let mut buf = Vec::with_capacity(128);
    let mut byte = [0u8; 1];
    loop {
        let left = deadline.checked_duration_since(std::time::Instant::now())?;
        let _ = stream.set_read_timeout(Some(left.max(std::time::Duration::from_millis(1))));
        match stream.read(&mut byte) {
            Ok(1) if byte[0] == b'\n' => break,
            Ok(1) => {
                buf.push(byte[0]);
                if buf.len() > AUTH_MAX {
                    return None;
                }
            }
            _ => return None, // EOF, timeout or error
        }
    }
    let _ = stream.set_read_timeout(None);
    String::from_utf8(buf).ok()
}

/// One client: same-uid check, token handshake, single-controller rule, then
/// pump its lines into the browser until it disconnects.
fn handle(mut stream: UnixStream) {
    if !same_uid(&stream) {
        refuse(&mut stream, -32000, "wrong user");
        return;
    }
    let first = read_auth_line(&mut stream).unwrap_or_default();
    match auth_line(&first) {
        Auth::Ok => {}
        Auth::Missing => return refuse(&mut stream, -32001, "auth required: send {\"morph.auth\": token} first"),
        Auth::Bad => return refuse(&mut stream, -32001, "bad token"),
    }
    {
        let mut slot = CLIENT.lock().unwrap();
        if slot.is_some() {
            return refuse(&mut stream, -32000, "another client is connected");
        }
        let _ = stream.write_all(b"{\"morph.auth\":\"ok\"}\n");
        let Ok(writer) = stream.try_clone() else { return };
        *slot = Some(writer);
        *IDLE_SINCE.lock().unwrap() = None;
    }
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        if !line.trim().is_empty() {
            let mut task = SendTask::new(line.into_bytes());
            post_task(ThreadId::UI, Some(&mut task));
        }
    }
    *CLIENT.lock().unwrap() = None;
    *IDLE_SINCE.lock().unwrap() = Some(std::time::Instant::now());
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
