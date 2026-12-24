//! A picture of what the person sees, for checking a remix or a layout.
//!
//! Passwords, card numbers, one-time codes and embedded frames are made
//! invisible on the page while it's taken, so they blink out for a moment.
//! Painting over them in the picture kept their place on screen still, but
//! two reviews got a card number past the paint: with a drop shadow, and with
//! an animation. What isn't on the page can't be in the picture.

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

/// What must not be in the picture, by backend id.
struct Private {
    ids: Vec<i64>,
    /// How many of them are on screen.
    secrets: usize,
    frames: usize,
}

impl Browser {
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

    async fn private_things(&self) -> Result<Private> {
        let ids = self.pierced().await?.fields_and_frames;
        let measured = self.screenshot_js(json!({ "step": "measure" }), self.resolve_all(&ids).await?).await?;
        let raw = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let text = |v: &Value| raw(v).to_ascii_lowercase();
        let mut out = Private { ids: vec![], secrets: 0, frames: 0 };
        for (id, m) in ids.into_iter().zip(measured.as_array().into_iter().flatten()) {
            let field = m["field"] == true;
            if field && !is_secret(&text(&m["type"]), &text(&m["autocomplete"]), &[raw(&m["names"][0]), raw(&m["names"][1])]) {
                continue;
            }
            // Ones off screen count too: something might be about to move them.
            out.ids.push(id);
            if m["shown"] == true {
                *(if field { &mut out.secrets } else { &mut out.frames }) += 1;
            }
        }
        Ok(out)
    }

    pub async fn screenshot(&self) -> Result<Screenshot> {
        let document = self.document_id().await?;
        let private = self.private_things().await?;
        let taken = self.capture_without(&private).await;
        // Whatever happened, give the person their page back.
        let restored = self.screenshot_js(json!({ "step": "uncover" }), vec![]).await;
        let png = taken?;
        if self.document_id().await? != document {
            bail!("the page changed while the picture was taken; try again");
        }
        restored?;
        let done = self.screenshot_js(json!({ "step": "shrink", "png": png, "maxWidth": MAX_WIDTH }), vec![]).await?;
        Ok(Screenshot {
            jpeg: done["jpeg"].as_str().ok_or_else(|| anyhow!("the picture could not be prepared"))?.to_string(),
            width: done["width"].as_u64().unwrap_or(0),
            height: done["height"].as_u64().unwrap_or(0),
            secrets: private.secrets,
            frames: private.frames,
        })
    }

    /// The picture as PNG, or an error if anything private might be in it.
    async fn capture_without(&self, private: &Private) -> Result<String> {
        if self.screenshot_js(json!({ "step": "cover" }), self.resolve_all(&private.ids).await?).await? != true {
            bail!("no picture: the page's styling won't let a password, card or embedded frame be hidden");
        }
        let shot = self.page_call("Page.captureScreenshot", json!({ "format": "png" })).await?;
        // Looked up again, in case one was added or shown in the meantime.
        let now = self.private_things().await?.ids;
        if self.screenshot_js(json!({ "step": "check" }), self.resolve_all(&now).await?).await? != true {
            bail!("no picture: the page changed while a password, card or embedded frame was hidden; try again");
        }
        shot["data"].as_str().map(Into::into).ok_or_else(|| anyhow!("no picture came back"))
    }
}
