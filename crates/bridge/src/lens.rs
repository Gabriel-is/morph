//! Page remixing ("lenses", docs/design/lenses.md): restyle, hide, move and
//! retitle parts of the page the person is looking at, then put it back.
//!
//! A lens is CSS plus a fixed list of changes that Morph makes itself. No
//! script ever comes from the agent: the lab spike showed one can send the
//! page's private data elsewhere, however many APIs are taken away.

use crate::browser::Browser;
use anyhow::{Result, bail};
use morph_lens::{Kept, LENS_JS, MAX_CHANGES, THEMES, check_change, check_css, check_theme, lens_js_with_themes};
use serde_json::{Value, json};
use std::collections::HashSet;

pub struct Applied {
    pub rules: u64,
    pub changed: u64,
    /// The page wears one of Morph's themes, whose colours win.
    pub themed: bool,
    /// CSS selectors and changes that matched nothing (the agent's own words).
    pub unmatched: Vec<String>,
    /// How many pieces of text became hard to read, and the worst of them
    /// as [text, contrast]. Page text: untrusted.
    pub faint: u64,
    pub faintest: Vec<(String, f64)>,
}

pub struct KeepAnswer {
    pub site: String,
    pub kept: bool,
    /// Not answered yet: the question is still up.
    pub waiting: bool,
}

pub struct Removed {
    pub had_lens: bool,
    /// Changes the page has since overwritten, so they couldn't be undone.
    pub lost: u64,
}

impl Browser {
    /// Is there a lens on the page? If that can't be told, yes: the check for
    /// what it brought into view then calls everything hidden.
    pub async fn is_remixed(&self) -> bool {
        !self.run_lens(json!({ "active": true }), vec![]).await.is_ok_and(|v| v == false)
    }

    /// Text and elements (by backend id) that are visible only because of the lens.
    /// Invisible text is a common way to plant instructions, so snapshots keep
    /// treating these as hidden. None: too much to check.
    pub async fn revealed_by_lens(&self) -> Result<Option<HashSet<i64>>> {
        let mut args = vec![json!({ "value": { "revealed": true } })];
        args.extend(self.resolve_all(&self.pierced().await?.closed_text).await?);
        let call = json!({ "executionContextId": self.world().await?, "functionDeclaration": LENS_JS, "arguments": args });
        let r = self.page_call("Runtime.callFunctionOn", call).await?;
        if r.get("exceptionDetails").is_some() {
            bail!("could not check what the lens shows");
        }
        let Some(list) = r["result"]["objectId"].as_str() else { return Ok(None) };
        let items = self.page_call("Runtime.getProperties", json!({ "objectId": list, "ownProperties": true })).await?;
        let mut out = HashSet::new();
        for p in items["result"].as_array().into_iter().flatten() {
            let Some(node) = p["value"]["objectId"].as_str() else { continue };
            let d = self.page_call("DOM.describeNode", json!({ "objectId": node })).await?;
            out.extend(d["node"]["backendNodeId"].as_i64());
        }
        Ok(Some(out))
    }

    async fn run_lens(&self, payload: Value, refs: Vec<String>) -> Result<Value> {
        let js = if payload["theme"].is_string() { lens_js_with_themes() } else { LENS_JS };
        let mut args = vec![json!({ "value": payload })];
        args.extend(refs.into_iter().map(|id| json!({ "objectId": id })));
        let r = self
            .page_call(
                "Runtime.callFunctionOn",
                json!({ "executionContextId": self.world().await?, "functionDeclaration": js, "arguments": args, "returnByValue": true }),
            )
            .await?;
        if let Some(e) = r.get("exceptionDetails") {
            bail!("lens failed: {}", e["exception"]["description"].as_str().unwrap_or("exception"));
        }
        let v = r["result"]["value"].clone();
        if let Some(e) = v["error"].as_str() {
            bail!("nothing was changed. {}", e.trim_start_matches("lens: "));
        }
        Ok(v)
    }

