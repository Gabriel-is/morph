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
//! - off-screen, browser-level auto-attach (see `Auto`) and `createTarget`
//!   (tabs.rs) are Morph's own work;
//! - each client has its own writer thread, so a slow client never holds up
//!   the others or the pipe reader.
//!
//! Front ends: a private unix socket (this file) and an opt-in loopback
//! WebSocket (`loopback.rs`). Both require the per-launch token.

use serde_json::{Value, json};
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

struct Asker {
    client: u64,
    /// The client's own id for the message.
    id: Value,
    /// The target, if this is a browser-level `Target.attachToTarget`.
    attaching: Option<String>,
    /// The session, if this turns its `Page` events on or off, and which.
    listening: Option<(String, bool)>,
}

#[derive(Default)]
struct Hub {
    clients: HashMap<u64, Client>,
    /// global id -> who asked
    pending: HashMap<u64, Asker>,
    /// CDP sessionId -> owning client. Kept until the session has ended, even
    /// if its client left first: its last events are nobody else's.
    sessions: HashMap<String, u64>,
    /// CDP sessionId -> the target it's attached to.
    targets: HashMap<String, String>,
    /// Sessions with `Page` events on: their clients hear of dialogs.
    listening: std::collections::HashSet<String>,
    /// Sessions whose client wants to hear of dialogs but not answer them.
    leaving: std::collections::HashSet<String>,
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
    /// client -> the auto-attach the hub does for it.
    autos: HashMap<u64, Auto>,
    /// The hub's own browser sessions, until Chromium says they're gone.
    /// Clients never hear of them.
    own: std::collections::HashSet<String>,
    /// global id -> what a message of the hub's own was for.
    asked: HashMap<u64, Asked>,
}

/// Browser-level `Target.setAutoAttach`, done by the hub for one client.
///
/// While Chromium's own is on, every tab a page opens starts paused until the
/// client attaches, whatever `waitForDebuggerOnStart` says. Off-screen that
/// pause never ended (CEF 158), and it held the page that opened the tab too,
/// since they share a process: `window.open` froze both. So the hub watches
/// for new targets on a browser session of its own and attaches to each as it
/// appears. The price: a new tab isn't held for the client, so a script meant
/// to run before its first page may miss that page.
#[derive(Default)]
struct Auto {
    /// Tells this from one the client switched off earlier. Asking again
    /// while it's on carries it over.
    generation: u64,
    /// The hub's browser session, on which it hears of new targets.
    watch: Option<String>,
    filter: Option<Value>,
    /// Targets already attached for the client.
    targets: std::collections::HashSet<String>,
    /// Sessions this made; they end with it.
    sessions: Vec<String>,
    /// Targets being attached: sent and not answered yet.
    flying: std::collections::HashSet<String>,
    /// `Target.createTarget` replies kept until their target is attached.
    /// Chromium attaches first too, and Playwright's `newPage` relies on it.
    held: Vec<(String, Value)>,
    /// The client's own id for its request. It's answered once the targets
    /// that already exist are attached, as Chromium does.
    reply: Option<Value>,
    listed: bool,
}

enum Asked {
    /// A browser session for this client's auto-attach.
    Watch(u64),
    /// The targets that already exist.
    List(u64),
    Attach { client: u64, generation: u64, target: String },
    /// The end of a session.
    Detach(String),
    /// Nothing: by its answer, news of the new target has come down the pipe.
    Created { client: u64, id: Value, target: String },
}

/// Do browser-level auto-attach and `createTarget` here instead of in Chromium.
static OWN_TABS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn own_tabs() {
    OWN_TABS.store(true, Ordering::Relaxed);
}

pub fn offscreen() -> bool {
    OWN_TABS.load(Ordering::Relaxed)
}

/// Is a client listening for this page's dialogs? Then it answers them.
pub fn answers_dialogs(target: &str) -> bool {
    with_hub(|h| h.answers_dialogs(target))
}

