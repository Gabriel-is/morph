//! Line diff between two compact snapshots of the same document.
//!
//! Output keeps snapshot indentation and prefixes each change:
//!   `+` added, `-` removed, `~` same ref with new content.
//! The nearest unchanged ancestor is shown once (two-space prefix) so the
//! agent knows where a change sits.

use std::collections::HashMap;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub text: String,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.added + self.removed + self.changed == 0
    }

    pub fn summary(&self) -> String {
        if self.is_empty() {
            return "no changes".into();
        }
        let mut parts = Vec::new();
        if self.changed > 0 {
            parts.push(format!("{} changed", self.changed));
        }
        if self.added > 0 {
            parts.push(format!("{} added", self.added));
        }
        if self.removed > 0 {
            parts.push(format!("{} removed", self.removed));
        }
        parts.join(", ")
    }
}

enum Op {
    Keep,
    Del(usize),
    Add(usize),
}

fn indent(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

pub fn line_ref(l: &str) -> Option<&str> {
    let i = l.rfind(" ref=e")?;
    Some(&l[i + 5..].split(|c: char| c == ' ' || c == ']').next().unwrap_or(""))
}

/// LCS-based edit script over lines.
fn script(a: &[&str], b: &[&str]) -> Vec<Op> {
    // Trim common prefix/suffix first; snapshots usually differ in a few lines.
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }
    let (ma, mb) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let (n, m) = (ma.len(), mb.len());
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if ma[i] == mb[j] { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let mut ops: Vec<Op> = (0..pre).map(|_| Op::Keep).collect();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && ma[i] == mb[j] {
            ops.push(Op::Keep);
            i += 1;
            j += 1;
        } else if j < m && (i == n || dp[i][j + 1] >= dp[i + 1][j]) {
            ops.push(Op::Add(pre + j));
            j += 1;
        } else {
            ops.push(Op::Del(pre + i));
            i += 1;
        }
    }
    ops.extend((0..suf).map(|_| Op::Keep));
    ops
}

fn ancestor<'a>(lines: &[&'a str], idx: usize) -> Option<(usize, &'a str)> {
    let d = indent(lines[idx]);
    (0..idx).rev().find(|&k| indent(lines[k]) < d).map(|k| (k, lines[k]))
}

pub fn diff(old: &str, new: &str) -> Diff {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let ops = script(&a, &b);

    // A removed and an added line with the same ref are one in-place change.
    let mut del_by_ref: HashMap<&str, usize> = HashMap::new();
    for op in &ops {
        if let Op::Del(i) = op {
            if let Some(r) = line_ref(a[*i]) {
                del_by_ref.insert(r, *i);
            }
        }
    }
    let mut changed_refs: HashMap<&str, ()> = HashMap::new();
    for op in &ops {
        if let Op::Add(j) = op {
            if let Some(r) = line_ref(b[*j]) {
                if del_by_ref.contains_key(r) {
                    changed_refs.insert(r, ());
                }
            }
        }
    }

    let mut out = Diff::default();
    let mut shown_context: Option<(bool, usize)> = None; // (is_new_doc, index)
    let mut emit_context = |out: &mut Diff, lines: &[&str], idx: usize, is_new: bool| {
        if let Some((k, line)) = ancestor(lines, idx) {
            if shown_context != Some((is_new, k)) {
                out.text.push_str("  ");
                out.text.push_str(line);
                out.text.push('\n');
                shown_context = Some((is_new, k));
            }
        }
    };
    for op in &ops {
        match op {
            Op::Keep => {}
            Op::Del(i) => {
                if line_ref(a[*i]).is_some_and(|r| changed_refs.contains_key(r)) {
                    continue;
                }
                emit_context(&mut out, &a, *i, false);
                out.text.push_str(&format!("- {}\n", a[*i]));
                out.removed += 1;
            }
            Op::Add(j) => {
                emit_context(&mut out, &b, *j, true);
                let changed = line_ref(b[*j]).is_some_and(|r| changed_refs.contains_key(r));
                out.text.push_str(&format!("{} {}\n", if changed { '~' } else { '+' }, b[*j]));
                if changed {
                    out.changed += 1;
                } else {
                    out.added += 1;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "heading \"Sign up\" level=1\nform\n  textbox \"Email\" required ref=e2\n  button \"Go\" ref=e3\n";

    #[test]
    fn identical_is_empty() {
        let d = diff(OLD, OLD);
        assert!(d.is_empty());
        assert_eq!(d.text, "");
        assert_eq!(d.summary(), "no changes");
    }

    #[test]
    fn value_change_is_tilde_with_context() {
        let new = OLD.replace("textbox \"Email\" required", "textbox \"Email\" value=\"a@b\" required");
        let d = diff(OLD, &new);
        assert_eq!(d.text, "  form\n~   textbox \"Email\" value=\"a@b\" required ref=e2\n");
        assert_eq!((d.changed, d.added, d.removed), (1, 0, 0));
    }

    #[test]
    fn added_and_removed_lines() {
        let new = "heading \"Sign up\" level=1\nform\n  textbox \"Email\" required ref=e2\n  alert\n    text \"Email is invalid\"\n";
        let d = diff(OLD, new);
        assert_eq!((d.changed, d.added, d.removed), (0, 2, 1));
        assert!(d.text.contains("+   alert\n"));
        assert!(d.text.contains("-   button \"Go\" ref=e3\n"));
        assert_eq!(d.summary(), "2 added, 1 removed");
    }

    #[test]
    fn ref_extraction() {
        assert_eq!(line_ref("  button \"Go\" ref=e3"), Some("e3"));
        assert_eq!(line_ref("row: a | [button \"Open\" ref=e10]"), Some("e10"));
        assert_eq!(line_ref("text \"x\""), None);
    }
}
