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

impl Cdp {
    /// Connect to Morph. `endpoint` is `unix:<path>` (private socket, no TCP
    /// port) or an `http://host:port` / `ws://...` debugging endpoint.
    pub async fn connect(endpoint: &str) -> Result<Self> {
        let (out, out_rx) = mpsc::unbounded_channel::<String>();
        let (in_tx, mut in_rx) = mpsc::unbounded_channel::<String>();
        if let Some(path) = endpoint.strip_prefix("unix:") {
            connect_unix(path, out_rx, in_tx).await?;
        } else {
            connect_ws(endpoint, out_rx, in_tx).await?;
        }
        let pending: Pending = Arc::default();
        let (events, _) = broadcast::channel(1024);

        let reader_pending = pending.clone();
        let reader_events = events.clone();
        tokio::spawn(async move {
            while let Some(text) = in_rx.recv().await {
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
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

        Ok(Self { out, pending, next_id: Arc::new(AtomicU64::new(1)), events })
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
    path: &str,
    mut out_rx: mpsc::UnboundedReceiver<String>,
    in_tx: mpsc::UnboundedSender<String>,
) -> Result<()> {
    use tokio::io::AsyncBufReadExt;
    let token = discovery_token(path)?;
    let stream = tokio::net::UnixStream::connect(path)
        .await
        .with_context(|| format!("cannot connect to Morph's socket {path}"))?;
    let (read, mut write) = stream.into_split();
    let mut lines = tokio::io::BufReader::new(read).lines();
    // Authenticate first: {"morph.auth": token} -> {"morph.auth": "ok"}.
    let auth = json!({ "morph.auth": token }).to_string();
    write.write_all(auth.as_bytes()).await?;
    write.write_all(b"\n").await?;
    let reply = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
        .await
        .context("Morph did not answer the auth handshake")??
        .unwrap_or_default();
    let v: Value = serde_json::from_str(&reply).unwrap_or(Value::Null);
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

/// Morph's runtime dir (same rule as the shell): $MORPH_RUNTIME_DIR or
/// ~/Library/Application Support/Morph/run.
fn runtime_dir() -> Option<std::path::PathBuf> {
    if let Some(d) = std::env::var_os("MORPH_RUNTIME_DIR") {
        return Some(d.into());
    }
    std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Library/Application Support/Morph/run"))
}

/// The token for the instance serving `socket`, from its discovery file.
fn discovery_token(socket: &str) -> Result<String> {
    let dir = runtime_dir().ok_or_else(|| anyhow!("cannot find Morph's runtime dir (HOME unset)"))?;
    let want = std::fs::canonicalize(socket).unwrap_or_else(|_| socket.into());
    for entry in std::fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))?.flatten() {
        let p = entry.path();
        if p.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let Some(sock) = v["socket"].as_str() else { continue };
        let got = std::fs::canonicalize(sock).unwrap_or_else(|_| sock.into());
        if got == want {
            if let Some(t) = v["token"].as_str() {
                return Ok(t.to_string());
            }
        }
    }
    bail!("no Morph discovery file in {} for socket {socket}", dir.display())
}
