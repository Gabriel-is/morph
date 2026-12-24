//! CDP without Chromium's TCP debugging server (docs/design/security.md, S1).
//!
//! Chromium speaks browser-level CDP to the shell over `--remote-debugging-pipe`:
//! two pipes inside this process, on fds 3 (Chromium reads) and 4 (Chromium
//! writes), NUL-delimited JSON. Nothing outside the process can reach them.
//! (CEF's in-process `send_dev_tools_message` was tried first, but it is
//! attached to one *page*: browser-level `Target.setAutoAttach` doesn't
//! work there and `Target.attachToBrowserTarget` is "Not allowed", so
//! Playwright saw no pages.)
//!
//! The hub multiplexes that one connection to any number of authenticated
//! clients:
//! - message ids are remapped per client, so replies reach whoever asked;
//! - events for a page session go to the client that opened the session,
//!   other events go to every client;
//! - each client has its own writer thread, so a slow client never holds up
//!   the others or the pipe reader.
//!
//! Front ends: a private unix socket (this file) and an opt-in loopback
//! WebSocket (`loopback.rs`). Both require the per-launch token.

use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::FromRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};

static PATH: OnceLock<PathBuf> = OnceLock::new();

/// Our write end of the pipe Chromium reads CDP from (fd 3 in Chromium's view).
static TO_CHROME: OnceLock<Mutex<File>> = OnceLock::new();
/// Our read end of the pipe Chromium writes to (fd 4); taken by `start`.
static FROM_CHROME: Mutex<Option<File>> = Mutex::new(None);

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
    /// The client that turned on browser-level `Target.setAutoAttach`.
    /// Chromium keeps one auto-attach state for our single DevTools channel,
    /// so it is shared; sessions it creates belong to this client.
    auto_attach: Option<u64>,
    /// targetId -> clients waiting on their own browser-level
    /// `Target.attachToTarget`, oldest first. Chromium sends the
    /// `attachedToTarget` event *before* the reply that names the session,
    /// so this says whose it is; without it the event went to every client,
    /// and Playwright failed on a second session for a page it already had.
    attaching: HashMap<String, std::collections::VecDeque<u64>>,
}

/// Write one message to Chromium (any thread). Blocks only if Chromium
/// stops reading; the UI thread never calls this.
fn post(msg: &Value) {
    let Some(pipe) = TO_CHROME.get() else { return };
    let mut bytes = msg.to_string().into_bytes();
    bytes.push(0);
    if let Err(e) = pipe.lock().unwrap().write_all(&bytes) {
        log!("morph: CDP pipe write failed: {e}");
    }
}

static HUB: Mutex<Option<Hub>> = Mutex::new(None);
static NEXT_CLIENT: AtomicU64 = AtomicU64::new(1);
/// Source of the ids the browser sees. Every client id is replaced, so these
/// never collide with ids clients pick. Chromium rejects ids that don't fit a
/// 32-bit int ("Message must have integer 'id' property"), so they wrap.
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn next_id() -> u64 {
    1 + NEXT_ID.fetch_add(1, Ordering::Relaxed) % (i32::MAX as u64 - 1)
}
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

/// Remove a client and everything routed to it. Its page sessions are
/// detached and its auto-attach is switched off: the browser channel outlives
/// every client, and a leftover `waitForDebuggerOnStart` would leave each new
/// tab paused forever.
pub fn unregister(client: u64) {
    let (empty, orphaned, auto) = with_hub(|h| {
        h.clients.remove(&client);
        h.pending.retain(|_, (c, _)| *c != client);
        for waiting in h.attaching.values_mut() {
            waiting.retain(|c| *c != client);
        }
        let orphaned: Vec<String> = h.sessions.iter().filter(|(_, c)| **c == client).map(|(s, _)| s.clone()).collect();
        h.sessions.retain(|_, c| *c != client);
        let auto = h.auto_attach == Some(client);
        if auto {
            h.auto_attach = None;
        }
        (h.clients.is_empty(), orphaned, auto)
    });
    if auto {
        to_browser(serde_json::json!({
            "method": "Target.setAutoAttach",
            "params": { "autoAttach": false, "waitForDebuggerOnStart": false, "flatten": true },
        }));
    }
    for sid in orphaned {
        to_browser(serde_json::json!({ "method": "Target.detachFromTarget", "params": { "sessionId": sid } }));
    }
    if empty {
        *IDLE_SINCE.lock().unwrap() = Some(std::time::Instant::now());
    }
}

