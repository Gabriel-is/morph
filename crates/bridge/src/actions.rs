//! Ref-addressed actions. Agents pass a ref from `snapshot`; we resolve it to
//! the DOM node and drive real (trusted) input through CDP. Coordinates are an
//! internal detail and never part of the API.

use crate::browser::Browser;
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

/// How long to watch for a navigation after a click or Enter.
const NAV_WINDOW: Duration = Duration::from_millis(400);
/// Typing and selecting rarely navigate; only catch immediate ones.
const QUIET_WINDOW: Duration = Duration::from_millis(50);

/// A ref resolved against the current document.
pub struct Target {
    pub backend: i64,
    pub object_id: String,
}

impl Browser {
    pub async fn resolve_ref(&self, r: &str) -> Result<Target> {
        let doc = self.document_id().await?;
        let backend = {
            let refs = self.refs.lock().await;
            if refs.document != doc {
                bail!("the page changed since the last snapshot; take a new snapshot to get fresh refs");
            }
            if refs.is_retired(r) {
                bail!("the page changed since the snapshot that gave you {r}; use the refs from the latest snapshot");
            }
            refs.backend_for(r)
                .ok_or_else(|| anyhow!("unknown ref {r}; take a new snapshot"))?
        };
        let res = self
            .page_call("DOM.resolveNode", json!({ "backendNodeId": backend }))
            .await
            .with_context(|| format!("{r} is no longer in the page; take a new snapshot"))?;
        let object_id = res["object"]["objectId"]
            .as_str()
            .ok_or_else(|| anyhow!("{r} could not be resolved"))?
            .to_string();
        Ok(Target { backend, object_id })
    }

    /// Call `function` with `this` bound to the target element.
    async fn on_element(&self, t: &Target, function: &str, args: Vec<Value>) -> Result<Value> {
        let args: Vec<Value> = args.into_iter().map(|v| json!({ "value": v })).collect();
        let r = self
            .page_call(
                "Runtime.callFunctionOn",
                json!({ "objectId": t.object_id, "functionDeclaration": function,
                        "arguments": args, "returnByValue": true, "awaitPromise": true }),
            )
            .await?;
        if let Some(e) = r.get("exceptionDetails") {
            bail!("page error: {}", e["exception"]["description"].as_str().unwrap_or("exception"));
        }
        Ok(r["result"]["value"].clone())
    }

    /// Center of the element's first visible box, after scrolling it into view.
    async fn click_point(&self, t: &Target) -> Result<(f64, f64)> {
        let _ = self
            .page_call("DOM.scrollIntoViewIfNeeded", json!({ "backendNodeId": t.backend }))
            .await;
        let q = self
            .page_call("DOM.getContentQuads", json!({ "backendNodeId": t.backend }))
            .await
            .map_err(|_| anyhow!("element is not visible"))?;
        let quad = q["quads"]
            .as_array()
            .and_then(|qs| qs.iter().find(|q| area(q) > 1.0))
            .ok_or_else(|| anyhow!("element has no visible box"))?;
        let xs: Vec<f64> = (0..4).map(|i| quad[i * 2].as_f64().unwrap_or(0.0)).collect();
        let ys: Vec<f64> = (0..4).map(|i| quad[i * 2 + 1].as_f64().unwrap_or(0.0)).collect();
        Ok((xs.iter().sum::<f64>() / 4.0, ys.iter().sum::<f64>() / 4.0))
    }

    /// Fail clearly if something else would receive a click at (x, y).
    async fn ensure_hit(&self, t: &Target, x: f64, y: f64) -> Result<()> {
        let hit = self
            .page_call("DOM.getNodeForLocation",
                json!({ "x": x as i64, "y": y as i64, "includeUserAgentShadowDOM": true }))
            .await?;
        let Some(hit_backend) = hit["backendNodeId"].as_i64() else { return Ok(()) };
        if hit_backend == t.backend {
            return Ok(());
        }
        let hit_obj = self
            .page_call("DOM.resolveNode", json!({ "backendNodeId": hit_backend }))
            .await?;
        let hit_id = hit_obj["object"]["objectId"].as_str().unwrap_or_default();
        let r = self
            .page_call("Runtime.callFunctionOn", json!({
                "objectId": t.object_id,
                "functionDeclaration": "function(o){ const r=o.getRootNode(); const h=(r&&r.host)||o; return this===o||this.contains(o)||this.contains(h)||(o.control===this)||(this.labels&&[...this.labels].some(l=>l.contains(o))) ? '' : (o.outerHTML||o.nodeName).slice(0,80) }",
                "arguments": [{ "objectId": hit_id }],
                "returnByValue": true
            }))
            .await?;
        match r["result"]["value"].as_str() {
            Some("") | None => Ok(()),
            Some(other) => bail!("element is covered by another element: {other}"),
        }
    }

