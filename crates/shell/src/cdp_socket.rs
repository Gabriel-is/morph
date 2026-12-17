//! CDP without Chromium's TCP debugging server (docs/design/security.md, S2).
//!
//! The shell drives its own browser through CEF's in-process DevTools API
//! (`send_dev_tools_message` + a message observer) and multiplexes that one
//! channel to any number of authenticated clients:
//! - message ids are remapped per client, so replies reach whoever asked;
//! - events for a page session go to the client that opened the session,
//!   other events go to every client;
//! - each client has its own writer thread, so a slow client never blocks
//!   the browser's UI thread.
//!
//! Front ends: a private unix socket (this file) and an opt-in loopback
//! WebSocket (`loopback.rs`). Both require the per-launch token.

use cef::*;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};

static PATH: OnceLock<PathBuf> = OnceLock::new();

thread_local! {
    /// Keeps the observer registered for the browser's lifetime (UI thread).
    static REGISTRATION: RefCell<Option<Registration>> = const { RefCell::new(None) };
}

// ---------------------------------------------------------------- the hub ---

/// One connected client: where its outbound messages go.
struct Client {
    tx: mpsc::Sender<String>,
}

#[derive(Default)]
struct Hub {
    clients: HashMap<u64, Client>,
    /// global id -> (client, the client's own id)
    pending: HashMap<u64, (u64, Value)>,
    /// CDP sessionId -> owning client
    sessions: HashMap<String, u64>,
}

static HUB: Mutex<Option<Hub>> = Mutex::new(None);
static NEXT_CLIENT: AtomicU64 = AtomicU64::new(1);
/// Global ids start high so they never collide with ids clients pick.
static NEXT_ID: AtomicU64 = AtomicU64::new(1 << 40);
/// When the last client left (None while any is connected, or before start).
static IDLE_SINCE: Mutex<Option<std::time::Instant>> = Mutex::new(None);

fn with_hub<R>(f: impl FnOnce(&mut Hub) -> R) -> R {
    let mut guard = HUB.lock().unwrap();
    f(guard.get_or_insert_with(Hub::default))
}

/// How long there has been no client, or None if one is connected.
pub fn idle_since() -> Option<std::time::Instant> {
    *IDLE_SINCE.lock().unwrap()
}

/// Add a client; returns its id and the receiver its writer thread drains.
pub fn register() -> (u64, mpsc::Receiver<String>) {
    let (tx, rx) = mpsc::channel();
    let id = NEXT_CLIENT.fetch_add(1, Ordering::Relaxed);
    with_hub(|h| h.clients.insert(id, Client { tx }));
    *IDLE_SINCE.lock().unwrap() = None;
    (id, rx)
}

/// Remove a client and everything routed to it.
pub fn unregister(client: u64) {
    let empty = with_hub(|h| {
        h.clients.remove(&client);
        h.pending.retain(|_, (c, _)| *c != client);
        h.sessions.retain(|_, c| *c != client);
        h.clients.is_empty()
    });
    if empty {
        *IDLE_SINCE.lock().unwrap() = Some(std::time::Instant::now());
    }
}

/// A CDP message from `client`: give it a global id and send it to the browser.
pub fn from_client(client: u64, line: &str) {
    let Ok(mut msg) = serde_json::from_str::<Value>(line) else { return };
    if let Some(own_id) = msg.get("id").cloned() {
        let global = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        msg["id"] = Value::from(global);
        with_hub(|h| h.pending.insert(global, (client, own_id)));
    }
    let mut task = SendTask::new(msg.to_string().into_bytes());
    post_task(ThreadId::UI, Some(&mut task));
}

/// A message from the browser: route it to the right client(s).
fn to_clients(raw: &[u8]) {
    let Ok(mut msg) = serde_json::from_slice::<Value>(raw) else { return };
    with_hub(|h| {
        if let Some(global) = msg.get("id").and_then(Value::as_u64) {
            // A reply: back to the client that asked, under its own id.
            let Some((client, own_id)) = h.pending.remove(&global) else { return };
            if let Some(sid) = msg["result"]["sessionId"].as_str() {
                h.sessions.insert(sid.to_string(), client); // attachToTarget
            }
            msg["id"] = own_id;
            if let Some(c) = h.clients.get(&client) {
                let _ = c.tx.send(msg.to_string());
            }
            return;
        }
        // An event: to the session's owner if it belongs to one, else to all.
        let session = msg.get("sessionId").and_then(Value::as_str).map(str::to_string);
        if msg["method"] == "Target.attachedToTarget" {
            // Auto-attached sessions belong to the client owning the parent session.
            if let (Some(child), Some(parent)) = (msg["params"]["sessionId"].as_str(), session.as_deref()) {
                if let Some(&owner) = h.sessions.get(parent) {
                    h.sessions.insert(child.to_string(), owner);
                }
            }
        }
        let text = msg.to_string();
        match session.as_deref().and_then(|s| h.sessions.get(s)) {
            Some(owner) => {
                if let Some(c) = h.clients.get(owner) {
                    let _ = c.tx.send(text);
                }
            }
            None => {
                for c in h.clients.values() {
                    let _ = c.tx.send(text.clone());
                }
            }
        }
    });
}

wrap_dev_tools_message_observer! {
    pub struct HubObserver;

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(&self, _browser: Option<&mut Browser>, message: Option<&[u8]>) -> ::std::os::raw::c_int {
            if let Some(m) = message {
                to_clients(m); // only channel sends: never blocks the UI thread
            }
            1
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

// ------------------------------------------------------- unix socket front ---

pub fn configure(path: PathBuf) {
    let _ = PATH.set(path);
}

pub fn enabled() -> bool {
    PATH.get().is_some()
}

/// UI thread, once the first browser exists: register the observer, then
/// serve the unix socket (and the loopback, if enabled).
pub fn start(host: &BrowserHost) {
    let mut observer = HubObserver::new();
    let registration = host.add_dev_tools_message_observer(Some(&mut observer));
    REGISTRATION.with(|r| *r.borrow_mut() = registration);
    *IDLE_SINCE.lock().unwrap() = Some(std::time::Instant::now());
    crate::loopback::start();

    let Some(path) = PATH.get().cloned() else { return };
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
    let tcp = if crate::loopback::enabled() { " (+ loopback)" } else { " (no TCP port)" };
    log!("morph: CDP on unix socket {}{tcp}", path.display());
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(stream) = conn else { continue };
            // Each connection on its own thread: a slow or hostile client can
            // never hold up the accept loop.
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

/// One unix client: same-uid check, token handshake, then pump lines both ways.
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
    if stream.write_all(b"{\"morph.auth\":\"ok\"}\n").is_err() {
        return;
    }
    let Ok(mut writer) = stream.try_clone() else { return };
    let (client, rx) = register();
    std::thread::spawn(move || {
        for msg in rx {
            if writer.write_all(msg.as_bytes()).and_then(|_| writer.write_all(b"\n")).is_err() {
                break;
            }
        }
    });
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        if !line.trim().is_empty() {
            from_client(client, &line);
        }
    }
    unregister(client); // drops the sender, which ends the writer thread
}

enum Auth {
    Ok,
    Missing,
    Bad,
}

fn auth_line(line: &str) -> Auth {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { return Auth::Missing };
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

/// Remove the socket and discovery files on shutdown.
pub fn cleanup() {
    if let Some(p) = PATH.get() {
        let _ = std::fs::remove_file(p);
    }
    crate::runtime::cleanup();
}
