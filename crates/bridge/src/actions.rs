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
/// A requested navigation that hasn't started loading by now never will
/// (download, 204, handled elsewhere).
const COMMIT_WINDOW: Duration = Duration::from_secs(3);
const LOAD_TIMEOUT: Duration = Duration::from_secs(30);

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
        // Resolve into Morph's isolated world (decision 3): every on_element
        // call on this target then runs with pristine JS globals.
        let resolve = |ctx: i64| self.page_call("DOM.resolveNode", json!({ "backendNodeId": backend, "executionContextId": ctx }));
        let res = match resolve(self.world().await?).await {
            Ok(res) => res,
            // The world's context was destroyed (navigation, frame swap):
            // make a fresh one once, then give up.
            Err(_) => {
                self.forget_world().await;
                resolve(self.world().await?)
                    .await
                    .with_context(|| format!("{r} is no longer in the page; take a new snapshot"))?
            }
        };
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

    /// A point inside the visible part of the element's first box, scrolling
    /// it into view first. Partly off-screen elements are clicked at the
    /// center of their on-screen part.
    async fn click_point(&self, t: &Target) -> Result<(f64, f64)> {
        let _ = self
            .page_call("DOM.scrollIntoViewIfNeeded", json!({ "backendNodeId": t.backend }))
            .await;
        if let Some(p) = self.visible_point(t).await? {
            return Ok(p);
        }
        // Still not on screen: center it explicitly and look again.
        self.on_element(t, "function(){ this.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' }) }", vec![]).await?;
        self.visible_point(t)
            .await?
            .ok_or_else(|| anyhow!("element is outside the visible page"))
    }

    async fn visible_point(&self, t: &Target) -> Result<Option<(f64, f64)>> {
        let q = self
            .page_call("DOM.getContentQuads", json!({ "backendNodeId": t.backend }))
            .await
            .map_err(|_| anyhow!("element is not visible"))?;
        let quad = q["quads"]
            .as_array()
            .and_then(|qs| qs.iter().find(|q| area(q) > 1.0))
            .ok_or_else(|| anyhow!("element has no visible box"))?;
        let m = self.page_call("Page.getLayoutMetrics", json!({})).await?;
        let vw = m["cssVisualViewport"]["clientWidth"].as_f64().unwrap_or(f64::MAX);
        let vh = m["cssVisualViewport"]["clientHeight"].as_f64().unwrap_or(f64::MAX);
        let xs: Vec<f64> = (0..4).map(|i| quad[i * 2].as_f64().unwrap_or(0.0)).collect();
        let ys: Vec<f64> = (0..4).map(|i| quad[i * 2 + 1].as_f64().unwrap_or(0.0)).collect();
        let fold = |v: &[f64], f: fn(f64, f64) -> f64, init| v.iter().copied().fold(init, f);
        // Intersect the box's bounds with the viewport (1px inset).
        let (l, r) = (fold(&xs, f64::min, f64::MAX).max(1.0), fold(&xs, f64::max, f64::MIN).min(vw - 1.0));
        let (top, bot) = (fold(&ys, f64::min, f64::MAX).max(1.0), fold(&ys, f64::max, f64::MIN).min(vh - 1.0));
        if r - l < 1.0 || bot - top < 1.0 {
            return Ok(None);
        }
        Ok(Some(((l + r) / 2.0, (top + bot) / 2.0)))
    }

    /// Fail clearly if something else would receive a click at (x, y).
    /// Hit-tests in the page with elementFromPoint (viewport coordinates,
    /// through open shadow roots); DOM.getNodeForLocation misreports once
    /// the page is scrolled.
    async fn ensure_hit(&self, t: &Target, x: f64, y: f64) -> Result<()> {
        let verdict = self.on_element(t, r#"function(x, y){
            let hit = document.elementFromPoint(x, y);
            while (hit && hit.shadowRoot) {
                const inner = hit.shadowRoot.elementFromPoint(x, y);
                if (!inner || inner === hit) break;
                hit = inner;
            }
            if (!hit) return 'covered:nothing at the click point';
            const desc = (n) => 'covered:' + String(n.outerHTML || n.nodeName).slice(0, 80);
            const host = (n) => { const r = n.getRootNode(); return r && r.host ? r.host : null; };
            if (hit.control === this) return 'ok';
            if (this.labels && [...this.labels].some((l) => l.contains(hit))) return 'ok';
            let inside = false;
            for (let n = hit; n; n = n.parentNode || host(n)) if (n === this) { inside = true; break; }
            if (!inside) return desc(hit);
            // Inside the target, but on a *different* control nested in it
            // (e.g. a Delete button in a card): refuse rather than misclick.
            const CTL = 'a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox],[role=radio],[role=menuitem],[role=tab],[role=switch],[contenteditable=""],[contenteditable=true]';
            for (let n = hit; n && n !== this; n = n.parentNode || host(n)) {
              if (n.nodeType === 1 && n.matches(CTL)) return 'nested:' + String(n.outerHTML || n.nodeName).slice(0, 80);
            }
            return 'ok';
        }"#, vec![json!(x), json!(y)]).await?;
        // Fail closed: anything but an explicit "ok" refuses the click.
        match verdict.as_str() {
            Some("ok") => Ok(()),
            Some(v) if v.starts_with("nested:") => bail!("the click would land on a different control inside this element: {}", &v[7..]),
            Some(v) if v.starts_with("covered:") => bail!("element is covered by another element: {}", &v[8..]),
            _ => bail!("could not verify what the click would hit; refusing to click"),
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
        let editable = self.on_element(&t, "function(){ if (this.isContentEditable) return 'ok'; if (this.matches(':disabled') || this.readOnly) return 'readonly'; if (this.tagName === 'TEXTAREA') return 'ok'; if (this.tagName !== 'INPUT') return 'no'; return ['checkbox','radio','button','submit','reset','file','image','color','range','hidden'].includes(this.type) ? 'input:' + this.type : 'ok' }", vec![]).await?;
        match editable.as_str().unwrap_or("no") {
            "ok" => {}
            "readonly" => bail!("{r} is disabled or read-only"),
            k if k.starts_with("input:") => bail!("{r} is a {} input; use click instead of type", &k[6..]),
            _ => bail!("{r} is not an editable field"),
        }
        self.page_call("DOM.focus", json!({ "backendNodeId": t.backend })).await?;
        // insertText goes to whatever has focus, so make sure that's us.
        let focused = self.on_element(&t, "function(){ let a = document.activeElement; while (a && a.shadowRoot && a.shadowRoot.activeElement) a = a.shadowRoot.activeElement; return a === this || this.contains(a) }", vec![]).await?;
        if focused != json!(true) {
            bail!("{r} could not be focused; nothing was typed");
        }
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
        let navigated = wait_for_navigation(self, &mut events, &session, &main_frame, window).await?;
        let mut info = self.page_info().await?;
        info["navigated"] = json!(navigated);
        Ok(info)
    }
}