/// A message of the hub's own: its reply matches no client and is dropped.
fn to_browser(mut msg: Value) {
    msg["id"] = Value::from(next_id());
    post(&msg);
}

/// A CDP message from `client`: give it a global id and send it to the browser.
pub fn from_client(client: u64, line: &str) {
    let Ok(mut msg) = serde_json::from_str::<Value>(line) else { return };
    if !msg.is_object() {
        return;
    }
    let own_id = msg.get("id").cloned();
    // Morph's own methods (kept page remixes), never sent to Chromium.
    if let Some(method) = msg["method"].as_str().filter(|m| m.starts_with("Morph.")) {
        let own_id = own_id.unwrap_or_default();
        let session = msg.get("sessionId").cloned();
        crate::lenses::call(method, &msg["params"], move |answer| {
            let mut reply = match answer {
                Ok(result) => serde_json::json!({ "id": own_id, "result": result }),
                Err(message) => serde_json::json!({ "id": own_id, "error": { "code": -32000, "message": message } }),
            };
            // Clients match replies by session too.
            if let Some(s) = session {
                reply["sessionId"] = s;
            }
            with_hub(|h| h.clients.get(&client).map(|c| c.tx.send(reply.to_string())));
        });
        return;
    }
    if own_id.is_some() {
        msg["id"] = Value::from(next_id());
    }
    with_hub(|h| {
        if let Some(own_id) = own_id {
            h.pending.insert(msg["id"].as_u64().unwrap_or_default(), (client, own_id));
        }
        if msg["method"] == "Target.attachToTarget" && msg.get("sessionId").is_none() {
            if let Some(target) = msg["params"]["targetId"].as_str() {
                h.attaching.entry(target.to_string()).or_default().push_back(client);
            }
        }
        if msg["method"] == "Target.setAutoAttach" && msg.get("sessionId").is_none() {
            if msg["params"]["autoAttach"].as_bool() == Some(true) {
                h.auto_attach = Some(client);
            } else if h.auto_attach == Some(client) {
                h.auto_attach = None;
            }
        }
    });
    post(&msg);
}

/// A message from the browser: route it to the right client(s).
fn to_clients(raw: &[u8]) {
    let Ok(mut msg) = serde_json::from_slice::<Value>(raw) else { return };
    with_hub(|h| {
        let id = msg.get("id").and_then(Value::as_u64);
        if let Some(global) = id {
            // A reply: back to the client that asked, under its own id.
            let Some((client, own_id)) = h.pending.remove(&global) else { return };
            if let Some(sid) = msg["result"]["sessionId"].as_str() {
                h.sessions.insert(sid.to_string(), client); // attachToTarget
            }
            // Its event never came (an error, say): stop waiting for it.
            h.attaching.retain(|_, waiting| {
                if msg.get("error").is_some() {
                    if let Some(i) = waiting.iter().position(|c| *c == client) {
                        waiting.remove(i);
                    }
                }
                !waiting.is_empty()
            });
            msg["id"] = own_id;
            if let Some(c) = h.clients.get(&client) {
                let _ = c.tx.send(msg.to_string());
            }
            return;
        }
        // An event: to the session's owner if it belongs to one, else to all.
        let session = msg.get("sessionId").and_then(Value::as_str).map(str::to_string);
        // Browser-level attach and detach events go only to the client that
        // owns the session they're about.
        let mut about: Option<u64> = None;
        if msg["method"] == "Target.attachedToTarget" && session.is_none() {
            let target = msg["params"]["targetInfo"]["targetId"].as_str().unwrap_or_default();
            let explicit = h.attaching.get_mut(target).and_then(|w| w.pop_front());
            h.attaching.retain(|_, w| !w.is_empty());
            if let (Some(client), Some(child)) = (explicit, msg["params"]["sessionId"].as_str()) {
                h.sessions.insert(child.to_string(), client);
            }
        }
        if msg["method"] == "Target.attachedToTarget" {
            // Auto-attached sessions belong to the client owning the parent
            // session, or (browser level) to the client that turned
            // auto-attach on. An explicit attachToTarget's reply, which comes
            // after this event, overrides that.
            if let Some(child) = msg["params"]["sessionId"].as_str() {
                let owner = match session.as_deref() {
                    Some(parent) => h.sessions.get(parent).copied(),
                    None => h.auto_attach,
                };
                if let Some(owner) = owner {
                    h.sessions.entry(child.to_string()).or_insert(owner);
                }
            }
        }
        if session.is_none() && matches!(msg["method"].as_str(), Some("Target.attachedToTarget" | "Target.detachedFromTarget")) {
            about = msg["params"]["sessionId"].as_str().and_then(|s| h.sessions.get(s)).copied();
        }
        let text = msg.to_string();
        if let Some(owner) = about {
            if let Some(c) = h.clients.get(&owner) {
                let _ = c.tx.send(text);
            }
            if msg["method"] == "Target.detachedFromTarget" {
                if let Some(gone) = msg["params"]["sessionId"].as_str() {
                    h.sessions.remove(gone);
                }
            }
            return;
        }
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
        if msg["method"] == "Target.detachedFromTarget" {
            if let Some(gone) = msg["params"]["sessionId"].as_str() {
                h.sessions.remove(gone);
            }
        }
    });
}

