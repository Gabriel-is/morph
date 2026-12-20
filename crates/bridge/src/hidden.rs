//! Which text a sighted user can't see (security design decision 4, bite 8).
//!
//! The accessibility tree already drops `display:none`, `visibility:hidden`
//! and `aria-hidden`. It keeps text that is offscreen, zero-size,
//! transparent, `font-size:0`, clipped away, or the same colour as its
//! background. That is the usual carrier for instructions planted for
//! agents, and also the legitimate `sr-only` pattern. Snapshots count it
//! and leave it out by default; `snapshot hidden=true` shows it apart.
//! The heuristics will miss cases (canvas, z-index covers): the fence is
//! the backstop, this is a filter.

use serde_json::Value;
use std::collections::HashSet;

/// Computed styles requested from `DOMSnapshot.captureSnapshot`, in order.
pub const STYLES: &[&str] = &["opacity", "font-size", "clip", "clip-path", "color", "background-color", "overflow", "background-image"];
const OPACITY: usize = 0;
const FONT_SIZE: usize = 1;
const CLIP: usize = 2;
const CLIP_PATH: usize = 3;
const COLOR: usize = 4;
const BACKGROUND: usize = 5;
const OVERFLOW: usize = 6;
const BACKGROUND_IMAGE: usize = 7;

/// Backend ids of text nodes that render invisibly, across all documents.
pub fn classify(snap: &Value) -> HashSet<i64> {
    let strings: Vec<&str> = snap["strings"].as_array().map(|a| a.iter().map(|s| s.as_str().unwrap_or("")).collect()).unwrap_or_default();
    let mut out = HashSet::new();
    for doc in snap["documents"].as_array().into_iter().flatten() {
        classify_doc(doc, &strings, &mut out);
    }
    out
}

struct Doc<'a> {
    parent: Vec<i64>,
    /// node index -> layout index
    layout_of: Vec<Option<usize>>,
    styles: Vec<Vec<&'a str>>,
    bounds: Vec<[f64; 4]>,
}

impl<'a> Doc<'a> {
    fn style(&self, node: usize, k: usize) -> &'a str {
        self.layout_of[node].and_then(|l| self.styles.get(l)).and_then(|s| s.get(k).copied()).unwrap_or("")
    }

    /// Node and its ancestors, nearest first.
    fn chain(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(node), move |&n| usize::try_from(self.parent[n]).ok())
    }
}

fn ints(v: &Value) -> Vec<i64> {
    v.as_array().map(|a| a.iter().map(|x| x.as_i64().unwrap_or(-1)).collect()).unwrap_or_default()
}

fn classify_doc(doc: &Value, strings: &[&str], out: &mut HashSet<i64>) {
    let nodes = &doc["nodes"];
    let parent = ints(&nodes["parentIndex"]);
    let kind = ints(&nodes["nodeType"]);
    let backend = ints(&nodes["backendNodeId"]);
    let layout = &doc["layout"];
    let node_index = ints(&layout["nodeIndex"]);
    let mut layout_of = vec![None; parent.len()];
    for (l, &n) in node_index.iter().enumerate() {
        if let Some(slot) = usize::try_from(n).ok().and_then(|n| layout_of.get_mut(n)) {
            *slot = Some(l);
        }
    }
    let styles = layout["styles"]
        .as_array()
        .map(|a| a.iter().map(|s| ints(s).iter().map(|&i| usize::try_from(i).ok().and_then(|i| strings.get(i).copied()).unwrap_or("")).collect()).collect())
        .unwrap_or_default();
    let bounds = layout["bounds"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|b| {
                    let f: Vec<f64> = b.as_array().map(|x| x.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default();
                    [f.first().copied().unwrap_or(0.0), f.get(1).copied().unwrap_or(0.0), f.get(2).copied().unwrap_or(0.0), f.get(3).copied().unwrap_or(0.0)]
                })
                .collect()
        })
        .unwrap_or_default();
    let d = Doc { parent, layout_of, styles, bounds };
    for n in 0..d.parent.len() {
        // Text nodes (nodeType 3) that were laid out.
        if kind.get(n) != Some(&3) {
            continue;
        }
        let Some(l) = d.layout_of[n] else { continue };
        if hidden(&d, n, l) {
            if let Some(&b) = backend.get(n) {
                out.insert(b);
            }
        }
    }
}

