//! Minimal Chrome DevTools Protocol client over one browser-level WebSocket,
//! using flattened sessions so page commands share the connection.

use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

pub const CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// A CDP event (no `id`), tagged with the session it came from.
#[allow(dead_code)] // params are consumed by later tools
#[derive(Clone, Debug)]
pub struct Event {
    pub method: String,
    pub params: Value,
    pub session_id: Option<String>,
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>>;

#[derive(Clone)]
pub struct Cdp {
    out: mpsc::UnboundedSender<String>,
    pending: Pending,
    next_id: Arc<AtomicU64>,
    events: broadcast::Sender<Event>,
}

/// Resolve the browser WebSocket URL from an `http://host:port` endpoint.
pub async fn browser_ws_url(endpoint: &str) -> Result<String> {
    if endpoint.starts_with("ws://") {
        return Ok(endpoint.to_string());
    }
    let hostport = endpoint
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();
    let mut stream = TcpStream::connect(&hostport)
        .await
        .with_context(|| format!("cannot reach CDP endpoint {endpoint}"))?;
    let req = format!("GET /json/version HTTP/1.1\r\nHost: {hostport}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await?;
    // Chrome's DevTools HTTP server keeps the socket open, so read exactly
    // Content-Length bytes instead of waiting for EOF.
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let body = loop {
        let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut chunk))
            .await
            .context("timed out reading /json/version")??;
        if n == 0 {
            bail!("CDP endpoint closed the connection early");
        }
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf).to_string();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let len = head
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            if body.len() >= len {
                break body.to_string();
            }
        }
    };
    let v: Value = serde_json::from_str(body.trim()).context("bad /json/version response")?;
    v["webSocketDebuggerUrl"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("no webSocketDebuggerUrl in /json/version"))
}

/// The id at the start of a reply (`{"id":7,...`) that didn't parse.
fn reply_id(text: &str) -> Option<u64> {
    let digits = text.trim_start().strip_prefix("{\"id\":")?.trim_start();
    digits[..digits.find(|c: char| !c.is_ascii_digit())?].parse().ok()
}

impl Cdp {
    /// Connect to Morph. `endpoint` is `unix:<path>` (private socket, no TCP
    /// port) or an `http://host:port` / `ws://...` debugging endpoint.
    /// Connect to a specific Morph instance over its private socket.
    pub async fn connect_instance(instance: &crate::instances::Instance) -> Result<Self> {
        let (out, out_rx) = mpsc::unbounded_channel::<String>();
        let (in_tx, in_rx) = mpsc::unbounded_channel::<String>();
        connect_unix(instance, out_rx, in_tx).await?;
        Ok(Self::start(out, in_rx))
    }

    pub async fn connect(endpoint: &str) -> Result<Self> {
        let (out, out_rx) = mpsc::unbounded_channel::<String>();
        let (in_tx, in_rx) = mpsc::unbounded_channel::<String>();
        if let Some(path) = endpoint.strip_prefix("unix:") {
            connect_unix(&crate::instances::for_socket(path)?, out_rx, in_tx).await?;
        } else {
            connect_ws(endpoint, out_rx, in_tx).await?;
        }
        Ok(Self::start(out, in_rx))
    }

    /// Shared dispatcher: replies by id, events to subscribers.
    fn start(out: mpsc::UnboundedSender<String>, mut in_rx: mpsc::UnboundedReceiver<String>) -> Self {
        let pending: Pending = Arc::default();
        let (events, _) = broadcast::channel(1024);

        let reader_pending = pending.clone();
        let reader_events = events.clone();
        tokio::spawn(async move {
            while let Some(text) = in_rx.recv().await {
                let Ok(v) = serde_json::from_str::<Value>(&text) else {
                    // Fail the call it answers, rather than let it time out.
                    if let Some(id) = reply_id(&text) {
                        if let Some(tx) = reader_pending.lock().await.remove(&id) {
                            let _ = tx.send(Err(anyhow!("Chromium's reply couldn't be read (nested too deeply?)")));
                        }
                    }
                    continue;
                };
                if let Some(id) = v.get("id").and_then(Value::as_u64) {
                    if let Some(tx) = reader_pending.lock().await.remove(&id) {
                        let res = match v.get("error") {
                            Some(e) => Err(anyhow!(
                                "CDP error: {}",
                                e.get("message").and_then(Value::as_str).unwrap_or("unknown")
                            )),
                            None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                        };
                        let _ = tx.send(res);
                    }
                } else if let Some(method) = v.get("method").and_then(Value::as_str) {
                    let _ = reader_events.send(Event {
                        method: method.to_string(),
                        params: v.get("params").cloned().unwrap_or(Value::Null),
                        session_id: v.get("sessionId").and_then(Value::as_str).map(str::to_string),
                    });
                } else if let Some(e) = v.get("error") {
                    // A connection-level refusal (e.g. another controller is
                    // connected): fail everything instead of hanging.
                    let msg = e.get("message").and_then(Value::as_str).unwrap_or("refused").to_string();
                    eprintln!("morph-mcp: Morph refused the connection: {msg}");
                    for (_, tx) in reader_pending.lock().await.drain() {
                        let _ = tx.send(Err(anyhow!("Morph refused the connection: {msg}")));
                    }
                    break;
                }
            }
            // Connection gone: fail everything still waiting.
            for (_, tx) in reader_pending.lock().await.drain() {
                let _ = tx.send(Err(anyhow!("CDP connection closed")));
            }
        });

        Self { out, pending, next_id: Arc::new(AtomicU64::new(1)), events }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Send a command; `session` targets a flattened page session.
    pub async fn call(&self, method: &str, params: Value, session: Option<&str>) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        if self.out.send(msg.to_string()).is_err() {
            self.pending.lock().await.remove(&id);
            bail!("CDP connection closed");
        }
        match tokio::time::timeout(CALL_TIMEOUT, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => bail!("CDP connection closed"),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                bail!("CDP call {method} timed out")
            }
        }
    }
}

