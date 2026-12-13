//! Browser-side state the tools act on: which page tab is "current" and its
//! attached CDP session.

use crate::cdp::Cdp;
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
}

fn is_user_page(t: &Value) -> bool {
    t["type"] == "page"
        && !t["url"]
            .as_str()
            .is_some_and(|u| u.starts_with("chrome-extension://") || u.starts_with("devtools://"))
}

impl Browser {
    pub fn new(cdp: Cdp) -> Self {
        Self { cdp, page: Mutex::new(None) }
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
        for domain in ["Page.enable", "Runtime.enable"] {
            self.cdp.call(domain, json!({}), Some(&session_id)).await?;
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
