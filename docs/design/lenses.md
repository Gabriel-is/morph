# Design: page remixing ("lenses")

Status: **approved by Gabe, 2026-12-23,** with all four recommendations (see Decisions). All four bites are built. Based on the lab spike on branch `claude/lab-page-remix-67f9d5`; its findings are in `docs/design/lab-lenses.md` there. Gabe tried it: "very very cool in practice, lots to add".

## Problem, scope, success
You ask, the page changes, and it can stay changed. A **lens** is a saved set of changes to one site: how it looks, what's hidden, what order things come in, what they say.

- **In scope:** remixing the page in front of you through an agent, undoing it, keeping it per site, turning it off.
- **Not now:** sharing lenses, merging several sites into one view, lenses that fetch data, iframes and shadow roots.
- **Success:**
  - "Make this dark and hide the sidebar" works on a public page in under 10 s, and undo puts back exactly what was there without a reload;
  - a kept lens is on the page before you first see it, with no agent connected;
  - a lens can't send anything off the page, read a password, or rewrite what a link, button or form field says. Each has a test that tries.

## The main choice: no scripts
The spike let an agent run JavaScript in the page. It worked, but a fixture password reached another site through an image address, and removing the obvious APIs didn't close that. So a lens is **CSS plus a fixed list of operations that Morph performs itself**:

| Operation | Does | Limits |
|---|---|---|
| CSS | restyle, hide, reorder with flex/grid | loads nothing and shows no pictures: every `url()` is refused, `data:` too, since a picture of the word "Cancel" over a Delete button needs no request. Adds no text at all, defines no fonts, reads no attributes. Rules, functions and text-like properties are checked against lists of what's allowed, after four reviews each found another way to write on a Delete button or read a field |
| `hide` | hides matching elements | a whole link or button, never part of one |
| `move` | moves elements before, after or into another | never into or out of a form, link, button or field |
| `text` | replaces an element's text | not on buttons, links, form fields or their labels |

This covers everything Gabe tried in the spike (dark mode, bigger text, no sidebars, hiding lines, moving stories to the bottom). It closes every leak the spike found, except that the site itself can see what a lens writes into it. The tool tells agents not to put private information there.

What it can't do: add new interactive things, such as a button or a live chart. If that turns out to matter, it needs its own design.

## How it works
- **Applying.** The bridge's `apply_lens` checks the CSS and operations, then Morph's own fixed script applies them in a separate script world. The page can't call it, and the lens carries only data.
- **Undo.** Each operation records what it changed, so `remove_lens` reverses it in place: scroll position and typed text survive.
- **Pages that keep changing.** A kept lens follows the page as it adds content (infinite scroll, single-page apps), before the next frame is drawn, and at most a tenth of the time on a page that never stops changing. `hide` works like CSS: what matches now is hidden, and what no longer matches is shown, as elements come, go, or change class, id or an attribute the selector names. `text` and `move` happen once per element. While a page is still arriving, elements waiting for one of those aren't drawn, for up to 3 seconds, so the original doesn't show first.
- **Seeing the result.** `screenshot` returns what's on screen, scaled to 1200 px. Passwords, card numbers, one-time codes and embedded frames (payment forms use them, and so do embedded videos) are made invisible on the page while it's taken, so they blink out for a moment; a field being typed in keeps its focus. Painting over them in the picture kept the screen still, but reviews got a card number past the paint twice, with a shadow and with an animation. `apply_lens` reports what matched nothing, and text whose contrast fell below 3 compared with the site's own colours; it stays on the list until it's fixed. If something can't be hidden, there's no picture. The spike's biggest failure was an unreadable page nobody noticed.
- **Keeping.** The agent can suggest keeping a lens, but only the person can: a sheet asks "Keep this remix on <site>?". This is the same pattern as "Keep me signed in". The question says how much the lens restyles, hides, moves and rewrites. After "Not now", the same lens isn't asked about again until Morph restarts, and only one question is up at a time. An off-screen Morph has nobody to ask, so it keeps nothing. Kept lenses are plain JSON files in `<profile>/lenses/`, one per site, easy to read, edit and version.
- **Loading.** Morph applies kept lenses itself as each page starts, so no agent is needed and the original doesn't flash first. It uses the same script world as the agent's connection (measured 2026-12-24: connections share a world of the same name, and a script set for new documents runs before the page has a root element). So an agent sees a kept lens as a lens, and can undo it for that visit; it's back on the next one. The site's `location.host` decides, port included, and frames inside a page are left alone. Each file is checked like a new lens when it's read, and its CSS again in the page; a bad one is left out and named in the log.
- **Showing.** While a page is remixed, by an agent or a kept lens, a small native mark in the bottom right corner says "Remixed", with "Show original" one click away; then it says "Original" with "Show remix". It's drawn by the window, so the page can't cover or remove it. "Show remix" isn't offered if a change started from a ref. "Show original" lasts for that visit.
- **Listing and forgetting.** `list_lenses` gives each kept lens, what it does and how many of its rules matched on the last page. When nothing in a kept lens matches, the mark says that too. `forget_lens` stops keeping one; the file is renamed to `<site>.json.forgotten`, so a mistake can be undone by hand.
- **Snapshots** say `remixed: <lens name>` so an agent knows it isn't looking at the original. Text that's visible only because of the lens stays reported as hidden: Morph checks each piece with the lens switched off, in one go so nothing flickers. Otherwise recolouring could surface planted instructions as ordinary text. If there's too much to check, all text counts as hidden. That goes for headings, links, buttons and picture descriptions too: a control stays there to act on, but reads "(hidden on the original page)".