/// Websocket transport (Chromium's TCP debugging endpoint).
async fn connect_ws(
    endpoint: &str,
    mut out_rx: mpsc::UnboundedReceiver<String>,
    in_tx: mpsc::UnboundedSender<String>,
) -> Result<()> {
    let url = browser_ws_url(endpoint).await?;
    let (ws, _) = tokio_tungstenite::connect_async(&url)
        .await
        .with_context(|| format!("CDP websocket connect to {url}"))?;
    let (mut sink, mut stream) = ws.split();
    tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if sink.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        while let Some(Ok(msg)) = stream.next().await {
            if let Message::Text(text) = msg {
                if in_tx.send(text.to_string()).is_err() {
                    break;
                }
            }
        }
    });
    Ok(())
}

/// Unix-socket transport (Morph's private socket): newline-delimited JSON.
async fn connect_unix(
    instance: &crate::instances::Instance,
    mut out_rx: mpsc::UnboundedReceiver<String>,
    in_tx: mpsc::UnboundedSender<String>,
) -> Result<()> {
    use tokio::io::AsyncBufReadExt;
    let path = instance.socket.as_str();
    let token = instance.token.clone();
    let stream = tokio::net::UnixStream::connect(path)
        .await
        .with_context(|| format!("cannot connect to Morph's socket {path}"))?;
    // Who is actually serving this socket? It must be the Morph named in the
    // discovery file, not a squatter that grabbed the path.
    let server = peer_pid(&stream)?;
    if server != instance.pid {
        bail!("refusing socket {path}: it is served by pid {server}, not Morph pid {}", instance.pid);
    }
    let (read, mut write) = stream.into_split();
    let mut lines = tokio::io::BufReader::new(read).lines();
    // Authenticate first: {"morph.auth": token} -> {"morph.auth": "ok"}.
    let auth = json!({ "morph.auth": token }).to_string();
    write.write_all(auth.as_bytes()).await?;
    write.write_all(b"\n").await?;
    // A visible Morph may first ask the person "Allow?" (security S1): it
    // says {"morph.auth": "pending"} and answers within 60 s.
    let mut wait = Duration::from_secs(5);
    let v = loop {
        let reply = tokio::time::timeout(wait, lines.next_line())
            .await
            .context("Morph did not answer the auth handshake")??
            .unwrap_or_default();
        let v: Value = serde_json::from_str(&reply).unwrap_or(Value::Null);
        if v["morph.auth"] != "pending" {
            break v;
        }
        eprintln!("morph-mcp: {}", v["message"].as_str().unwrap_or("waiting for approval in Morph"));
        wait = Duration::from_secs(75);
    };
    if v["morph.auth"] != "ok" {
        let msg = v["error"]["message"].as_str().unwrap_or("no reply");
        bail!("Morph refused the connection: {msg}");
    }
    tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if write.write_all(msg.as_bytes()).await.is_err() || write.write_all(b"\n").await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        while let Ok(Some(line)) = lines.next_line().await {
            if in_tx.send(line).is_err() {
                break;
            }
        }
    });
    Ok(())
}

/// The pid of the process on the other end of a unix socket (macOS: LOCAL_PEERPID).
fn peer_pid(stream: &tokio::net::UnixStream) -> Result<i32> {
    use std::os::fd::AsRawFd;
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: getsockopt writes a pid_t into our local.
    let rc = unsafe {
        libc::getsockopt(stream.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&mut pid as *mut libc::pid_t).cast(), &mut len)
    };
    if rc != 0 {
        bail!("cannot read the socket's peer pid: {}", std::io::Error::last_os_error());
    }
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::reply_id;

    #[test]
    fn finds_the_id_of_a_reply_that_does_not_parse() {
        assert_eq!(reply_id("{\"id\":42,\"result\":{\"a\":[[["), Some(42));
        assert_eq!(reply_id("{\"method\":\"x\",\"id\":1}"), None);
        assert_eq!(reply_id("{\"id\":7"), None);
        assert_eq!(reply_id("{\"id\":-1,"), None);
    }
}
