//! The computer's side, with a relay of our own next to it. Nothing leaves this
//! machine. Prints three lines: its id, its address, the relay's address.
//! `mac self` also connects to itself, as the figure to compare the phone with.
use iroh::endpoint::presets;
use iroh::protocol::Router;
use iroh::{Endpoint, RelayMode, RelayUrl};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use morph_lab_link::{ALPN, Echo, attempt};
use std::net::Ipv4Addr;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await?;
    let url: RelayUrl = format!("http://{}", relay.http_addr().unwrap()).parse()?;
    let me = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::custom([url.clone()])).bind().await?;
    let router = Router::builder(me).accept(ALPN, Echo).spawn();
    router.endpoint().online().await;
    let port = router.endpoint().bound_sockets().iter().find(|s| s.is_ipv4()).unwrap().port();
    let (id, direct) = (router.endpoint().id().to_string(), format!("127.0.0.1:{port}"));
    println!("{id}\n{direct}\n{url}");
    if std::env::args().nth(1).as_deref() == Some("self") {
        for (what, d, r) in [("direct", direct.as_str(), ""), ("relay only", "", url.as_str())] {
            let w = attempt(&id, d, r, 20_000_000).await?;
            println!("{what}: via {}, connect {:.1} ms, ping {:.2} ms, {:.0} MB/s", w.via, w.connect_ms, w.ping_ms, w.mb_per_s);
        }
        return Ok(());
    }
    tokio::signal::ctrl_c().await?;
    Ok(())
}
