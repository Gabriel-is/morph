//! A picture of what the person sees, for checking a remix or a layout.
//! Passwords, card numbers, one-time codes and embedded frames are painted
//! over in the picture (never on screen), like the snapshot masks them.

use crate::browser::{Browser, is_secret};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

const JS: &str = include_str!("screenshot.js");
/// Wide enough to read, small enough not to flood the agent's context.
const MAX_WIDTH: u32 = 1200;

pub struct Screenshot {
    pub jpeg: String,
    pub width: u64,
    pub height: u64,
    pub secrets: usize,
    pub frames: usize,
}

/// The places to paint over: embedded frames, and the fields that are secret.
fn covered(measured: &Value) -> Vec<Value> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_ascii_lowercase();
    measured["rects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["kind"] == "frame" || is_secret(&text(&r["type"]), &text(&r["autocomplete"]), &[text(&r["names"][0]), text(&r["names"][1])]))
        .cloned()
        .collect()
}

impl Browser {
    /// Where the fields and frames are now.
    async fn measure(&self) -> Result<Value> {
        let els = self.resolve_all(&self.pierced().await?.fields_and_frames).await?;
        self.screenshot_js(json!({}), els).await
    }

    async fn screenshot_js(&self, payload: Value, els: Vec<Value>) -> Result<Value> {
        let mut args = vec![json!({ "value": payload })];
        args.extend(els);
        let r = self
            .page_call(
                "Runtime.callFunctionOn",
                json!({ "executionContextId": self.world().await?, "functionDeclaration": JS, "arguments": args, "returnByValue": true, "awaitPromise": true }),
            )
            .await?;
        if let Some(e) = r.get("exceptionDetails") {
            bail!("screenshot failed: {}", e["exception"]["description"].as_str().unwrap_or("exception"));
        }
        Ok(r["result"]["value"].clone())
    }

    pub async fn screenshot(&self) -> Result<Screenshot> {
        let document = self.document_id().await?;
        // Measured on both sides of the capture: if the page moves in between,
        // both places are covered.
        let before = self.measure().await?;
        let shot = self.page_call("Page.captureScreenshot", json!({ "format": "png" })).await?;
        let after = self.measure().await?;
        if self.document_id().await? != document || before["width"] != after["width"] {
            bail!("the page changed while the picture was taken; try again");
        }
        if let Some(why) = before["why"].as_str().or(after["why"].as_str()) {
            bail!("no picture: {why}");
        }
        let png = shot["data"].as_str().ok_or_else(|| anyhow!("no picture came back"))?;
        let (now, mut rects) = (covered(&after), covered(&before));
        rects.extend(now.iter().cloned());
        if rects.iter().any(|r| r["twice"] == true) {
            bail!("no picture: a shadow or reflection draws a secret field or frame a second time, so it can't be painted over. Remove that styling (filter: drop-shadow, -webkit-box-reflect) or the remix");
        }
        let done = self.screenshot_js(json!({ "png": png, "rects": rects, "maxWidth": MAX_WIDTH }), vec![]).await?;
        let count = |kind: &str| now.iter().filter(|r| r["kind"] == kind && r["shown"] == true).count();
        Ok(Screenshot {
            jpeg: done["jpeg"].as_str().ok_or_else(|| anyhow!("the picture could not be prepared"))?.to_string(),
            width: done["width"].as_u64().unwrap_or(0),
            height: done["height"].as_u64().unwrap_or(0),
            secrets: count("field"),
            frames: count("frame"),
        })
    }
}
