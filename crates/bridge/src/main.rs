//! `morph-mcp`: MCP server (stdio) bridging an agent to a running Morph over CDP.
//!
//! Usage: see USAGE below (discovery by default; --instance; --launch; --cdp).

mod actions;
mod browser;
mod diff;
mod hidden;
mod instances;
mod lens;
mod cdp;
mod mcp;
mod screenshot;
mod snapshot;
mod tools;

use std::sync::Arc;

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("morph-mcp: {e:#}");
        std::process::exit(1);
    }
}

const USAGE: &str = "morph-mcp                       connect to the only running Morph
morph-mcp --instance <pid|path>  connect to a specific one
morph-mcp --launch [-- args...]  start a private Morph that exits with this bridge
morph-mcp --cdp <http://...|ws://...|unix:<socket>>  connect to an explicit endpoint";

async fn run() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut it = args.iter();
    let mut cdp_endpoint = std::env::var("MORPH_CDP").ok();
    let mut instance: Option<String> = None;
    let mut launch: Option<Vec<String>> = None;
    while let Some(a) = it.next() {
        match a.as_str() {
            "--cdp" => cdp_endpoint = Some(it.next().cloned().ok_or_else(|| anyhow::anyhow!("--cdp needs a value"))?),
            s if s.starts_with("--cdp=") => cdp_endpoint = Some(s["--cdp=".len()..].to_string()),
            "--instance" => instance = Some(it.next().cloned().ok_or_else(|| anyhow::anyhow!("--instance needs a pid or path"))?),
            // --launch [-- <args for Morph>]: only what follows "--" goes to
            // Morph, so a later bridge flag is never silently forwarded.
            "--launch" => launch = Some(Vec::new()),
            "--" if launch.is_some() => {
                launch = Some(it.by_ref().cloned().collect());
            }
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                return Ok(());
            }
            other => anyhow::bail!("unknown argument: {other}\n{USAGE}"),
        }
    }
    let cdp = if let Some(shell_args) = launch {
        let i = instances::launch(&shell_args)?;
        cdp::Cdp::connect_instance(&i).await?
    } else if let Some(spec) = instance {
        cdp::Cdp::connect_instance(&instances::select(&spec)?).await?
    } else if let Some(endpoint) = cdp_endpoint {
        cdp::Cdp::connect(&endpoint).await?
    } else {
        cdp::Cdp::connect_instance(&instances::only()?).await?
    };
    eprintln!("morph-mcp: connected");
    mcp::serve(Arc::new(browser::Browser::new(cdp))).await
}
