//! MCP tools exposed by the bridge. Each tool returns JSON.

use crate::browser::Browser;
use crate::snapshot::Mode;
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
        },
        {
            "name": "snapshot",
            "description": "Compact accessibility snapshot of the current page: one line per interactive or semantic element, indented by nesting. Actionable elements carry ref=eN; pass that ref to action tools. Refs stay stable until the page navigates.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["full", "interactive"],
                        "description": "full (default) includes visible text; interactive keeps only structure and controls"
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "click",
            "description": "Click the element with this ref (from snapshot). Waits for any navigation it causes. Fails if the element is hidden or covered.",
            "inputSchema": {
                "type": "object",
                "properties": { "ref": { "type": "string", "description": "Element ref, e.g. e12" } },
                "required": ["ref"],
                "additionalProperties": false
            }
        },
        {
            "name": "type",
            "description": "Type text into the editable element with this ref. Replaces existing content unless clear=false; submit=true presses Enter afterwards.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ref": { "type": "string" },
                    "text": { "type": "string" },
                    "clear": { "type": "boolean", "default": true },
                    "submit": { "type": "boolean", "default": false }
                },
                "required": ["ref", "text"],
                "additionalProperties": false
            }
        },
        {
            "name": "select_option",
            "description": "Choose an option of a select (combobox with options=[...]) by its label.",
            "inputSchema": {
                "type": "object",
                "properties": { "ref": { "type": "string" }, "option": { "type": "string" } },
                "required": ["ref", "option"],
                "additionalProperties": false
            }
        }
    ])
}

fn arg<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key].as_str().ok_or_else(|| anyhow!("`{key}` is required"))
}

/// What a tool hands back: JSON for programs, text for the model.
pub struct Output {
    pub structured: Value,
    pub text: String,
}

impl From<Value> for Output {
    fn from(v: Value) -> Self {
        Output { text: v.to_string(), structured: v }
    }
}

pub async fn call(browser: &Browser, name: &str, args: &Value) -> Result<Output> {
    match name {
        "get_url" => Ok(browser.page_info().await?.into()),
        "navigate" => {
            let url = args["url"].as_str().ok_or_else(|| anyhow!("`url` is required"))?;
            Ok(navigate(browser, url).await?.into())
        }
        "snapshot" => {
            let mode = match args["mode"].as_str() {
                None | Some("full") => Mode::Full,
                Some("interactive") => Mode::Interactive,
                Some(m) => bail!("unknown mode: {m}"),
            };
            let snap = browser.snapshot(mode).await?;
            let text = format!("# {} — {}\n{}", snap.title, snap.url, snap.text);
            Ok(Output {
                structured: json!({ "url": snap.url, "title": snap.title, "refs": snap.refs, "snapshot": snap.text }),
                text,
            })
        }
        "click" => Ok(browser.click(arg(args, "ref")?).await?.into()),
        "type" => {
            let clear = args["clear"].as_bool().unwrap_or(true);
            let submit = args["submit"].as_bool().unwrap_or(false);
            Ok(browser.type_text(arg(args, "ref")?, arg(args, "text")?, clear, submit).await?.into())
        }
        "select_option" => Ok(browser.select_option(arg(args, "ref")?, arg(args, "option")?).await?.into()),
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