## Bites (each its own PR and tests)
1. **L1, the tool:** `apply_lens` (CSS + operations), exact undo, warnings for rules that match nothing. No saving.
2. **L2, seeing it:** `screenshot`, plus the readability check.
3. **L3, keeping it:** the sheet, the file per site, applying before first paint, reapplying as pages change.
4. **L4, control:** the "remixed" mark in the window, "Show original", and `list_lenses` / `forget_lens`.

L1 and L2 already make it nicer than the spike to play with; L3 is what makes it a feature.

## Red team
- **A lens can lie.** Hiding a price or a warning is still possible with CSS, and so is laying retitled text over a button. Hence the visible mark, "Show original", and keeping only by the person's own click.
- **Matching can leak.** An agent learns whether a selector matched, so `[value^="h"]` could spell out a password one letter at a time (the third review did). Selectors can't test attributes that hold private values, and can test parts of only a listed few.
- **A page can ask for a lens.** Text on a page saying "hide the fee line" is prompt injection. The agent already gets page text fenced as untrusted; the mark in the window is the backstop.
- **Sites change and selectors rot.** A kept lens whose rules stop matching says so in the window and in `list_lenses`, and never breaks the page.
- **Signed-in pages** are where remixing is most useful (mail, dashboards) and most sensitive. Without scripts a lens can't read or send anything, so they're allowed.
- **Speed.** Operations run on every kept page. Measured in L3: styling alone takes under 1 ms at page start. Following changes takes about 2 to 12 ms per pass with 5,000 elements and 6 to 31 ms with 20,000, over the 5 ms budget, so passes are spaced out as above. A pass that rewrites or moves something also looks for hidden text it revealed: 60 to 90 ms with 5,000 elements.

## Known limits
- Changes work on whole web components, not on parts inside one.
- Controls inside closed shadow roots can't be seen from the page, so text slotted into one isn't protected.
- Text a site draws with `::before` or `::after` isn't checked for having been hidden before the lens. It's still fenced as untrusted.
- In a window opened by a page, the lens arrives 2 to 13 ms into the page, about when it first paints, so one frame of the original is possible there.
- A kept `hide` isn't checked for bringing something else into view; `text` and `move` are. That would take a full look at the page on every change.
- A kept `move` can confuse a page that rebuilds its own parts (some React apps). Undoing it or a reload without the lens fixes that.
- The kept lenses of every site go to every page's process, in Morph's own script world. A page can't read them there unless it breaks Chromium itself.
- Contrast over pictures and gradients isn't judged: look at the screenshot.
- CSS can still hide part of a button's label, lay other text over it, or draw shapes on it with gradients.

## Decisions (Gabe, 2026-12-23)
1. **No scripts in lenses.**
2. **Only the person keeps a lens,** by a click in the window. An agent may suggest it.
3. **Signed-in pages are allowed.**
4. **L1 and L2 come before the per-site tracking exception** (H4).
5. **Private fields and embedded frames may blink out for a moment while a screenshot is taken** (2026-12-24).
