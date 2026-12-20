//! Opt-in loopback CDP for Playwright and DevTools-style tools
//! (docs/design/security.md, S1 + bite 5).
//!
//! `--cdp-loopback` serves the CDP hub (cdp_socket.rs) as a WebSocket on
//! `127.0.0.1:<ephemeral>`. Unlike Chromium's own debugging server it requires
//! the per-launch token: `Authorization: Bearer <token>`, read from the
//! discovery file, which also publishes the URL (`"loopback"`). The upgrade
//! is refused unless Host is 127.0.0.1 or localhost at our port (DNS
//! rebinding) and there is no Origin header at all (browser pages). There is
//! no HTTP routing: no `/json/*`, any request that isn't an authenticated
//! upgrade is refused.
//!
//! The bridge never uses this: a squatted port would see the token, so the
//! bridge sticks to the unix socket and its peer-pid check.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Mutex, OnceLock};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::http::StatusCode;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Error, Message};

/// Bound early, handed to the accept thread by `start` (never duplicated).
static LISTENER: Mutex<Option<TcpListener>> = Mutex::new(None);
static PORT: OnceLock<u16> = OnceLock::new();

/// The upgrade request (headers included) must arrive within this, in total.
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(3);
/// Same cap as the design's proxy limit.
const MAX_MESSAGE: usize = 256 << 20;
/// How long the pump waits for client input before checking outbound
/// messages again. Bounds the extra latency of hub -> client delivery.
const POLL: Duration = Duration::from_millis(5);
/// A client that stops reading for this long is dropped (its queue would
/// otherwise grow without bound).
const WRITE_STALL: Duration = Duration::from_secs(30);

/// Bind the listener (before the discovery file is written, so the port can
/// go in it). Connections queue until `start` serves them.
pub fn bind() -> Result<u16, String> {
    let l = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("cannot bind loopback CDP: {e}"))?;
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    *LISTENER.lock().unwrap() = Some(l);
    let _ = PORT.set(port);
    Ok(port)
}

pub fn enabled() -> bool {
    PORT.get().is_some()
}

pub fn url(port: u16) -> String {
    format!("ws://127.0.0.1:{port}/devtools/browser")
}

/// Serve connections (called once the hub is live).
pub fn start() {
    let (Some(listener), Some(&port)) = (LISTENER.lock().unwrap().take(), PORT.get()) else { return };
    log!("morph: CDP loopback on {} (bearer token required)", url(port));
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(stream) = conn else { continue };
            std::thread::spawn(move || handle(stream, port));
        }
    });
}

/// A stream whose reads fail once a total deadline passes (no slow-drip
/// handshakes). The deadline is lifted after the upgrade.
struct Deadline {
    inner: TcpStream,
    until: Option<Instant>,
}

impl Read for Deadline {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if let Some(until) = self.until {
            let left = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero());
            let Some(left) = left else {
                return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "handshake deadline"));
            };
            self.inner.set_read_timeout(Some(left))?;
        }
        self.inner.read(buf)
    }
}

impl Write for Deadline {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn reject(status: StatusCode, why: &str) -> ErrorResponse {
    let mut r = ErrorResponse::new(Some(format!("morph: {why}\n")));
    *r.status_mut() = status;
    r
}

/// Host must name the loopback interface at our port (defeats DNS rebinding).
fn host_ok(host: &str, port: u16) -> bool {
    let Some((name, p)) = host.rsplit_once(':') else { return false };
    p.parse::<u16>() == Ok(port) && (name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost"))
}

/// Upgrade checks, in order: Host, Origin, token, then (S1) the person's OK.
fn check(req: &Request, port: u16, remote: Option<std::net::SocketAddr>) -> Result<(), ErrorResponse> {
    let header = |name: &str| req.headers().get(name).and_then(|v| v.to_str().ok());
    if !header("host").is_some_and(|h| host_ok(h, port)) {
        return Err(reject(StatusCode::FORBIDDEN, "Host must be 127.0.0.1 or localhost"));
    }
    if req.headers().contains_key("origin") {
        return Err(reject(StatusCode::FORBIDDEN, "requests with an Origin (web pages) are refused"));
    }
    let token = header("authorization").and_then(|a| {
        let (scheme, t) = a.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bearer").then_some(t.trim())
    });
    match token {
        Some(t) if crate::runtime::token_matches(t) => {
            let peer = remote.map(crate::approval::Peer::loopback).unwrap_or(crate::approval::Peer {
                pid: None,
                label: "a program on the loopback port".into(),
                key: None,
            });
            if crate::approval::approve(&peer) {
                Ok(())
            } else {
                Err(reject(StatusCode::FORBIDDEN, "not allowed: the person at Morph refused this client, or didn't answer within 60 s"))
            }
        }
        Some(_) => Err(reject(StatusCode::UNAUTHORIZED, "bad token")),
        None => Err(reject(StatusCode::UNAUTHORIZED, "auth required: Authorization: Bearer <token from the discovery file>")),
    }
}

fn handle(stream: TcpStream, port: u16) {
    let _ = stream.set_nodelay(true);
    let remote = stream.peer_addr().ok();
    let stream = Deadline { inner: stream, until: Some(Instant::now() + HANDSHAKE_DEADLINE) };
    let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    let callback = |req: &Request, resp: Response| check(req, port, remote).map(|()| resp);
    let Ok(mut ws) = tungstenite::accept_hdr_with_config(stream, callback, Some(config)) else { return };
    {
        let s = ws.get_mut();
        s.until = None;
        if s.inner.set_read_timeout(Some(POLL)).is_err() || s.inner.set_write_timeout(Some(WRITE_STALL)).is_err() {
            return;
        }
    }
    let (client, rx) = crate::cdp_socket::register();
    'pump: loop {
        // Hub -> client: everything queued so far.
        loop {
            match rx.try_recv() {
                Ok(msg) => {
                    if ws.write(Message::text(msg)).is_err() {
                        break 'pump;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break 'pump,
            }
        }
        if ws.flush().is_err() {
            break; // includes a write stalled past WRITE_STALL
        }
        // Client -> hub: at most one message, waiting up to POLL.
        match ws.read() {
            Ok(Message::Text(t)) => crate::cdp_socket::from_client(client, t.as_str()),
            Ok(Message::Close(_)) => break,
            Ok(_) => {} // binary, ping, pong: ignored (pongs are automatic)
            Err(Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    crate::cdp_socket::unregister(client);
}

#[cfg(test)]
mod tests {
    use super::host_ok;

    #[test]
    fn host_must_be_loopback_at_our_port() {
        assert!(host_ok("127.0.0.1:4000", 4000));
        assert!(host_ok("localhost:4000", 4000));
        assert!(host_ok("LocalHost:4000", 4000));
        assert!(!host_ok("127.0.0.1:4001", 4000));
        assert!(!host_ok("127.0.0.1", 4000));
        assert!(!host_ok("evil.test:4000", 4000));
        assert!(!host_ok("localhost.evil.test:4000", 4000));
        assert!(!host_ok("[::1]:4000", 4000));
        assert!(!host_ok("0.0.0.0:4000", 4000));
    }
}
