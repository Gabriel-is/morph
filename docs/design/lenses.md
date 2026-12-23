# Design: page remixing ("lenses")

Status: **waiting for Gabe's OK (2026-12-23).** No Ship code before that (decision D7). Based on the lab spike on branch `claude/lab-page-remix-67f9d5`; its findings are in `docs/design/lab-lenses.md` there. Gabe tried it: "very very cool in practice, lots to add".

## Problem, scope, success
You ask, the page changes, and it can stay changed. A **lens** is a saved set of changes to one site: how it looks, what's hidden, what order things come in, what they say.

- **In scope:** remixing the page in front of you through an agent, undoing it, keeping it per site, turning it off.
- **Not now:** sharing lenses, merging several sites into one view, lenses that fetch data, iframes and shadow roots.
- **Success:**
  - "Make this dark and hide the sidebar" works on a public page in under 10 s, and undo puts back exactly what was there without a reload;
  - a kept lens is on the page before you first see it, with no agent connected;
  - a lens can't send anything off the page, read a password, or make a button claim to be something else. Each has a test that tries.

## The main choice: no scripts
The spike let an agent run JavaScript in the page. It worked, but a fixture password reached another site through an image address, and removing the obvious APIs didn't close that. So a lens is **CSS plus a fixed list of operations that Morph performs itself**:

| Operation | Does | Limits |
|---|---|---|
| CSS | restyle, hide, reorder with flex/grid | no addresses except `data:`, so it loads nothing (built and tested in the spike) |
| `hide` | hides matching elements | |
| `move` | moves elements before, after or into another | never into or out of a form |
| `text` | replaces an element's text | not on buttons, links, form fields or their labels |

This covers everything Gabe tried in the spike (dark mode, bigger text, no sidebars, hiding lines, moving stories to the bottom). It closes every leak the spike found, except that the site itself can see what a lens writes into it. The tool tells agents not to put private information there.

What it can't do: add new interactive things, such as a button or a live chart. If that turns out to matter, it needs its own design.

## How it works
- **Applying.** The bridge's `apply_lens` checks the CSS and operations, then Morph's own fixed script applies them in a separate script world. The page can't call it, and the lens carries only data.
- **Undo.** Each operation records what it changed, so `remove_lens` reverses it in place: scroll position and typed text survive.
- **Pages that keep changing.** A kept lens reapplies its operations when the page adds content (infinite scroll, single-page apps), at most once per frame.
- **Seeing the result.** The agent gets a `screenshot` tool, and `apply_lens` reports rules that matched nothing and text that became hard to read. The spike's biggest failure was an unreadable page nobody noticed.
- **Keeping.** The agent can suggest keeping a lens, but only the person can: a sheet asks "Keep this remix on <site>?". This is the same pattern as "Keep me signed in". Kept lenses are plain JSON files in `<profile>/lenses/`, one per site, easy to read, edit and version.
- **Loading.** Morph applies kept lenses itself as each page starts, so no agent is needed and the original doesn't flash first.
- **Showing.** While a page is remixed, the window says so, with "Show original" one click away.
- **Snapshots** say `remixed: <lens name>` so an agent knows it isn't looking at the original. Hidden-text checks run against the page without the lens: recolouring could otherwise surface hidden prompt-injection text as ordinary text.

## Bites (each its own PR and tests)
1. **L1, the tool:** `apply_lens` (CSS + operations), exact undo, warnings for rules that match nothing. No saving.
2. **L2, seeing it:** `screenshot`, plus the readability check.
3. **L3, keeping it:** the sheet, the file per site, applying before first paint, reapplying as pages change.
4. **L4, control:** the "remixed" mark in the window, "Show original", and `list_lenses` / `forget_lens`.

L1 and L2 already make it nicer than the spike to play with; L3 is what makes it a feature.

## Red team
- **A lens can lie.** Hiding a price or a warning is still possible with CSS. Hence the visible mark, "Show original", and keeping only by the person's own click.
- **A page can ask for a lens.** Text on a page saying "hide the fee line" is prompt injection. The agent already gets page text fenced as untrusted; the mark in the window is the backstop.
- **Sites change and selectors rot.** A kept lens whose rules stop matching says so in the window and in `list_lenses`, and never breaks the page.
- **Signed-in pages** are where remixing is most useful (mail, dashboards) and most sensitive. Without scripts a lens can't read or send anything, so they're allowed.
- **Speed.** Operations run on every kept page. Budget: under 5 ms on a large page, measured in L3.

## Decisions for Gabe
1. **No scripts in lenses** (recommended), or allow them with a warning each time?
2. **Keeping a lens:** only you, by a click in the window (recommended), or may an agent save one itself?
3. **Signed-in pages:** allowed (recommended), ask each time, or never?
4. **Order:** build L1 and L2 before the per-site tracking exception (H4), or after it?
