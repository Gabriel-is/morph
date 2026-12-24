//! Browser-side state the tools act on: which page tab is "current" and its
//! attached CDP session.

use crate::cdp::Cdp;
use crate::diff::{self, Diff};
use crate::snapshot::{self, Mode, RefMap};
use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use tokio::sync::Mutex;

#[derive(Clone, Debug)]
pub struct PageHandle {
    pub target_id: String,
    pub session_id: String,
}

pub struct Browser {
    pub cdp: Cdp,
    page: Mutex<Option<PageHandle>>,
    pub refs: Mutex<RefMap>,
    /// The last snapshot the agent saw; actions report changes against it.
    baseline: Mutex<Option<Baseline>>,
    /// Our isolated world in the main frame (security design decision 3),
    /// keyed by the document's loaderId: (loader, executionContextId).
    world: Mutex<Option<(String, i64)>>,
}

struct Baseline {
    document: String,
    title: String,
    mode: Mode,
    text: String,
}

fn is_user_page(t: &Value) -> bool {
    t["type"] == "page"
        && !t["url"]
            .as_str()
            .is_some_and(|u| u.starts_with("chrome-extension://") || u.starts_with("devtools://"))
}

/// Does a field hold a password, card number or one-time code? `names` as
/// written (userPin has two words), the rest in lower case. Used for
/// snapshots and pictures alike.
pub fn is_secret(ty: &str, autocomplete: &str, names: &[String]) -> bool {
    const WORDS: [&str; 6] = ["passw", "passcode", "passphrase", "pwd", "cvv", "cvc"];
    const JOINED: [&str; 7] = ["cardnum", "ccnum", "onetime", "securitycode", "verificationcode", "socialsecurity", "otpcode"];
    // Too short to look for inside other words.
    const WHOLE: [&str; 4] = ["otp", "pin", "csc", "ssn"];
    ty == "password"
        || autocomplete.split_whitespace().any(|t| t.starts_with("cc-") || t == "one-time-code" || t.ends_with("-password"))
        || names.iter().any(|n| {
            // userPin -> user pin, OTPCode -> OTP Code
            let c: Vec<char> = n.chars().collect();
            let words: String = c
                .iter()
                .enumerate()
                .flat_map(|(i, &x)| {
                    let starts = x.is_ascii_uppercase() && i > 0 && (c[i - 1].is_ascii_lowercase() || c[i - 1].is_ascii_digit() || c.get(i + 1).is_some_and(char::is_ascii_lowercase));
                    starts.then_some(' ').into_iter().chain([x.to_ascii_lowercase()])
                })
                .collect();
            let n = n.to_ascii_lowercase();
            let joined = n.replace(['-', '_'], "");
            words.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| WHOLE.contains(&w)) || WORDS.iter().any(|w| n.contains(w)) || JOINED.iter().any(|w| joined.contains(w))
        })
}

/// What only Chromium can find on a page: it sees into closed web components,
/// where page scripts, and ours, can't. All by backend id, main document only.
#[derive(Default)]
pub struct Pierced {
    pub fields_and_frames: Vec<i64>,
    /// Text inside closed web components.
    pub closed_text: Vec<i64>,
}

impl Pierced {
    /// From `DOMSnapshot.captureSnapshot`: a flat list, so depth doesn't
    /// matter (`DOM.getDocument` nests, and fails on deep pages).
    fn from_snapshot(snap: &Value) -> Self {
        let mut found = Pierced::default();
        let string = |v: &Value| usize::try_from(v.as_i64().unwrap_or(-1)).ok().and_then(|i| snap["strings"][i].as_str()).unwrap_or_default();
        // The first document is the page; the others are frames, and a frame is
        // covered as a whole.
        let nodes = &snap["documents"][0]["nodes"];
        let parents: Vec<Option<usize>> = nodes["parentIndex"].as_array().into_iter().flatten().map(|p| p.as_u64().map(|p| p as usize)).collect();
        // What kind of shadow root a node is, for the few that are one.
        let rare = &nodes["shadowRootType"];
        let roots: std::collections::HashMap<usize, &str> = rare["index"]
            .as_array()
            .into_iter()
            .flatten()
            .zip(rare["value"].as_array().into_iter().flatten())
            .filter_map(|(i, v)| Some((i.as_u64()? as usize, string(v))))
            .collect();
        for n in 0..parents.len() {
            let Some(id) = nodes["backendNodeId"][n].as_i64() else { continue };
            let name = string(&nodes["nodeName"][n]);
            let wanted = ["INPUT", "TEXTAREA", "IFRAME", "FRAME", "OBJECT", "EMBED", "FENCEDFRAME"].iter().any(|w| name.eq_ignore_ascii_case(w));
            let text = nodes["nodeType"][n] == 3 && !string(&nodes["nodeValue"][n]).trim().is_empty();
            if !wanted && !text {
                continue;
            }
            // The shadow roots it's in. Inside "user-agent" ones is Chromium's own.
            let around: Vec<&str> = std::iter::successors(Some(n), |&n| parents[n]).filter_map(|n| roots.get(&n).copied()).collect();
            if around.contains(&"user-agent") {
                continue;
            }
            if wanted {
                found.fields_and_frames.push(id);
            } else if around.contains(&"closed") {
                found.closed_text.push(id);
            }
        }
        found
    }
}