    /// Add CSS and changes to the current page. Calls stack. All or nothing:
    /// if any part is refused, none of it is applied.
    pub async fn apply_lens(&self, css: Option<&str>, changes: &[Value]) -> Result<Applied> {
        if let Some(css) = css {
            check_css(css)?;
        }
        if changes.len() > MAX_CHANGES {
            bail!("at most {MAX_CHANGES} changes per call");
        }
        let (mut checked, mut refs) = (Vec::new(), Vec::new());
        for c in changes {
            let mut c = check_change(c)?;
            if let Some(r) = c["ref"].as_str() {
                let target = self.resolve_ref(r).await?;
                c["refIndex"] = json!(refs.len());
                refs.push(target.object_id);
            }
            checked.push(c);
        }
        let document = self.document_id().await?;
        let v = self.run_lens(json!({ "css": css, "changes": checked }), refs).await?;
        // Navigated in between: it landed on a page nobody asked to remix.
        if self.document_id().await? != document {
            let _ = self.run_lens(json!({ "remove": true }), vec![]).await;
            bail!("the page changed while it was being remixed; try again");
        }
        Ok(Applied {
            rules: v["rules"].as_u64().unwrap_or(0),
            themed: v["themed"] == true,
            changed: v["changed"].as_u64().unwrap_or(0),
            unmatched: v["unmatched"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(Into::into)).collect(),
            faint: v["faint"].as_u64().unwrap_or(0),
            faintest: v["faintest"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| (f["text"].as_str().unwrap_or_default().to_string(), f["contrast"].as_f64().unwrap_or(0.0)))
                .collect(),
        })
    }

    /// The themes this Morph offers: none unless it was started with
    /// `--themes`, or if it's too old to know. Only those this bridge has.
    pub async fn themes(&self) -> Vec<&'static str> {
        let r = self.cdp.call("Morph.listThemes", json!({}), None).await.unwrap_or_default();
        THEMES.iter().filter(|t| r["themes"].as_array().is_some_and(|on| on.iter().any(|n| n == *t))).copied().collect()
    }

    /// Dress the page in one of Morph's own themes. False if it already was.
    pub async fn apply_theme(&self, name: &str) -> Result<bool> {
        check_theme(name)?;
        if !self.themes().await.contains(&name) {
            bail!("this Morph has themes switched off; it was started without --themes");
        }
        let document = self.document_id().await?;
        let v = self.run_lens(json!({ "theme": name }), vec![]).await?;
        if self.document_id().await? != document {
            let _ = self.run_lens(json!({ "remove": true }), vec![]).await;
            bail!("the page changed while it was being remixed; try again");
        }
        Ok(v["already"] != true)
    }

    /// Ask the person to keep what's on the page for every visit to its site.
    /// Morph asks in its window; only their click keeps it.
    pub async fn keep_lens(&self) -> Result<KeepAnswer> {
        let v = self.run_lens(json!({ "calls": true }), vec![]).await?;
        if v["calls"].as_array().is_none_or(Vec::is_empty) {
            bail!("this page isn't remixed, so there's nothing to keep");
        }
        // Checked here too, for a plain answer before anyone is asked.
        let lens = Kept::new(v["site"].as_str().unwrap_or_default(), &v["calls"])?;
        let r = self.cdp.call("Morph.keepLens", json!({ "site": lens.site, "calls": lens.calls }), None).await?;
        Ok(KeepAnswer { site: lens.site, kept: r["kept"] == true, waiting: r["waiting"] == true })
    }

    /// The kept lenses, and the open pages that are remixed.
    pub async fn list_lenses(&self) -> Result<Value> {
        self.cdp.call("Morph.listLenses", json!({}), None).await
    }

    pub async fn forget_lens(&self, site: &str) -> Result<()> {
        self.cdp.call("Morph.forgetLens", json!({ "site": site }), None).await.map(drop)
    }

    /// Put the page back, in place: scroll position and typed text survive.
    pub async fn remove_lens(&self) -> Result<Removed> {
        let v = self.run_lens(json!({ "remove": true }), vec![]).await?;
        Ok(Removed { had_lens: v["had"] == true, lost: v["lost"].as_u64().unwrap_or(0) })
    }
}