fn hidden(d: &Doc, n: usize, l: usize) -> bool {
    let [x, y, w, h] = d.bounds.get(l).copied().unwrap_or_default();
    // Zero-size, or entirely above or left of the page (the -9999px trick).
    if w < 1.0 || h < 1.0 || x + w <= 0.0 || y + h <= 0.0 {
        return true;
    }
    if px(d.style(n, FONT_SIZE)).is_some_and(|f| f < 1.0) {
        return true;
    }
    let mut background = None;
    for a in d.chain(n) {
        if d.style(a, OPACITY).parse::<f64>().is_ok_and(|o| o < 0.05) {
            return true;
        }
        if clipped_away(d.style(a, CLIP), d.style(a, CLIP_PATH)) {
            return true;
        }
        // A tiny clipping box (the sr-only pattern: 1 px, overflow hidden).
        if a != n {
            if let Some(&[_, _, aw, ah]) = d.layout_of[a].and_then(|al| d.bounds.get(al)) {
                if (aw <= 1.0 || ah <= 1.0) && d.styles.get(d.layout_of[a].unwrap()).and_then(|s| s.get(OVERFLOW)).is_some_and(|o| *o == "hidden" || *o == "clip") {
                    return true;
                }
            }
        }
        if background.is_none() {
            // Text over an image or gradient: its colour can't be compared.
            let image = d.style(a, BACKGROUND_IMAGE);
            if !image.is_empty() && image != "none" {
                return false;
            }
            background = rgba(d.style(a, BACKGROUND)).filter(|c| c[3] > 0.5);
        }
    }
    // Same colour as what it's drawn on (white if nothing sets a background).
    let bg = background.unwrap_or([255.0, 255.0, 255.0, 1.0]);
    if let Some(fg) = rgba(d.style(n, COLOR)) {
        if fg[3] < 0.05 {
            return true;
        }
        let dist = (0..3).map(|i| (fg[i] - bg[i]).abs()).fold(0.0, f64::max);
        if dist < 8.0 {
            return true;
        }
    }
    false
}

fn px(v: &str) -> Option<f64> {
    v.strip_suffix("px")?.trim().parse().ok()
}

/// `clip: rect(0 0 0 0)`-style or `clip-path: inset(50%)`-style removal.
fn clipped_away(clip: &str, clip_path: &str) -> bool {
    if let Some(inner) = clip.strip_prefix("rect(").and_then(|r| r.strip_suffix(')')) {
        let v: Vec<f64> = inner.split([',', ' ']).filter(|t| !t.is_empty()).filter_map(px).collect();
        if v.len() == 4 && (v[2] - v[0]).abs() <= 1.0 || v.len() == 4 && (v[1] - v[3]).abs() <= 1.0 {
            return true;
        }
    }
    clip_path.starts_with("inset(") && ["50%", "100%"].iter().any(|p| clip_path.contains(p))
}

/// `rgb(r, g, b)` / `rgba(r, g, b, a)` as computed styles report them.
fn rgba(v: &str) -> Option<[f64; 4]> {
    let inner = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb("))?.strip_suffix(')')?;
    let p: Vec<f64> = inner.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    match p.as_slice() {
        [r, g, b] => Some([*r, *g, *b, 1.0]),
        [r, g, b, a] => Some([*r, *g, *b, *a]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_styles() {
        assert_eq!(rgba("rgb(255, 255, 255)"), Some([255.0, 255.0, 255.0, 1.0]));
        assert_eq!(rgba("rgba(0, 0, 0, 0)"), Some([0.0, 0.0, 0.0, 0.0]));
        assert!(clipped_away("rect(0px, 0px, 0px, 0px)", "none"));
        assert!(clipped_away("auto", "inset(50%)"));
        assert!(!clipped_away("auto", "none"));
        assert_eq!(px("0px"), Some(0.0));
    }
}