impl Browser {
    pub async fn pierced(&self) -> Result<Pierced> {
        let r = self.page_call("DOMSnapshot.captureSnapshot", json!({ "computedStyles": [] })).await?;
        if !r["documents"][0]["nodes"]["backendNodeId"].is_array() {
            anyhow::bail!("couldn't look through the page");
        }
        Ok(Pierced::from_snapshot(&r))
    }

    /// Handles to nodes in Morph's isolated world, for a script there.
    pub async fn resolve_all(&self, backend_ids: &[i64]) -> Result<Vec<Value>> {
        let ctx = self.world().await?;
        let mut out = Vec::new();
        for id in backend_ids {
            let r = self.page_call("DOM.resolveNode", json!({ "backendNodeId": id, "executionContextId": ctx })).await?;
            out.push(json!({ "objectId": r["object"]["objectId"] }));
        }
        Ok(out)
    }

    pub fn new(cdp: Cdp) -> Self {
        Self { cdp, page: Mutex::new(None), refs: Mutex::new(RefMap::default()), baseline: Mutex::new(None), world: Mutex::new(None) }
    }

    /// The execution context of Morph's isolated world in the current main
    /// frame document, created on first use. Agent JS runs there, so page
    /// scripts can't patch the globals and prototypes it relies on
    /// (`elementFromPoint`, `contains`, `readyState`, ...). Same DOM, fresh JS.
    pub async fn world(&self) -> Result<i64> {
        let tree = self.page_call("Page.getFrameTree", json!({})).await?;
        let frame = &tree["frameTree"]["frame"];
        let (frame_id, loader) = (frame["id"].as_str().unwrap_or_default(), frame["loaderId"].as_str().unwrap_or_default());
        let mut slot = self.world.lock().await;
        if let Some((l, ctx)) = slot.as_ref() {
            if l == loader {
                return Ok(*ctx);
            }
        }
        let r = self
            .page_call("Page.createIsolatedWorld", json!({ "frameId": frame_id, "worldName": "morph", "grantUniveralAccess": false }))
            .await?;
        let ctx = r["executionContextId"].as_i64().ok_or_else(|| anyhow::anyhow!("createIsolatedWorld returned no context"))?;
        *slot = Some((loader.to_string(), ctx));
        Ok(ctx)
    }

    /// Drop the cached world (its context was destroyed under us).
    pub async fn forget_world(&self) {
        *self.world.lock().await = None;
    }

    /// `document.readyState`, read from our isolated world so a page can't
    /// fake it. Falls back to the page's world only if ours can't be made
    /// (e.g. mid-navigation, no frame yet).
    pub async fn ready_state(&self) -> Result<String> {
        let probe = |ctx: Option<i64>| {
            let mut p = json!({ "expression": "document.readyState", "returnByValue": true });
            if let Some(c) = ctx {
                p["contextId"] = json!(c);
            }
            p
        };
        let r = match self.world().await {
            Ok(ctx) => match self.page_call("Runtime.evaluate", probe(Some(ctx))).await {
                Ok(r) => r,
                Err(_) => {
                    self.forget_world().await;
                    self.page_call("Runtime.evaluate", probe(self.world().await.ok())).await?
                }
            },
            Err(_) => self.page_call("Runtime.evaluate", probe(None)).await?,
        };
        Ok(r["result"]["value"].as_str().unwrap_or_default().to_string())
    }

