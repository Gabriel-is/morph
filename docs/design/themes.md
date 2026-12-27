# Design: themes, push-button remixes

Status: **T1 and T2 built, 2026-12-27**, behind `--themes`; the rest is proposed. The lab prototype, which looks further than T1 does, is on branch [`lab/sweater-mode`](https://github.com/Gabriel-is/morph/tree/lab/sweater-mode/lab/sweater-mode), with numbers and pictures in its [FINDING.md](https://github.com/Gabriel-is/morph/blob/lab/sweater-mode/lab/sweater-mode/FINDING.md). Gabe's open choices are at the end.

## Problem, scope, success
A remix needs an idea and an agent. A theme is a finished remix you put on with one press. The first is **sweater mode**: any site as if knitted, with photos left as photos.

- **In scope:** themes that ship inside Morph, put on and taken off by the person or an agent, and kept per site.
- **Not now:** themes made by other people, themes that fetch anything, sound, mixing sites.
- **Success:** on ten varied public pages,
  - text that had enough contrast (4.5, or 3 for large text) still has it, measured from pixels;
  - no page gains sideways scrolling, and keyboard focus always shows;
  - password fields and embedded frames are untouched;
  - taking it off gives back the same HTML;
  - with 20,000 elements, no single piece of the theme's own work takes more than 50 ms.

  The lab version met all but the last on its own demo pages. On seven public pages, one got worse for reading: the shop went from 0 low pieces of text to 3. With 20,000 elements the longest hold-up went from 54 ms without the theme to 222 ms with it.

## Decisions
**1. How a theme gets its look.**
- *A: an ordinary lens.* No new power. In the lab, gradients gave wallpaper rather than wool, and a lens can't read a page's colours, so it can't check its text.
- *B: loosen the lens rules* to allow pictures and fonts. Every lens would gain them, and a picture of "Cancel" over a Delete button is exactly what those rules stop.
- *C (chosen): a separate path for our own code.* A theme is a script, tiles and a font compiled into Morph. A looser look that needs none of that, such as the newsprint one in the lab, stays an ordinary lens inside the same menu.

**2. What can be asked for.** Only a name from a fixed list. `apply_theme {theme}` takes nothing else, and a kept file holds `{"theme": "sweater"}`; other fields in that entry are dropped. A file with an unknown name is refused whole and named in `list_lenses`, like one with any other bad entry. This doesn't reopen "no scripts in lenses": agents, pages and files still can't supply one.

**3. How it goes on.** As part of the lens state in Morph's script world, so undo, the "Remixed" mark, "Show original", keeping and `snapshot`'s `remixed` all work as they do for a lens. (*Alternative:* its own state and mark: twice the code, and two things to undo.) One wording changes: the keep question says "A remix can't run scripts", which isn't true of a theme, so for one it says that the theme is part of Morph and sends nothing.

**4. Strict sites.** A site's security policy can refuse our tiles, as Hacker News's does; the font isn't affected. The theme falls back to gradient wool. (*Alternatives:* switching the page's policy off, which weakens the site's own protection, so no; or serving tiles from a Morph address that policies don't cover, which is a later improvement and must not let pages detect Morph.)

## How sweater mode works
- Each surface keeps its hue, as calmer wool under see-through tiles. Light stays light and dark stays dark. The wool gets darker or lighter until its text can be read, then each text colour is adjusted too.
- Elements get marks in one attribute; the look is in two style sheets. New and changed content is marked as it comes, in slices.
- Headings use Morph Stitch, made from Pixelify Sans (SIL Open Font License 1.1). A heading that no longer fits gets smaller stitches, then its own font back.
- Text the site hid by giving it the background's colour isn't made readable.
- Words laid over a photo keep the site's own colour, which was chosen for it. Over a coloured box beside them in the page, they're judged against that box.
- Words the site fades are judged as they look faded. If no colour is enough, the fade goes into the colour instead.
- At most 1,000 colour rules a page, since each one slows every element down; busy real pages needed 40 to 330. Past that, a new surface keeps the site's own look, and new text is cream or bark, whichever reads better.

