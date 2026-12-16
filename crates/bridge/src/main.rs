//! `morph-mcp`: MCP server (stdio) bridging an agent to a running Morph over CDP.
//!
//! Usage: morph-mcp [--cdp http://127.0.0.1:9222]   (or MORPH_CDP env)

mod actions;
mod browser;
mod diff;
mod cdp;
mod mcp;
mod snapshot;
mod tools;

use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut endpoint = std::env::var("MORPH_CDP").unwrap_or_else(|_| "http://127.0.0.1:9222".into());
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--cdp" => endpoint = args.next().expect("--cdp needs a value"),
            s if s.starts_with("--cdp=") => endpoint = s["--cdp=".len()..].to_string(),
            "-h" | "--help" => {
                eprintln!("morph-mcp [--cdp http://127.0.0.1:9222 | --cdp unix:<socket path>]");
                return Ok(());
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    let cdp = cdp::Cdp::connect(&endpoint).await?;
    eprintln!("morph-mcp: connected to {endpoint}");
    mcp::serve(Arc::new(browser::Browser::new(cdp))).await
}