    async fn page_targets(&self) -> Result<Vec<Value>> {
        let r = self.cdp.call("Target.getTargets", json!({}), None).await?;
        Ok(r["targetInfos"]
            .as_array()
            .map(|a| a.iter().filter(|t| is_user_page(t)).cloned().collect())
            .unwrap_or_default())
    }

    /// The current page, attaching to the first user page if none is chosen
    /// yet or the previous one went away.
    pub async fn page(&self) -> Result<PageHandle> {
        let mut slot = self.page.lock().await;
        let targets = self.page_targets().await?;
        if let Some(p) = slot.as_ref() {
            if targets.iter().any(|t| t["targetId"] == p.target_id.as_str()) {
                return Ok(p.clone());
            }
        }
        let target = targets.first().ok_or_else(|| anyhow!("no open page"))?;
        let target_id = target["targetId"].as_str().unwrap_or_default().to_string();
        let r = self
            .cdp
            .call("Target.attachToTarget", json!({ "targetId": target_id, "flatten": true }), None)
            .await?;
        let session_id = r["sessionId"]
            .as_str()
            .ok_or_else(|| anyhow!("attachToTarget returned no sessionId"))?
            .to_string();
        // Runtime is not enabled: callFunctionOn works without it, and enabling
        // it floods the event stream with console messages.
        // Morph answers the page's dialogs, not us. Chromium itself has no such
        // method and no harm comes of asking.
        let _ = self.cdp.call("Morph.leaveDialogs", json!({}), Some(&session_id)).await;
        // Inspector goes first: it says whether the page has already crashed.
        // A crashed page is still the current one, so navigate can bring it
        // back; Chromium keeps these and applies them when it does.
        for domain in ["Inspector.enable", "Page.enable", "DOM.enable", "Accessibility.enable"] {
            if let Err(e) = self.cdp.call(domain, json!({}), Some(&session_id)).await {
                if !self.cdp.has_crashed(&session_id).await {
                    return Err(e);
                }
            }
        }
        let handle = PageHandle { target_id, session_id };
        *slot = Some(handle.clone());
        Ok(handle)
    }

    /// Run a command on the current page's session.
    pub async fn page_call(&self, method: &str, params: Value) -> Result<Value> {
        let p = self.page().await?;
        self.cdp.call(method, params, Some(&p.session_id)).await
    }

    pub async fn page_info(&self) -> Result<Value> {
        let p = self.page().await?;
        let r = self
            .cdp
            .call("Target.getTargetInfo", json!({ "targetId": p.target_id }), None)
            .await?;
        Ok(json!({ "url": r["targetInfo"]["url"], "title": r["targetInfo"]["title"] }))
    }
}

pub enum Observation {
    /// Same document as the baseline: only what changed.
    Diff(Diff, Snapshot, String),
    /// New document (or no baseline yet): the whole snapshot, with why.
    Full(Snapshot, &'static str),
}

/// A rendered snapshot plus the page it came from.
pub struct Snapshot {
    pub url: String,
    pub title: String,
    pub text: String,
    pub refs: usize,
    /// The page was still loading when the snapshot was taken (timed out).
    pub loading: bool,
    /// A lens is on the page, so this isn't the site's own version.
    pub remixed: bool,
}

/// How long a snapshot waits for a loading page before taking what's there.
const READY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

impl Browser {
    /// Identity of the current document; refs reset when it changes.
    pub async fn document_id(&self) -> Result<String> {
        let p = self.page().await?;
        let tree = self.page_call("Page.getFrameTree", json!({})).await?;
        let loader = tree["frameTree"]["frame"]["loaderId"].as_str().unwrap_or_default();
        Ok(format!("{}:{loader}", p.target_id))
    }

