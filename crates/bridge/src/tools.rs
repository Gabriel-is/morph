//! MCP tools exposed by the bridge. Each tool returns JSON.

use crate::browser::Browser;
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::time::Duration;

pub fn list() -> Value {
    json!([
        {
            "name": "get_url",
            "description": "Current page URL and title.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "navigate",
            "description": "Load a URL in the current page and wait for the load event.",
            "inputSchema": {
                "type": "object",
                "properties": { "url": { "type": "string", "description": "Absolute URL" } },
                "required": ["url"],
                "additionalProperties": false
            }
        }
    ])
}

pub async fn call(browser: &Browser, name: &str, args: &Value) -> Result<Value> {
    match name {
        "get_url" => browser.page_info().await,
        "navigate" => {
            let url = args["url"].as_str().ok_or_else(|| anyhow!("`url` is required"))?;
            navigate(browser, url).await
        }
        other => bail!("unknown tool: {other}"),
    }
}

async fn navigate(browser: &Browser, url: &str) -> Result<Value> {
    let page = browser.page().await?;
    let mut events = browser.cdp.subscribe();
    let r = browser.page_call("Page.navigate", json!({ "url": url })).await?;
    if let Some(err) = r["errorText"].as_str().filter(|e| !e.is_empty()) {
        bail!("navigation failed: {err}");
    }
    let wait = async {
        loop {
            match events.recv().await {
                Ok(e) if e.method == "Page.loadEventFired"
                    && e.session_id.as_deref() == Some(page.session_id.as_str()) => break,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    };
    if tokio::time::timeout(Duration::from_secs(30), wait).await.is_err() {
        bail!("timed out waiting for load");
    }
    browser.page_info().await
}