// ------------------------------------------------------------- the pipe ---

/// Move a fresh fd to 10 or above, close-on-exec, closing the original.
fn high(fd: i32) -> Result<i32, String> {
    // SAFETY: fcntl/close on fds we just created.
    let moved = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 10) };
    if moved < 0 {
        return Err(format!("cannot move fd: {}", std::io::Error::last_os_error()));
    }
    unsafe { libc::close(fd) };
    Ok(moved)
}

/// Before CEF initialises: make the two pipes, put Chromium's ends on fds 3
/// and 4, and keep ours (close-on-exec, so helpers never inherit them). Any
/// fd the caller passed on 3 or 4 (the lifeline) must have been moved first.
pub fn open_pipe() -> Result<(), String> {
    let mut a = [0i32; 2]; // Chromium reads a[0]; we write a[1]
    let mut b = [0i32; 2]; // Chromium writes b[1]; we read b[0]
    // SAFETY: pipe fills two fds into each array.
    if unsafe { libc::pipe(a.as_mut_ptr()) } != 0 || unsafe { libc::pipe(b.as_mut_ptr()) } != 0 {
        return Err(format!("cannot create CDP pipes: {}", std::io::Error::last_os_error()));
    }
    // Move all four out of the way first: pipe() may have handed out 3 or 4.
    let (chrome_in, ours_out, ours_in, chrome_out) = (high(a[0])?, high(a[1])?, high(b[0])?, high(b[1])?);
    // SAFETY: dup2 onto the fixed fds Chromium's pipe handler reads; then
    // drop the high copies of Chromium's ends.
    unsafe {
        if libc::dup2(chrome_in, 3) < 0 || libc::dup2(chrome_out, 4) < 0 {
            return Err(format!("cannot set up CDP pipe fds: {}", std::io::Error::last_os_error()));
        }
        libc::close(chrome_in);
        libc::close(chrome_out);
    }
    // SAFETY: we own these fds from here on.
    let _ = TO_CHROME.set(Mutex::new(unsafe { File::from_raw_fd(ours_out) }));
    *FROM_CHROME.lock().unwrap() = Some(unsafe { File::from_raw_fd(ours_in) });
    Ok(())
}

/// True once `open_pipe` succeeded (then Chromium gets `--remote-debugging-pipe`).
pub fn pipe_ready() -> bool {
    TO_CHROME.get().is_some()
}

/// Read Chromium's NUL-delimited messages and route them.
fn read_pipe(from: File) {
    let mut reader = BufReader::with_capacity(1 << 16, from);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(0, &mut buf) {
            Ok(0) => break,
            Ok(_) => {
                if buf.last() == Some(&0) {
                    buf.pop();
                }
                to_clients(&buf);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    log!("morph: CDP pipe closed by Chromium");
}

// ------------------------------------------------------- unix socket front ---

/// The socket, created under `early_path` but not yet accepting connections.
static BOUND: Mutex<Option<socket2::Socket>> = Mutex::new(None);
/// The socket at `PATH` is ours.
static SERVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Longest socket path we can take: the 104-byte limit, less the NUL and the
/// `early_path` suffix.
pub const MAX_PATH: usize = 99;

/// Where the socket sits until it's listening. Clients take the file at the
/// real path to mean Morph is ready, so it's renamed there only then.
fn early_path(path: &std::path::Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".new");
    p.into()
}

fn is_socket(path: &std::path::Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket())
}

