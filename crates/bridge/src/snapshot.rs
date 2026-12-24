//! Compact accessibility snapshot: interactive and semantic nodes only, one
//! line each, with short stable refs (`e1`, `e2`...) on actionable elements.
//!
//! Format (indentation = nesting of kept nodes):
//!   heading "Create your account" level=1
//!   form
//!     textbox "Email" required ref=e2
//!     button "Create account" ref=e5

use serde_json::Value;
use std::collections::HashMap;

/// Roles an agent can act on. These get refs and are not descended into
/// (their text is already their name), except containers like listbox.
const INTERACTIVE: &[&str] = &[
    "button", "link", "textbox", "searchbox", "checkbox", "radio", "combobox", "listbox",
    "option", "menuitem", "menuitemcheckbox", "menuitemradio", "tab", "switch", "slider",
    "spinbutton", "treeitem", "textarea",
];

/// Interactive roles whose children still matter (options of a select, ...).
const DESCEND_INTERACTIVE: &[&str] = &["combobox", "listbox", "tree", "menu"];

/// Structure worth keeping even without a ref.
const SEMANTIC: &[&str] = &[
    "heading", "main", "navigation", "banner", "contentinfo", "complementary", "form",
    "search", "dialog", "alertdialog", "alert", "status", "table", "tablist", "menu",
    "menubar", "tree", "img", "image", "figure", "list", "article", "region", "code",
    "caption",
];

/// Roles that are kept only when they carry a name.
const NAMED_ONLY: &[&str] = &["region", "img", "image", "figure", "list"];

const TEXT_MAX: usize = 100;

/// Allocates refs per DOM node and keeps them stable across snapshots of the
/// same document, so diffs and follow-up actions can rely on them. Numbering
/// never restarts within a bridge session, so a ref from an earlier document
/// can never alias an element of the current one.
#[derive(Default)]
pub struct RefMap {
    pub document: String,
    next: u32,
    by_backend: HashMap<i64, String>,
    by_ref: HashMap<String, i64>,
    /// Refs handed out for earlier documents, to explain stale refs.
    retired: std::collections::HashSet<String>,
}

impl RefMap {
    /// Forget all refs when the page moves to a new document.
    pub fn reset_for(&mut self, document: &str) {
        if self.document != document {
            let mut retired = std::mem::take(&mut self.retired);
            retired.extend(self.by_ref.keys().cloned());
            let next = self.next;
            *self = RefMap { document: document.to_string(), retired, next, ..Default::default() };
        }
    }

    fn ref_for(&mut self, backend: i64) -> String {
        if let Some(r) = self.by_backend.get(&backend) {
            return r.clone();
        }
        self.next += 1;
        let r = format!("e{}", self.next);
        self.by_backend.insert(backend, r.clone());
        self.by_ref.insert(r.clone(), backend);
        r
    }

    /// True if `r` was issued for an earlier document, not this one.
    pub fn is_retired(&self, r: &str) -> bool {
        !self.by_ref.contains_key(r) && self.retired.contains(r)
    }

    pub fn backend_for(&self, r: &str) -> Option<i64> {
        self.by_ref.get(r).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Interactive + semantic nodes + visible text.
    Full,
    /// Interactive + semantic nodes, no free text.
    Interactive,
}

struct Ax<'a> {
    nodes: HashMap<&'a str, &'a Value>,
    /// DOM nodes (labels) that supplied a control's name, mapped to that
    /// name. Their text is already on the control's line, so it is dropped.
    label_for: HashMap<i64, String>,
    /// DOM nodes whose value is a secret (passwords, card numbers, one-time
    /// codes). Their value is shown as a mask, never as text.
    secrets: &'a std::collections::HashSet<i64>,
    /// Text nodes a sighted user can't see (see `hidden.rs`).
    hidden: &'a std::collections::HashSet<i64>,
    /// The hidden runs met while walking, in page order.
    hidden_runs: std::cell::RefCell<Vec<String>>,
}

/// Output buffer that merges consecutive text runs at the same depth.
#[derive(Default)]
struct Writer {
    out: String,
    text: Option<(usize, String)>,
}