## Red team
- **A theme is trusted code on every page it's worn on.** It runs in Morph's script world, takes no input but its name, and never puts page text into markup or CSS. A site's own fades are made again from parsed colours and numbers; one that isn't a single plain `linear-gradient` is left as the site drew it.
- **It can hide a warning's colour.** Red stays reddish, since hues are kept, but calmer. The mark and "Show original" are the way back.
- **Private fields inherit.** A field Morph never marks still takes on some of what's set around it. T1 found the theme's text fill reaching into password fields, where it could have hidden the dots; a test now compares the field's whole computed look.
- **Read at the wrong moment.** Colours read before a style sheet arrives, or halfway through a fade, are wrong ones, and `!important` makes them stick. The theme reads again when a sheet loads, and without fades. A sheet that a page's script edits in place isn't noticed until something else changes.
- **Hover sticks.** Colours read while the pointer is on something would stay after it leaves. The theme reads the small part around the pointer, the focus or a ticked box again (up to 3,000 elements; past that, only what's directly under the pointer), both when that starts and when it ends: about 5 ms a move on a page of 18,000 elements.
- **Marks can be saved.** A site may store an area being edited as it stands, so what's inside one is never marked, not even for a moment. The area itself is dressed like a field.
- **A page can answer back.** One that redraws whenever something changes would keep itself and the theme busy forever, so after 20 such rounds in a row the theme waits half a second between them.
- **Planted text.** On textured wool, text in the background's colour can show faintly to a person. Agents still see it as hidden.
- **Pages can tell** from the marks and styles that a theme is on, as they can with a lens.
- **It beats an agent's CSS** on the same page. Fine for now; the tool's reply should say so.

## Bites (each its own PR and tests)
Until T3 is in, themes need Morph to be started with `--themes`, so nobody gets one that's hard to read or slow by accident. Morph holds the switch, since a bridge can join one that's already running: the bridge asks Morph over their private socket which themes are on, offers `apply_theme` only if there are any, and Morph itself refuses to keep a theme without the switch. In a kept file, only the theme entry is passed over; the person's other changes still apply, and the file isn't touched. `list_lenses` says that its theme isn't worn; a file with nothing but a theme is simply not applied. If the person then keeps another remix on that site, the theme they can't see stays in the file.

The switch comes off after T3 and a run over ten varied public pages, by hand, that meets the success list.

1. **T1, the path (built):** the fixed list, `apply_theme`, kept files that name a theme, and sweater mode without the font and photo buttons. Tests: refused names, exact undo, keep and reload, "Show original", untouched private fields, gradients rebuilt from colours, the keep question's words, planted text still hidden from agents, taking it off while a long page is still being dressed, and the switch off (no tool, no keeping, kept file unchanged and its other entries applied).
2. **T2, readable (built):** the pixel contrast check as a test on light, dark and strict fixtures and a shop; focus and forms. `tests/bench/theme.js` measures any page the same way. On 13 public pages with text to measure (2026-12-27; some also in dark mode or further down), no text that could be read stopped being readable. The shop's low pieces, looked at again (two of them that day), weren't the theme's colours: words cut off by the edge of a banner, or meant only for screen readers. What did need fixing: hints in empty fields, faded words, captions beside their background in the page, words made of a gradient, and text that arrives later. Not covered: words drawn over a photo that isn't next to them in the page, and lists' own bullets and numbers.
3. **T3, fast:** dress what's on screen first and the rest while idle. Test: with 20,000 elements, no slice of the theme's work over 50 ms, timed by the theme itself, since such a page can stall that long without it; and a target for first paint, which went from 104 to 204 ms in the lab. Also: in the lab, one kept theme puts its tiles and font (about 180 KB as text) into the script every site's pages start with. Only pages that wear the theme should pay for it; test that other sites' script doesn't hold them.
4. **T4, charming:** the stitched font with its licence file, photo buttons, Fair Isle bands, and heading fit.
5. **T5, the button:** where Gabe chooses, with sweater and newsprint in it. The person can put a theme on with no agent.

## Choices for Gabe
1. **Where the button lives.** Recommended: the bottom right corner, where "Remixed" already shows.
2. **One site or everywhere.** Recommended: per site, with "every site" as a separate switch later.
3. **How loud.** Recommended: as in the lab pictures.
4. **What comes after sweater.** Recommended: newsprint, then "dress this site like that one". The lab finding has four ideas.