/// After an action: did it navigate the main frame to a new document? Waits
/// for that document's load. Same-document navigations (#fragment,
/// pushState) and navigations that never commit (downloads, 204s, new tabs)
/// return without waiting for a load that will not come.
pub async fn wait_for_navigation(
    browser: &Browser,
    events: &mut tokio::sync::broadcast::Receiver<crate::cdp::Event>,
    session: &str,
    main_frame: &str,
    window: Duration,
) -> Result<bool> {
    use tokio::time::{Instant, timeout_at};
    let is_main = |p: &Value| p["frameId"].as_str().or(p["frame"]["id"].as_str()) == Some(main_frame);
    let mut deadline = Instant::now() + window;
    let mut requested: Option<String> = None;
    let mut committed = false; // a new document was committed (frameNavigated)
    let mut lagged = false;
    loop {
        let e = match timeout_at(deadline, events.recv()).await {
            Err(_) => break,
            Ok(Err(RecvError::Lagged(_))) => {
                lagged = true;
                continue;
            }
            Ok(Err(_)) => return Ok(false),
            Ok(Ok(e)) => e,
        };
        if e.session_id.as_deref() != Some(session) || !is_main(&e.params) && e.method != "Page.loadEventFired" {
            continue;
        }
        match e.method.as_str() {
            // A #fragment jump is unambiguous: same document, done.
            // History-API changes (pushState/replaceState) are not: a scroll
            // handler on a docs site fires them too, wrapped in the same
            // loading events, and the action's real navigation can follow.
            // So note them and keep watching until the window closes.
            "Page.navigatedWithinDocument" if !committed => {
                if e.params["navigationType"] == "fragment" {
                    return Ok(false);
                }
            }
            "Page.frameRequestedNavigation" | "Page.frameStartedNavigating" if !committed => {
                let same_doc = e.params["navigationType"].as_str().is_some_and(|t| t.to_ascii_lowercase().contains("samedocument"));
                if !same_doc && requested.is_none() {
                    requested = Some(e.params["url"].as_str().unwrap_or_default().to_string());
                    deadline = Instant::now() + COMMIT_WINDOW;
                }
            }
            "Page.frameNavigated" => {
                committed = true;
                deadline = Instant::now() + LOAD_TIMEOUT;
            }
            "Page.loadEventFired" if committed => return Ok(true),
            "Page.frameStoppedLoading" if committed => return Ok(true),
            // Stopped without a new document (history-API change, cancelled
            // request): keep watching until the window closes.
            "Page.frameStoppedLoading" => {}
            _ => {}
        }
    }
    if committed {
        // We may have missed loadEventFired while the event stream lagged.
        if lagged {
            if browser.ready_state().await? == "complete" {
                return Ok(true);
            }
        }
        bail!("navigation started but the page did not finish loading in {}s", LOAD_TIMEOUT.as_secs());
    }
    Ok(false)
}

fn area(q: &Value) -> f64 {
    let p: Vec<f64> = (0..8).map(|i| q[i].as_f64().unwrap_or(0.0)).collect();
    // Shoelace formula over the 4 corners.
    0.5 * ((p[0] * p[3] - p[2] * p[1]) + (p[2] * p[5] - p[4] * p[3])
        + (p[4] * p[7] - p[6] * p[5]) + (p[6] * p[1] - p[0] * p[7])).abs()
}