    /// Filled fields whose values must never reach the agent: password
    /// inputs and fields marked as card data or one-time codes. Only fields
    /// that have a value are inspected, so this costs a few CDP calls at most.
    async fn secret_fields(&self, nodes: &[Value]) -> std::collections::HashSet<i64> {
        let mut out = std::collections::HashSet::new();
        for n in nodes {
            let has_value = n["value"]["value"].as_str().is_some_and(|v| !v.is_empty());
            let Some(b) = n["backendDOMNodeId"].as_i64() else { continue };
            if !has_value {
                continue;
            }
            let Ok(d) = self.page_call("DOM.describeNode", json!({ "backendNodeId": b })).await else {
                // If we can't tell, treat it as secret: fail closed.
                out.insert(b);
                continue;
            };
            let attrs = d["node"]["attributes"].as_array().cloned().unwrap_or_default();
            let get = |k: &str| {
                attrs.chunks(2).find(|c| c[0] == k).and_then(|c| c[1].as_str()).unwrap_or("").to_string()
            };
            if is_secret(&get("type").to_ascii_lowercase(), &get("autocomplete").to_ascii_lowercase(), &[get("name"), get("id")]) {
                out.insert(b);
            }
        }
        out
    }

    /// Tracking design A3 (bite T2): erase a site's cookies and every kind
    /// of site storage together, so no copy is left to respawn an ID from.
    /// Storage is cleared for the origin (http and https); cookies for the
    /// host and its subdomains.
    pub async fn forget_site(&self, site: &str) -> Result<Value> {
        let url = if site.contains("://") { site.to_string() } else { format!("https://{site}") };
        let rest = url.split("://").nth(1).unwrap_or_default();
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = authority.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(authority, |(h, _)| h).to_ascii_lowercase();
        if host.is_empty() {
            anyhow::bail!("not a site: {site}");
        }
        let all = self.page_call("Network.getAllCookies", json!({})).await?;
        let mut erased = 0;
        for c in all["cookies"].as_array().into_iter().flatten() {
            let domain = c["domain"].as_str().unwrap_or_default().trim_start_matches('.').to_ascii_lowercase();
            if domain == host || domain.ends_with(&format!(".{host}")) {
                self.page_call(
                    "Network.deleteCookies",
                    json!({ "name": c["name"], "domain": c["domain"], "path": c["path"] }),
                )
                .await?;
                erased += 1;
            }
        }
        // Then all storage types (after counting cookies: this clears them too).
        for scheme in ["http", "https"] {
            let origin = format!("{scheme}://{authority}");
            self.page_call("Storage.clearDataForOrigin", json!({ "origin": origin, "storageTypes": "all" })).await?;
        }
        Ok(json!({ "origin": format!("{}://{authority}", url.split("://").next().unwrap_or("https")), "host": host, "cookies": erased }))
    }

    /// Text nodes (by backend id) that a sighted user can't see, from one
    /// `DOMSnapshot.captureSnapshot` (security design decision 4). If the
    /// capture fails, nothing is treated as hidden: the fence still applies.
    async fn hidden_text(&self) -> std::collections::HashSet<i64> {
        let r = self
            .page_call(
                "DOMSnapshot.captureSnapshot",
                json!({ "computedStyles": crate::hidden::STYLES }),
            )
            .await;
        match r {
            Ok(r) => crate::hidden::classify(&r),
            Err(_) => Default::default(),
        }
    }

    pub async fn raw_ax_tree(&self) -> Result<Vec<Value>> {
        let r = self.page_call("Accessibility.getFullAXTree", json!({})).await?;
        Ok(r["nodes"].as_array().cloned().unwrap_or_default())
    }

    /// Take a snapshot and make it the new baseline.
    pub async fn snapshot(&self, mode: Mode) -> Result<Snapshot> {
        self.snapshot_opts(mode, false).await
    }

    /// `show_hidden` renders text a sighted user can't see (offscreen, zero
    /// size, transparent, clipped, same colour as its background) under a
    /// `hidden-text` line instead of only counting it.
    pub async fn snapshot_opts(&self, mode: Mode, show_hidden: bool) -> Result<Snapshot> {
        let (snap, doc) = self.take(mode, show_hidden).await?;
        *self.baseline.lock().await = Some(Baseline { document: doc, title: snap.title.clone(), mode, text: snap.text.clone() });
        Ok(snap)
    }