/// Create the socket for `path`. Call before CEF starts: the owner-only
/// mode comes from the umask, which is process-wide, and a folder Chromium
/// makes under it (0600, no `x`) is unusable for good. That cost profiles
/// their `Local Storage` when this ran after Chromium's threads were up.
pub fn configure(path: PathBuf) {
    let _ = PATH.set(path.clone());
    // Never chmod the parent: with --cdp-socket it may be a folder of yours.
    // Whatever is at `path` itself stays until `start` can replace it.
    let early = early_path(&path);
    if is_socket(&early) {
        let _ = std::fs::remove_file(&early);
    }
    // Bind under umask 0177 so the socket is 0600 from birth (no window).
    // SAFETY: umask only changes this process's file-creation mask.
    let old_umask = unsafe { libc::umask(0o177) };
    let bound = socket2::Socket::new(socket2::Domain::UNIX, socket2::Type::STREAM, None)
        .and_then(|s| s.bind(&socket2::SockAddr::unix(&early)?).map(|()| s));
    // SAFETY: restoring the previous mask.
    unsafe { libc::umask(old_umask) };
    match bound {
        Ok(s) => *BOUND.lock().unwrap() = Some(s),
        Err(e) => log!("morph: cdp socket disabled: {e}"),
    }
}

pub fn enabled() -> bool {
    PATH.get().is_some()
}

/// Once the first browser exists: read the pipe, then serve the unix socket
/// (and the loopback, if enabled).
pub fn start() {
    let Some(from) = FROM_CHROME.lock().unwrap().take() else {
        log!("morph: cdp socket disabled: no CDP pipe");
        return;
    };
    std::thread::spawn(move || read_pipe(from));
    *IDLE_SINCE.lock().unwrap() = Some(std::time::Instant::now());
    crate::loopback::start();

    let (Some(path), Some(socket)) = (PATH.get(), BOUND.lock().unwrap().take()) else { return };
    // With --cdp-socket the path may be in use: replace only a dead socket,
    // never another Morph's or another kind of file.
    let dead = |e: std::io::Error| e.kind() == std::io::ErrorKind::ConnectionRefused;
    if is_socket(path) && std::os::unix::net::UnixStream::connect(path).is_err_and(dead) {
        let _ = std::fs::remove_file(path);
    }
    let ready = socket.listen(128).and_then(|()| {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, format!("{} is in use", path.display())));
        }
        std::fs::rename(early_path(path), path)?;
        SERVING.store(true, Ordering::Relaxed);
        Ok(())
    });
    if let Err(e) = ready {
        let _ = std::fs::remove_file(early_path(path));
        // Don't advertise a socket that isn't ours: clients would find our
        // token for someone else's Morph. The loopback still needs the file.
        if !crate::loopback::enabled() {
            crate::runtime::cleanup();
        }
        log!("morph: cdp socket disabled: {e}");
        return;
    }
    let listener = UnixListener::from(std::os::fd::OwnedFd::from(socket));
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
    // S1: a visible Morph asks the person first (approval.rs).
    let peer = match crate::approval::peer_pid(&stream) {
        Some(pid) => crate::approval::Peer::from_pid(pid),
        None => crate::approval::Peer { pid: None, label: "an unknown program".into(), key: None },
    };
    if crate::approval::needs_asking(&peer) {
        let note = serde_json::json!({ "morph.auth": "pending", "message": "waiting for the person at Morph to allow this connection (60 s)" });
        let _ = stream.write_all(format!("{note}\n").as_bytes());
    }
    if !crate::approval::approve(&peer) {
        return refuse(&mut stream, -32003, "not allowed: the person at Morph refused this client, or didn't answer within 60 s");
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
        // Only our own: if the path was in use, the socket there isn't ours.
        if SERVING.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(p);
        }
        if BOUND.lock().is_ok_and(|b| b.is_some()) {
            let _ = std::fs::remove_file(early_path(p));
        }
    }
    crate::runtime::cleanup();
}
