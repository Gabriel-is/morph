//! What the iPhone app calls: connect to another Morph by its public key, send
//! some bytes, get them back, and say how it went.
use iroh::endpoint::{Connection, presets};
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl};
use std::ffi::{CStr, CString, c_char};
use std::time::{Duration, Instant};

pub const ALPN: &[u8] = b"morph/lab-sync/0";

/// The other side: gives back whatever it's sent.
#[derive(Debug, Clone)]
pub struct Echo;

impl ProtocolHandler for Echo {
    async fn accept(&self, c: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = c.accept_bi().await {
            tokio::io::copy(&mut recv, &mut send).await?;
            send.finish()?;
        }
        Ok(())
    }
}

pub struct Went {
    pub via: &'static str,
    pub connect_ms: f64,
    pub ping_ms: f64,
    pub mb_per_s: f64,
}

/// `direct` empty means through the relay only.
pub async fn attempt(id: &str, direct: &str, relay: &str, bytes: usize) -> anyhow::Result<Went> {
    let id: EndpointId = id.parse()?;
    let mut b = Endpoint::builder(presets::Minimal);
    let mut to = EndpointAddr::new(id);
    if relay.is_empty() {
        b = b.relay_mode(RelayMode::Disabled);
    } else {
        let url: RelayUrl = relay.parse()?;
        b = b.relay_mode(RelayMode::custom([url.clone()]));
        to = to.with_relay_url(url);
    }
    if direct.is_empty() {
        b = b.clear_ip_transports();
    } else {
        to = to.with_ip_addr(direct.parse()?);
    }
    let me = b.bind().await?;
    let began = Instant::now();
    let c = tokio::time::timeout(Duration::from_secs(10), me.connect(to, ALPN)).await??;
    let connect_ms = began.elapsed().as_secs_f64() * 1e3;
    let back_and_forth = async |n: usize| -> anyhow::Result<f64> {
        let began = Instant::now();
        let (mut send, mut recv) = c.open_bi().await?;
        let out: Vec<u8> = (0..n).map(|i| (i * 31 % 251) as u8).collect();
        let sent = out.clone();
        let up = tokio::spawn(async move { send.write_all(&sent).await.map(|()| send.finish()) });
        let back = recv.read_to_end(n + 1).await?;
        up.await???;
        anyhow::ensure!(back == out, "came back different");
        Ok(began.elapsed().as_secs_f64())
    };
    let mut pings = Vec::new();
    for _ in 0..11 {
        pings.push(back_and_forth(100).await? * 1e3);
    }
    pings.sort_by(f64::total_cmp);
    let took = back_and_forth(bytes).await?;
    let via = if c.paths().iter().any(|p| p.is_selected() && p.is_ip()) { "direct" } else { "relay" };
    c.close(0u32.into(), b"done");
    me.close().await;
    Ok(Went { via, connect_ms, ping_ms: pings[5], mb_per_s: 2.0 * bytes as f64 / 1e6 / took })
}

/// # Safety
/// The three strings are valid C strings. Free the answer with `morph_link_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn morph_link_try(id: *const c_char, direct: *const c_char, relay: *const c_char, bytes: usize) -> *mut c_char {
    let s = |p| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    let (id, direct, relay) = (s(id), s(direct), s(relay));
    let went = tokio::runtime::Runtime::new().map_err(anyhow::Error::from).and_then(|r| r.block_on(attempt(&id, &direct, &relay, bytes)));
    let said = match went {
        Ok(w) => format!("{} connect {:.1} ms, ping {:.2} ms, {:.0} MB/s", w.via, w.connect_ms, w.ping_ms, w.mb_per_s),
        Err(e) => format!("error {e:#}").replace('\0', ""),
    };
    CString::new(said).unwrap().into_raw()
}

/// # Safety
/// `p` came from `morph_link_try` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn morph_link_free(p: *mut c_char) {
    drop(unsafe { CString::from_raw(p) });
}