impl Writer {
    fn text(&mut self, depth: usize, t: &str) {
        match &mut self.text {
            Some((d, buf)) if *d == depth => {
                buf.push(' ');
                buf.push_str(t);
            }
            _ => {
                self.flush();
                self.text = Some((depth, t.to_string()));
            }
        }
    }

    fn line(&mut self, depth: usize, l: &str) {
        self.flush();
        push_line(&mut self.out, depth, l);
    }

    fn raw(&mut self, text: &str) {
        self.flush();
        self.out.push_str(text);
    }

    fn flush(&mut self) {
        if let Some((d, t)) = self.text.take() {
            push_line(&mut self.out, d, &format!("text {}", quote(&clean(&t))));
        }
    }

    fn finish(mut self) -> String {
        self.flush();
        self.out
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn role(n: &Value) -> &str {
    s(&n["role"]["value"])
}

fn name(n: &Value) -> String {
    clean(s(&n["name"]["value"]))
}

/// Characters a page can use to hide or reorder text an agent reads
/// (security design decision 4): C0/C1 controls, bidi embeddings, overrides
/// and isolates, and zero-width characters. Note that ZWJ goes too, so
/// joined emoji read as their parts.
fn invisible(c: char) -> bool {
    matches!(c,
        '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}'..='\u{9f}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// Make page-controlled text safe to put inside the fence: strip invisible
/// characters and break up `<<<`, so a page can't forge a fence line.
pub fn sanitize(t: &str) -> String {
    let t: String = t.chars().filter(|&c| !invisible(c)).collect();
    t.replace("<<<", "\u{2039}<<")
}

fn clean(t: &str) -> String {
    let t = sanitize(t);
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > TEXT_MAX {
        let cut: String = t.chars().take(TEXT_MAX).collect();
        format!("{cut}…")
    } else {
        t
    }
}

fn prop<'a>(n: &'a Value, key: &str) -> Option<&'a Value> {
    n["properties"]
        .as_array()?
        .iter()
        .find(|p| p["name"] == key)
        .map(|p| &p["value"]["value"])
}

fn quote(t: &str) -> String {
    format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
}

/// What a name reads as when it was hidden before the page was remixed.
const WITHHELD: &str = "(hidden on the original page)";

/// Take the names of hidden things out of the tree, before anything is
/// rendered: nodes that are hidden themselves, and nodes named by hidden text
/// inside them or pointing at it. Returns what was taken out.
pub fn withhold(nodes: &mut [Value], hidden: &std::collections::HashSet<i64>) -> Vec<String> {
    let words = |v: &Value| s(v).split_whitespace().collect::<Vec<_>>().join(" ");
    let is_hidden = |n: &Value| n["backendDOMNodeId"].as_i64().is_some_and(|b| hidden.contains(&b));
    let is_text = |n: &Value| matches!(role(n), "StaticText" | "InlineTextBox" | "text");
    // Ancestors of hidden text, with that text.
    let parents: HashMap<String, String> = nodes.iter().filter_map(|n| Some((s(&n["nodeId"]).to_string(), n["parentId"].as_str()?.to_string()))).collect();
    // What's inside something hidden is hidden too (a closed dropdown's
    // options are never on the page by themselves).
    let own: std::collections::HashSet<String> = nodes.iter().filter(|n| is_hidden(n)).map(|n| s(&n["nodeId"]).to_string()).collect();
    let within_hidden = |n: &Value| {
        let mut at = n["parentId"].as_str();
        while let Some(p) = at {
            if own.contains(p) {
                return true;
            }
            at = parents.get(p).map(String::as_str);
        }
        false
    };
    let mut inside: HashMap<String, Vec<String>> = HashMap::new();
    for n in nodes.iter().filter(|n| role(n) == "StaticText" && is_hidden(n)) {
        let text = words(&n["name"]["value"]);
        let mut at = s(&n["nodeId"]);
        while let (Some(p), false) = (parents.get(at), text.is_empty()) {
            inside.entry(p.clone()).or_default().push(text.clone());
            at = p;
        }
    }
    let mut out = Vec::new();
    for n in nodes.iter_mut() {
        if is_text(n) || n.get("parentId").is_none() {
            continue; // text is dealt with where it's printed; the root is the page's title
        }
        let name = words(&n["name"]["value"]);
        let hidden_itself = is_hidden(n) || within_hidden(n);
        let within = inside.get(s(&n["nodeId"])).is_some_and(|t| t.iter().any(|t| name.contains(t.as_str())));
        let points_at = n["name"]["sources"].as_array().into_iter().flatten().any(|src| {
            [&src["nativeSourceValue"], &src["attributeValue"]]
                .iter()
                .flat_map(|v| v["relatedNodes"].as_array().into_iter().flatten())
                .any(is_hidden)
        });
        if !hidden_itself && !within && !points_at {
            continue;
        }
        if !name.is_empty() {
            out.push(name);
            n["name"]["value"] = Value::from(WITHHELD);
        }
        if hidden_itself {
            for k in ["value", "description"] {
                n[k] = Value::Null;
            }
            if let Some(p) = n["properties"].as_array_mut() {
                p.retain(|p| !matches!(s(&p["name"]), "placeholder" | "roledescription" | "valuetext" | "url" | "errormessage"));
            }
        }
    }
    out
}

/// Render the compact snapshot from `Accessibility.getFullAXTree` nodes.
pub fn render(
    nodes: &[Value],
    refs: &mut RefMap,
    mode: Mode,
    secrets: &std::collections::HashSet<i64>,
    hidden: &std::collections::HashSet<i64>,
    show_hidden: bool,
    withheld: Vec<String>,
) -> String {
    let mut label_for = HashMap::new();
    for n in nodes.iter().filter(|n| INTERACTIVE.contains(&role(n))) {
        let control = s(&n["name"]["value"]).split_whitespace().collect::<Vec<_>>().join(" ");
        for src in n["name"]["sources"].as_array().into_iter().flatten() {
            let related = src["nativeSourceValue"]["relatedNodes"]
                .as_array()
                .into_iter()
                .chain(src["attributeValue"]["relatedNodes"].as_array())
                .flatten();
            for r in related {
                if let Some(b) = r["backendDOMNodeId"].as_i64() {
                    label_for.insert(b, control.clone());
                }
            }
        }
    }
    let ax = Ax {
        nodes: nodes.iter().map(|n| (s(&n["nodeId"]), n)).collect(),
        label_for,
        secrets,
        hidden,
        hidden_runs: Default::default(),
    };
    let Some(root) = nodes.iter().find(|n| n.get("parentId").is_none()) else {
        return String::new();
    };
    let mut w = Writer::default();
    walk(&ax, root, 0, "", refs, mode, &mut w);
    let mut out = w.finish();
    let mut runs = ax.hidden_runs.into_inner();
    // A withheld name often repeats text that's listed already.
    for name in withheld {
        if !runs.contains(&name) {
            runs.push(name);
        }
    }
    if !runs.is_empty() {
        if show_hidden {
            push_line(&mut out, 0, "hidden-text (not visible on the page)");
            for r in &runs {
                push_line(&mut out, 1, &format!("text {}", quote(&clean(r))));
            }
        } else {
            let n = runs.len();
            push_line(&mut out, 0, &format!("hidden: {n} text run{} omitted (snapshot hidden=true)", if n == 1 { "" } else { "s" }));
        }
    }
    out
}

fn children<'a>(ax: &Ax<'a>, n: &'a Value) -> Vec<&'a Value> {
    n["childIds"]
        .as_array()
        .map(|ids| ids.iter().filter_map(|id| ax.nodes.get(s(id)).copied()).collect())
        .unwrap_or_default()
}

fn walk(
    ax: &Ax,
    n: &Value,
    depth: usize,
    parent_name: &str,
    refs: &mut RefMap,
    mode: Mode,
    out: &mut Writer,
) {
    let r = role(n);
    let ignored = n["ignored"].as_bool().unwrap_or(false);
    let nm = name(n);

    if !ignored && (r == "StaticText" || r == "text") {
        let raw = s(&n["name"]["value"]).split_whitespace().collect::<Vec<_>>().join(" ");
        if mode == Mode::Full
            && !raw.is_empty()
            && !parent_name.contains(raw.as_str())
            && raw.chars().any(char::is_alphanumeric)
        {
            if n["backendDOMNodeId"].as_i64().is_some_and(|b| ax.hidden.contains(&b)) {
                ax.hidden_runs.borrow_mut().push(raw);
            } else {
                out.text(depth, &raw);
            }
        }
        return;
    }

    // Table rows collapse to one line of cell text.
    if !ignored && r == "row" {
        let cells: Vec<String> = children(ax, n).iter().map(|c| row_cell(ax, c, refs, mode)).collect();
        if mode == Mode::Interactive {
            // No free text: keep only the controls, drop rows without any.
            let controls: Vec<&String> = cells.iter().filter(|c| !c.is_empty()).collect();
            if !controls.is_empty() {
                let joined: Vec<&str> = controls.iter().map(|c| c.as_str()).collect();
                out.line(depth, &format!("row: {}", joined.join(" ")));
            }
            return;
        }
        out.line(depth, &format!("row: {}", cells.join(" | ")));
        return;
    }

    let interactive = !ignored && INTERACTIVE.contains(&r);
    let semantic = !ignored
        && SEMANTIC.contains(&r)
        && !(NAMED_ONLY.contains(&r) && nm.is_empty())
        // A caption repeating its table's name adds nothing.
        && !(r == "caption" && !parent_name.is_empty());

    if interactive || semantic {
        let mut l = r.to_string();
        if !nm.is_empty() {
            l.push(' ');
            l.push_str(&quote(&nm));
        }
        l.push_str(&attrs(n, ax.secrets));
        // A native select's options fold into one attribute; pick by label.
        let options = if matches!(r, "combobox" | "listbox") { option_names(ax, n) } else { vec![] };
        if !options.is_empty() {
            let list: Vec<String> = options.iter().map(|o| quote(o)).collect();
            l.push_str(&format!(" options=[{}]", list.join(",")));
        }
        if interactive {
            if let Some(b) = n["backendDOMNodeId"].as_i64() {
                l.push_str(" ref=");
                l.push_str(&refs.ref_for(b));
            }
        }
        out.line(depth, &l);
        if interactive && (!DESCEND_INTERACTIVE.contains(&r) || !options.is_empty()) {
            return;
        }
        for c in children(ax, n) {
            walk(ax, c, depth + 1, &nm, refs, mode, out);
        }
    } else if !ignored && r == "listitem" {
        // Render the item on its own; one text line becomes `listitem "..."`,
        // one element is hoisted as-is, anything more keeps the wrapper.
        out.flush();
        let mut sub = Writer::default();
        for c in children(ax, n) {
            walk(ax, c, depth + 1, parent_name, refs, mode, &mut sub);
        }
        let body = sub.finish();
        let lines: Vec<&str> = body.lines().collect();
        match lines.as_slice() {
            [] => {}
            [one] => {
                let one = one.trim_start();
                match one.strip_prefix("text ") {
                    Some(q) => out.line(depth, &format!("listitem {q}")),
                    None => out.line(depth, one),
                }
            }
            _ => {
                out.line(depth, "listitem");
                out.raw(&body);
            }
        }
    } else if r == "caption" {
        // Skipped caption: its text is the table name already shown.
    } else {
        // Transparent wrapper (div soup, generic, ignored): hoist children.
        // A label passes its control's name down so its text is not repeated.
        let label = n["backendDOMNodeId"].as_i64().and_then(|b| ax.label_for.get(&b));
        let pass = match label {
            Some(control) => control.as_str(),
            None if nm.is_empty() => parent_name,
            None => nm.as_str(),
        };
        // Block boundaries end a text run so paragraphs don't merge.
        let block = BLOCKS.contains(&r);
        if block {
            out.flush();
        }
        for c in children(ax, n) {
            walk(ax, c, depth, pass, refs, mode, out);
        }
        if block {
            out.flush();
        }
    }
}

/// Transparent roles that still separate text runs.
const BLOCKS: &[&str] = &["paragraph", "blockquote", "listitem", "section", "group", "term", "definition"];

/// Option labels under a select-like control, if it holds only options.
fn option_names(ax: &Ax, n: &Value) -> Vec<String> {
    let mut names = Vec::new();
    let mut stack = children(ax, n);
    while let Some(c) = stack.pop() {
        match role(c) {
            "option" => names.push(name(c)),
            "StaticText" | "InlineTextBox" => {}
            _ if c["ignored"].as_bool().unwrap_or(false) || role(c) == "MenuListPopup" || role(c) == "group" => {
                stack.extend(children(ax, c));
            }
            _ => return Vec::new(),
        }
    }
    names.reverse();
    names
}

/// A cell's text, or its interactive content with refs.
fn row_cell(ax: &Ax, cell: &Value, refs: &mut RefMap, mode: Mode) -> String {
    let mut parts = Vec::new();
    let hidden_before = ax.hidden_runs.borrow().len();
    collect_cell(ax, cell, refs, mode, &mut parts);
    // The cell's own name would repeat what was just left out.
    let left_out = ax.hidden_runs.borrow().len() > hidden_before;
    if parts.is_empty() && mode == Mode::Full && !left_out { name(cell) } else { parts.join(" ") }
}

fn collect_cell(ax: &Ax, n: &Value, refs: &mut RefMap, mode: Mode, parts: &mut Vec<String>) {
    for c in children(ax, n) {
        let r = role(c);
        if INTERACTIVE.contains(&r) && !c["ignored"].as_bool().unwrap_or(false) {
            let mut l = format!("{r} {}", quote(&name(c)));
            if let Some(b) = c["backendDOMNodeId"].as_i64() {
                l.push_str(&format!(" ref={}", refs.ref_for(b)));
            }
            parts.push(format!("[{l}]"));
        } else if r == "StaticText" {
            let t = name(c);
            if !t.is_empty() && mode == Mode::Full {
                if c["backendDOMNodeId"].as_i64().is_some_and(|b| ax.hidden.contains(&b)) {
                    ax.hidden_runs.borrow_mut().push(t);
                } else {
                    parts.push(t);
                }
            }
        } else {
            collect_cell(ax, c, refs, mode, parts);
        }
    }
}

fn attrs(n: &Value, secrets: &std::collections::HashSet<i64>) -> String {
    let mut a = String::new();
    if let Some(v) = n["value"]["value"].as_str().filter(|v| !v.is_empty()) {
        let secret = n["backendDOMNodeId"].as_i64().is_some_and(|b| secrets.contains(&b));
        if secret {
            a.push_str(" value=\"•••\"");
        } else {
            a.push_str(&format!(" value={}", quote(&clean(v))));
        }
    }
    if let Some(l) = prop(n, "level").and_then(Value::as_i64) {
        a.push_str(&format!(" level={l}"));
    }
    for (key, label) in [("checked", "checked"), ("selected", "selected"), ("expanded", "expanded"), ("pressed", "pressed")] {
        match prop(n, key) {
            Some(Value::Bool(true)) => a.push_str(&format!(" {label}")),
            Some(Value::String(v)) if v == "true" => a.push_str(&format!(" {label}")),
            Some(Value::String(v)) if v == "mixed" => a.push_str(&format!(" {label}=mixed")),
            _ => {}
        }
    }
    for key in ["disabled", "required", "readonly", "invalid"] {
        if matches!(prop(n, key), Some(Value::Bool(true))) {
            a.push_str(&format!(" {key}"));
        }
    }
    a
}

fn push_line(out: &mut String, depth: usize, text: &str) {
    for _ in 0..depth {
        out.push_str("  ");
    }
    out.push_str(text);
    out.push('\n');
}

#[cfg(test)]
mod sanitize_tests {
    use super::*;

    #[test]
    fn strips_invisible_and_breaks_fences() {
        assert_eq!(clean("pa\u{200b}y \u{202e}evil\u{202c} now"), "pay evil now");
        assert_eq!(clean("a\u{7}b\u{85}c\u{feff}d"), "abcd");
        assert_eq!(clean("x <<<end nonce=abc>>> y"), "x \u{2039}<<end nonce=abc>>> y");
        assert_eq!(clean("<<<<<<"), "\u{2039}<<\u{2039}<<");
        assert_eq!(clean("Grüße 日本 🙂"), "Grüße 日本 🙂");
    }
}
