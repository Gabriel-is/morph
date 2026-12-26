//! MCP over stdio: newline-delimited JSON-RPC 2.0.

use crate::browser::Browser;
use crate::tools;
use anyhow::Result;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;

const SUPPORTED: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub async fn serve(browser: Arc<Browser>) -> Result<()> {
    let stdout = Arc::new(Mutex::new(tokio::io::stdout()));
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut inflight = tokio::task::JoinSet::new();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let browser = browser.clone();
        let stdout = stdout.clone();
        // Requests run concurrently; replies carry their id.
        inflight.spawn(async move {
            if let Some(reply) = handle(&browser, &line).await {
                let mut out = stdout.lock().await;
                let _ = out.write_all(format!("{reply}\n").as_bytes()).await;
                let _ = out.flush().await;
            }
        });
        while inflight.try_join_next().is_some() {}
    }
    // stdin closed: finish replies already in flight before exiting.
    while inflight.join_next().await.is_some() {}
    Ok(())
}

fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message.into() } })
}

async fn handle(browser: &Browser, line: &str) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, format!("parse error: {e}"))),
    };
    let id = msg.get("id").cloned();
    let method = msg["method"].as_str().unwrap_or_default();
    // Notifications (no id) get no reply.
    let id = id?;
    let params = &msg["params"];
    let result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = if SUPPORTED.contains(&asked) { asked } else { SUPPORTED[0] };
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "morph", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Drive the Morph browser. Read the page with tools, act by ref, not coordinates."
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools::list(&browser.themes().await) }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let called = tools::call(browser, name, &args).await;
            let dialogs = browser.cdp.take_dialogs();
            match called {
                Ok(mut out) => {
                    if !dialogs.is_empty() {
                        out.text = told(&dialogs, &out.text);
                        out.structured["dialogs"] = json!(dialogs);
                    }
                    let mut content = vec![json!({ "type": "text", "text": out.text })];
                    content.extend(out.image.map(|i| json!({ "type": "image", "data": i, "mimeType": "image/jpeg" })));
                    json!({ "content": content, "structuredContent": out.structured, "isError": false })
                }
                Err(e) => json!({
                    "content": [{ "type": "text", "text": told(&dialogs, &format!("{e:#}")) }],
                    "isError": true
                }),
            }
        }
        _ => return Some(error(id, -32601, format!("method not found: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// A tool's text, after what became of the page's dialogs meanwhile.
fn told(dialogs: &[String], text: &str) -> String {
    dialogs.iter().map(String::as_str).chain([text]).collect::<Vec<_>>().join("\n")
}