impl Hub {
    fn answers_dialogs(&self, target: &str) -> bool {
        self.listening.iter().filter(|s| !self.leaving.contains(*s)).any(|s| {
            self.targets.get(s).is_some_and(|t| t == target) && self.sessions.get(s).is_some_and(|c| self.clients.contains_key(c))
        })
    }

    fn ended(&mut self, session: &str) {
        self.sessions.remove(session);
        self.targets.remove(session);
        self.listening.remove(session);
        self.leaving.remove(session);
    }

    /// A message of the hub's own, whose reply comes to `answered`.
    fn ask(&mut self, why: Asked, mut msg: Value) -> Value {
        let id = next_id();
        msg["id"] = Value::from(id);
        self.asked.insert(id, why);
        msg
    }

    fn detach(&mut self, session: String) -> Value {
        let msg = json!({ "method": "Target.detachFromTarget", "params": { "sessionId": session } });
        self.ask(Asked::Detach(session), msg)
    }

    fn tell(&self, client: u64, msg: &Value) {
        if let Some(c) = self.clients.get(&client) {
            let _ = c.tx.send(msg.to_string());
        }
    }

    /// The client's `Target.setAutoAttach`. Returns what to send to Chromium.
    fn auto(&mut self, client: u64, id: Value, params: &Value) -> Vec<Value> {
        if params["flatten"] != true {
            self.tell(client, &json!({ "id": id, "error": { "code": -32602, "message": "Morph needs flatten: true" } }));
            return vec![];
        }
        if params["autoAttach"] != true {
            let out = self.end_auto(client);
            self.tell(client, &json!({ "id": id, "result": {} }));
            return out;
        }
        let mut out = Vec::new();
        let old = self.autos.remove(&client).unwrap_or_else(|| Auto { generation: next_id(), ..Default::default() });
        out.extend(old.watch.map(|s| self.detach(s)));
        if let Some(id) = old.reply {
            self.tell(client, &json!({ "id": id, "result": {} }));
        }
        self.autos.insert(client, Auto {
            generation: old.generation,
            filter: params.get("filter").cloned(),
            targets: old.targets,
            sessions: old.sessions,
            flying: old.flying,
            held: old.held,
            reply: Some(id),
            ..Default::default()
        });
        out.push(self.ask(Asked::Watch(client), json!({ "method": "Target.attachToBrowserTarget" })));
        out
    }

    /// Stop attaching for a client, and end the sessions that made.
    fn end_auto(&mut self, client: u64) -> Vec<Value> {
        let Some(auto) = self.autos.remove(&client) else { return vec![] };
        if let Some(id) = auto.reply {
            self.tell(client, &json!({ "id": id, "result": {} }));
        }
        for (_, reply) in &auto.held {
            self.tell(client, reply);
        }
        let made = auto.sessions.into_iter().filter(|s| self.sessions.contains_key(s));
        let ending: Vec<String> = auto.watch.into_iter().chain(made).collect();
        ending.into_iter().map(|s| self.detach(s)).collect()
    }