    pub async fn click(&self, r: &str) -> Result<Value> {
        let t = self.resolve_ref(r).await?;
        let (x, y) = self.click_point(&t).await?;
        self.ensure_hit(&t, x, y).await?;
        self.settle_after(NAV_WINDOW, async {
            for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
                self.page_call("Input.dispatchMouseEvent", json!({
                    "type": kind, "x": x, "y": y, "button": "left",
                    "buttons": if kind == "mousePressed" { 1 } else { 0 },
                    "clickCount": if kind == "mouseMoved" { 0 } else { 1 }
                })).await?;
            }
            Ok(())
        })
        .await
    }

    /// Focus the element, optionally clear it, insert `text` as real input,
    /// and optionally press Enter.
    pub async fn type_text(&self, r: &str, text: &str, clear: bool, submit: bool) -> Result<Value> {
        let t = self.resolve_ref(r).await?;
        let editable = self.on_element(&t, "function(){ return this.isContentEditable || ['INPUT','TEXTAREA'].includes(this.tagName) && !this.readOnly && !this.disabled }", vec![]).await?;
        if editable != json!(true) {
            bail!("{r} is not an editable field");
        }
        self.page_call("DOM.focus", json!({ "backendNodeId": t.backend })).await?;
        if clear {
            // Select existing content; insertText below replaces the selection.
            self.on_element(&t, "function(){ if (this.select) this.select(); else { const s=getSelection(); s.selectAllChildren(this); } }", vec![]).await?;
            if text.is_empty() {
                self.page_call("Input.dispatchKeyEvent", json!({ "type": "keyDown", "key": "Delete", "code": "Delete", "windowsVirtualKeyCode": 46 })).await?;
                self.page_call("Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": "Delete", "code": "Delete", "windowsVirtualKeyCode": 46 })).await?;
            }
        } else {
            self.on_element(&t, "function(){ if (this.setSelectionRange && typeof this.value==='string') { try { this.setSelectionRange(this.value.length,this.value.length) } catch(_){} } }", vec![]).await?;
        }
        if !text.is_empty() {
            self.page_call("Input.insertText", json!({ "text": text })).await?;
        }
        if !submit {
            return self.settle_after(QUIET_WINDOW, async { Ok(()) }).await;
        }
        self.settle_after(NAV_WINDOW, async {
            for kind in ["keyDown", "keyUp"] {
                self.page_call("Input.dispatchKeyEvent", json!({
                    "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13,
                    "text": if kind == "keyDown" { "\r" } else { "" }
                })).await?;
            }
            Ok(())
        })
        .await
    }

    /// Choose an option of a native select by its visible label (or value).
    pub async fn select_option(&self, r: &str, option: &str) -> Result<Value> {
        let t = self.resolve_ref(r).await?;
        let picked = self.on_element(&t, r#"function(want){
            if (this.tagName !== 'SELECT') return 'not-select';
            const o = [...this.options].find(o => o.label.trim() === want || o.value === want);
            if (!o) return 'missing:' + [...this.options].map(o => o.label.trim()).join('|');
            this.focus(); this.value = o.value;
            this.dispatchEvent(new Event('input', { bubbles: true }));
            this.dispatchEvent(new Event('change', { bubbles: true }));
            return 'ok';
        }"#, vec![json!(option)]).await?;
        match picked.as_str().unwrap_or_default() {
            "ok" => self.settle_after(QUIET_WINDOW, async { Ok(()) }).await,
            "not-select" => bail!("{r} is not a select; use click"),
            m => bail!("no option {option:?}; options: {}", m.trim_start_matches("missing:").replace('|', ", ")),
        }
    }

    /// Run an input action, then wait for any navigation it started to load.
    async fn settle_after<F>(&self, window: Duration, action: F) -> Result<Value>
    where
        F: std::future::Future<Output = Result<()>>,
    {
        let page = self.page().await?;
        let tree = self.page_call("Page.getFrameTree", json!({})).await?;
        let main_frame = tree["frameTree"]["frame"]["id"].as_str().unwrap_or_default().to_string();
        let mut events = self.cdp.subscribe();
        action.await?;
        let session = page.session_id.clone();
        let is_main = |p: &Value| {
            p["frameId"].as_str().or(p["frame"]["id"].as_str()) == Some(main_frame.as_str())
        };
        let mut navigated = false;
        // Short window for a navigation to start, then wait for its load.
        let started = tokio::time::timeout(window, async {
            loop {
                match events.recv().await {
                    Ok(e) if e.session_id.as_deref() == Some(session.as_str())
                        && matches!(e.method.as_str(), "Page.frameRequestedNavigation" | "Page.frameStartedNavigating" | "Page.frameStartedLoading")
                        && is_main(&e.params) => return true,
                    Ok(_) | Err(RecvError::Lagged(_)) => continue,
                    Err(_) => return false,
                }
            }
        })
        .await
        .unwrap_or(false);
        if started {
            navigated = true;
            let loaded = tokio::time::timeout(Duration::from_secs(30), async {
                loop {
                    match events.recv().await {
                        Ok(e) if e.session_id.as_deref() == Some(session.as_str())
                            && e.method == "Page.loadEventFired" => break,
                        Ok(_) | Err(RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            })
            .await;
            if loaded.is_err() {
                bail!("navigation started but the page did not finish loading in 30s");
            }
        }
        let mut info = self.page_info().await?;
        info["navigated"] = json!(navigated);
        Ok(info)
    }
}

fn area(q: &Value) -> f64 {
    let p: Vec<f64> = (0..8).map(|i| q[i].as_f64().unwrap_or(0.0)).collect();
    // Shoelace formula over the 4 corners.
    0.5 * ((p[0] * p[3] - p[2] * p[1]) + (p[2] * p[5] - p[4] * p[3])
        + (p[4] * p[7] - p[6] * p[5]) + (p[6] * p[1] - p[0] * p[7])).abs()
}