    /// What the agent should see after an action: a diff against its last
    /// snapshot of this document, or the full snapshot of a new document.
    pub async fn observe(&self, mode: Option<Mode>) -> Result<Observation> {
        let previous = self.baseline.lock().await.take();
        let mode = mode.or(previous.as_ref().map(|b| b.mode)).unwrap_or(Mode::Full);
        let snap = self.snapshot(mode).await?;
        let doc = self.baseline.lock().await.as_ref().map(|b| b.document.clone()).unwrap_or_default();
        Ok(match previous {
            Some(p) if p.document == doc && p.mode == mode => Observation::Diff(diff::diff(&p.text, &snap.text), snap, p.title),
            Some(p) if p.document == doc => Observation::Full(snap, "snapshot mode changed"),
            Some(_) => Observation::Full(snap, "new page"),
            None => Observation::Full(snap, "first snapshot"),
        })
    }

    /// Wait (up to `READY_TIMEOUT`) until the page the tab is loading has
    /// committed and parsed. A pending navigation shows an initial blank
    /// document that reports itself "complete", so readyState alone isn't
    /// enough: the committed URL must also match the URL being loaded.
    /// Returns false if the page was still loading when time ran out.
    async fn wait_until_ready(&self) -> Result<bool> {
        let page = self.page().await?;
        let deadline = tokio::time::Instant::now() + READY_TIMEOUT;
        loop {
            let target = self.cdp.call("Target.getTargetInfo", json!({ "targetId": page.target_id }), None).await?;
            let loading_url = target["targetInfo"]["url"].as_str().unwrap_or_default();
            let loading_url = loading_url.split('#').next().unwrap_or_default();
            let tree = self.page_call("Page.getFrameTree", json!({})).await?;
            let committed = tree["frameTree"]["frame"]["url"].as_str().unwrap_or_default();
            let parsed = self.ready_state().await? != "loading";
            // A failed load commits Chromium's error page (chrome-error://),
            // which never matches the URL that failed: that's done, too.
            let failed = committed.starts_with("chrome-error://");
            if parsed && (loading_url.is_empty() || loading_url == committed || failed) {
                return Ok(true);
            }
            if tokio::time::Instant::now() >= deadline {
                return Ok(false);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    async fn take(&self, mode: Mode, show_hidden: bool) -> Result<(Snapshot, String)> {
        let ready = self.wait_until_ready().await?;
        let doc = self.document_id().await?;
        let mut nodes = self.raw_ax_tree().await?;
        let info = self.page_info().await?;
        let secrets = self.secret_fields(&nodes).await;
        // Only full mode shows free text, so only it needs the layout pass.
        let mut hidden = if mode == Mode::Full { self.hidden_text().await } else { Default::default() };
        let remixed = self.is_remixed().await;
        let mut withheld = Vec::new();
        if remixed {
            let revealed = match self.revealed_by_lens().await {
                Ok(Some(ids)) => ids,
                // Can't tell what the lens brought into view: call all of it hidden.
                _ => nodes.iter().filter_map(|n| n["backendDOMNodeId"].as_i64()).collect(),
            };
            // Only these: text the lens made faint is the readability report's.
            withheld = snapshot::withhold(&mut nodes, &revealed);
            hidden.extend(revealed);
        }
        let mut refs = self.refs.lock().await;
        refs.reset_for(&doc);
        let text = snapshot::render(&nodes, &mut refs, mode, &secrets, &hidden, show_hidden, withheld);
        let count = text.matches(" ref=").count();
        Ok((
            Snapshot {
                url: info["url"].as_str().unwrap_or_default().to_string(),
                title: info["title"].as_str().unwrap_or_default().to_string(),
                text,
                refs: count,
                loading: !ready,
                remixed,
            },
            doc,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::is_secret;

    #[test]
    fn secret_fields_by_type_autocomplete_and_name() {
        let named = |n: &str| is_secret("text", "", &[n.to_string()]);
        assert!(is_secret("password", "", &[]));
        assert!(is_secret("text", "section-a cc-number", &[]));
        assert!(is_secret("text", "current-password", &[]));
        for n in ["password", "user_passwd", "new-passphrase", "cvv2", "card-number", "card_num", "cc-number", "cc_num", "one-time-code", "otp", "user[pin]", "card-csc", "ssn", "security-code", "userPin", "otpInput", "cardCsc", "OTPCode", "newSSN", "PIN"] {
            assert!(named(n), "{n}");
        }
        for n in ["note", "email", "passenger", "discard", "compass", "phone", "shipping", "hotpink", "spinner", "pinnedNote", "Pinterest", "stopTime"] {
            assert!(!named(n), "{n}");
        }
    }
}