    /// Chromium answered a message of the hub's own.
    fn answered(&mut self, why: Asked, msg: &Value) -> Vec<Value> {
        let session = msg["result"]["sessionId"].as_str().map(str::to_string);
        let client = match why {
            Asked::Watch(client) => {
                let Some(session) = session else {
                    if let Some(id) = self.autos.remove(&client).and_then(|a| a.reply) {
                        self.tell(client, &json!({ "id": id, "error": msg["error"] }));
                    }
                    return vec![];
                };
                self.own.insert(session.clone());
                // Replaced or switched off meanwhile: this session isn't needed.
                let Some(auto) = self.autos.get_mut(&client).filter(|a| a.watch.is_none()) else { return vec![self.detach(session)] };
                auto.watch = Some(session.clone());
                let mut params = json!({ "discover": true });
                if let Some(f) = &auto.filter {
                    params["filter"] = f.clone();
                }
                return vec![self.ask(Asked::List(client), json!({ "method": "Target.setDiscoverTargets", "params": params, "sessionId": session }))];
            }
            Asked::List(client) => {
                // For a watch since replaced: the new one's list is coming.
                let current = self.autos.get_mut(&client).filter(|a| a.watch.is_some() && a.watch.as_deref() == msg["sessionId"].as_str());
                let Some(auto) = current else { return vec![] };
                if let Some(error) = msg.get("error") {
                    let (watch, reply) = (auto.watch.take(), auto.reply.take());
                    let error = error.clone();
                    self.autos.remove(&client);
                    if let Some(id) = reply {
                        self.tell(client, &json!({ "id": id, "error": error }));
                    }
                    return watch.map(|s| self.detach(s)).into_iter().collect();
                }
                auto.listed = true;
                client
            }
            Asked::Created { client, id, target } => {
                self.deliver(client, json!({ "id": id, "result": { "targetId": target } }));
                return vec![];
            }
            Asked::Detach(session) => {
                // Its event, if it had one, came first.
                self.ended(&session);
                self.own.remove(&session);
                return vec![];
            }
            Asked::Attach { client, generation, target } => {
                match &session {
                    Some(s) => {
                        self.sessions.insert(s.clone(), client);
                    }
                    None => self.not_attaching(client, &target), // its event will never come
                }
                let Some(auto) = self.autos.get_mut(&client).filter(|a| a.generation == generation) else {
                    // Switched off, or the client left, while this was on its way.
                    return session.map(|s| self.detach(s)).into_iter().collect();
                };
                auto.flying.remove(&target);
                match session {
                    Some(s) => auto.sessions.push(s),
                    None => {
                        auto.targets.remove(&target);
                    }
                }
                let (ready, held) = std::mem::take(&mut auto.held).into_iter().partition(|(t, _)| *t == target);
                auto.held = held;
                let ready: Vec<(String, Value)> = ready;
                for (_, reply) in &ready {
                    self.tell(client, reply);
                }
                client
            }
        };
        let done = self.autos.get_mut(&client).filter(|a| a.listed && a.flying.is_empty()).and_then(|a| a.reply.take());
        if let Some(id) = done {
            self.tell(client, &json!({ "id": id, "result": {} }));
        }
        vec![]
    }

    /// A reply to the client; one naming a target still being attached for it
    /// waits for that.
    fn deliver(&mut self, client: u64, msg: Value) {
        if let (Some(target), Some(auto)) = (msg["result"]["targetId"].as_str(), self.autos.get_mut(&client)) {
            if auto.flying.contains(target) {
                auto.held.push((target.to_string(), msg));
                return;
            }
        }
        self.tell(client, &msg);
    }

    fn not_attaching(&mut self, client: u64, target: &str) {
        if let Some(waiting) = self.attaching.get_mut(target) {
            if let Some(i) = waiting.iter().position(|c| *c == client) {
                waiting.remove(i);
            }
            if waiting.is_empty() {
                self.attaching.remove(target);
            }
        }
    }

    /// An event on one of the hub's own browser sessions; `None` if `session`
    /// isn't one.
    fn watched(&mut self, session: &str, msg: &Value) -> Option<Vec<Value>> {
        if !self.own.contains(session) {
            return None;
        }
        // One being replaced or ended has nobody to attach for.
        let Some((&client, auto)) = self.autos.iter_mut().find(|(_, a)| a.watch.as_deref() == Some(session)) else { return Some(vec![]) };
        let info = &msg["params"]["targetInfo"];
        let Some(target) = info["targetId"].as_str() else { return Some(vec![]) };
        // Frames and workers of a page come through that page's session.
        let ours = !matches!(info["type"].as_str(), None | Some("browser" | "iframe" | "worker"));
        if msg["method"] != "Target.targetCreated" || !ours || !auto.targets.insert(target.to_string()) {
            return Some(vec![]);
        }
        let (target, generation) = (target.to_string(), auto.generation);
        auto.flying.insert(target.clone());
        self.attaching.entry(target.clone()).or_default().push_back(client);
        let attach = json!({ "method": "Target.attachToTarget", "params": { "targetId": target, "flatten": true } });
        Some(vec![self.ask(Asked::Attach { client, generation, target }, attach)])
    }
}

/// Write one message to Chromium (any thread). Blocks only if Chromium
/// stops reading, which it does on a thread of its own.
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
    let (empty, auto, ending) = with_hub(|h| {
        let mut ending = h.end_auto(client);
        h.clients.remove(&client);
        // An attach on its way still makes a session, which then has to end.
        h.pending.retain(|_, a| a.client != client || a.attaching.is_some());
        let sessions: Vec<String> = h.sessions.iter().filter(|(_, c)| **c == client).map(|(s, _)| s.clone()).collect();
        for s in sessions {
            if !ending.iter().any(|m| m["params"]["sessionId"] == s.as_str()) {
                ending.push(h.detach(s));
            }
        }
        let auto = h.auto_attach == Some(client);
        if auto {
            h.auto_attach = None;
        }
        (h.clients.is_empty(), auto, ending)
    });
    if auto {
        to_browser(serde_json::json!({
            "method": "Target.setAutoAttach",
            "params": { "autoAttach": false, "waitForDebuggerOnStart": false, "flatten": true },
        }));
    }
    ending.iter().for_each(post);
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
    // Morph's own methods, never sent to Chromium.
    if msg["method"] == "Morph.leaveDialogs" {
        let session = msg["sessionId"].as_str().unwrap_or_default().to_string();
        with_hub(|h| {
            if h.sessions.get(&session) == Some(&client) {
                h.leaving.insert(session.clone());
            }
            h.tell(client, &json!({ "id": own_id, "result": {}, "sessionId": session }));
        });
        return;
    }
    // The rest are about kept page remixes.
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
    if OWN_TABS.load(Ordering::Relaxed) && msg.get("sessionId").is_none() {
        let id = own_id.clone().unwrap_or_default();
        if msg["method"] == "Target.setAutoAttach" {
            let out = with_hub(|h| h.auto(client, id, &msg["params"]));
            out.iter().for_each(post);
            return;
        }
        // Another browser context (a private one) is something only Chromium
        // can make a tab in.
        if msg["method"] == "Target.createTarget" && msg["params"]["browserContextId"].is_null() {
            let url = msg["params"]["url"].as_str().filter(|u| !u.is_empty()).unwrap_or("about:blank").to_string();
            crate::tabs::open(url, move |made| {
                let out = with_hub(|h| match made {
                    Ok(target) => {
                        let ask = json!({ "method": "Target.getTargetInfo", "params": { "targetId": target } });
                        Some(h.ask(Asked::Created { client, id, target }, ask))
                    }
                    Err(e) => {
                        h.tell(client, &json!({ "id": id, "error": { "code": -32000, "message": e } }));
                        None
                    }
                });
                out.iter().for_each(post);
            });
            return;
        }
    }
    if own_id.is_some() {
        msg["id"] = Value::from(next_id());
    }
    with_hub(|h| {
        // Without an id its reply can't be matched, so neither can its session.
        if let Some(id) = own_id {
            let attach = msg["method"] == "Target.attachToTarget" && msg.get("sessionId").is_none();
            let attaching = msg["params"]["targetId"].as_str().filter(|_| attach).map(str::to_string);
            if let Some(target) = &attaching {
                h.attaching.entry(target.clone()).or_default().push_back(client);
            }
            let session = msg["sessionId"].as_str().map(str::to_string);
            let listening = match msg["method"].as_str() {
                Some("Page.enable") => session.zip(Some(true)),
                Some("Page.disable") => session.zip(Some(false)),
                _ => None,
            };
            h.pending.insert(msg["id"].as_u64().unwrap_or_default(), Asker { client, id, attaching, listening });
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
    let own = with_hub(|h| {
        if let Some(why) = msg.get("id").and_then(Value::as_u64).and_then(|id| h.asked.remove(&id)) {
            // Here, not on `attachedToTarget`: a client that left has no event.
            return Some(h.answered(why, &msg));
        }
        if msg["method"] == "Target.attachedToTarget" && msg.get("sessionId").is_none() && msg["params"]["targetInfo"]["type"] == "browser" {
            return h.asked.values().any(|a| matches!(a, Asked::Watch(_))).then(Vec::new);
        }
        if msg["method"] == "Target.detachedFromTarget" && h.own.remove(msg["params"]["sessionId"].as_str().unwrap_or_default()) {
            return Some(vec![]);
        }
        h.watched(msg.get("sessionId")?.as_str()?, &msg)
    });
    if let Some(out) = own {
        out.iter().for_each(post);
        return;
    }
    let mut late = None;
    with_hub(|h| {
        let id = msg.get("id").and_then(Value::as_u64);
        if let Some(global) = id {
            // A reply: back to the client that asked, under its own id.
            let Some(Asker { client, id, attaching, listening }) = h.pending.remove(&global) else { return };
            // Once Chromium has done it: before that the client hears nothing.
            match listening.filter(|(s, _)| msg.get("error").is_none() && h.sessions.get(s) == Some(&client)) {
                Some((s, true)) => {
                    h.listening.insert(s);
                }
                Some((s, false)) => {
                    h.listening.remove(&s);
                }
                None => {}
            }
            if let Some(target) = attaching.filter(|_| msg.get("error").is_some()) {
                h.not_attaching(client, &target); // its event will never come
            }
            if let Some(sid) = msg["result"]["sessionId"].as_str() {
                h.sessions.insert(sid.to_string(), client); // attachToTarget
                if !h.clients.contains_key(&client) {
                    late = Some(h.detach(sid.to_string()));
                }
            }
            msg["id"] = id;
            h.deliver(client, msg);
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
                let target = msg["params"]["targetInfo"]["targetId"].as_str().unwrap_or_default();
                h.targets.insert(child.to_string(), target.to_string());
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
                    h.ended(gone);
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
                h.ended(gone);
            }
        }
    });
    late.iter().for_each(post);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Auto-attach switched off and on again while a tab is being attached:
    /// the late session isn't the new auto-attach's, and ends.
    #[test]
    fn a_late_attach_is_not_taken_for_a_new_one() {
        let mut h = Hub::default();
        let (tx, _rx) = mpsc::channel();
        h.clients.insert(1, Client { tx });
        let start = |h: &mut Hub, watch: &str| {
            h.auto(1, json!(1), &json!({ "autoAttach": true, "flatten": true }));
            h.answered(Asked::Watch(1), &json!({ "result": { "sessionId": watch } }));
            let made = json!({ "method": "Target.targetCreated", "params": { "targetInfo": { "targetId": "T", "type": "page" } } });
            h.watched(watch, &made).unwrap()[0]["id"].as_u64().unwrap()
        };
        let first = start(&mut h, "W1");
        h.end_auto(1);
        let second = start(&mut h, "W2");
        let mut reply = |id: u64, session: &str| {
            let why = h.asked.remove(&id).unwrap();
            h.answered(why, &json!({ "result": { "sessionId": session } }))
        };
        let out = reply(first, "S1");
        assert_eq!((out.len(), &out[0]["params"]["sessionId"]), (1, &json!("S1")), "the late one is detached");
        assert!(reply(second, "S2").is_empty());
        assert_eq!(h.autos[&1].sessions, ["S2"]);
    }

    /// A client that left still owns its sessions until they've ended, so
    /// what they say last goes to nobody else.
    #[test]
    fn a_session_keeps_its_owner_until_it_ends() {
        let mut h = Hub::default();
        h.sessions.insert("S".into(), 1);
        let id = h.detach("S".into())["id"].as_u64().unwrap();
        assert_eq!(h.sessions.get("S"), Some(&1));
        let why = h.asked.remove(&id).unwrap();
        h.answered(why, &json!({ "result": {} }));
        assert!(h.sessions.is_empty());
    }
}
