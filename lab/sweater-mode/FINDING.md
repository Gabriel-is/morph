# Lab: sweater mode

Gabe's idea: "a fuzzy sweater mode for the internet". Any site as if it were knitted, with photos left as photos, pinned on.

**Verdict: adopt,** as a theme that ships inside Morph. It's charming, readable and undoes exactly. Very long pages need one more bite before it ships (dress what's on screen first).

![Before and after, on our own demo pages](shots/before-and-after.jpg)

Lab code: this branch is never merged. The ship plan is `docs/design/themes.md`, in its own PR.

## Try it
```bash
./lab/sweater-mode/try.sh https://en.wikipedia.org/wiki/Knitting
```
It opens a Morph window on its own profile. That site, and the ones listed in the script, wear it on every visit; "Show original" is at the bottom right. Through an agent: `apply_theme {"theme": "sweater"}`, then `remove_lens` or `keep_lens`.

## What we learned
1. **Ordinary lens CSS isn't enough.** Gradients can draw a V pattern, but it looks like wallpaper. A lens also can't read a page's colours, so it can't dye each part in its own colour or check the text on it. What makes it a sweater is pictures of wool, a stitched font and per-element colour, and those need our own code.
2. **A theme can be named but never supplied.** `apply_theme` takes a name from a fixed list in `crates/lens`. A kept file holds only `{"theme": "sweater"}`; anything else in that entry is dropped. The rules for agent-made and kept lenses are unchanged. It reuses the lens undo, the "Remixed" mark and the keep question.
3. **Dyeing beats recolouring.** Each surface keeps its hue, as calmer wool under see-through tiles, and light stays light and dark stays dark. So BBC still looks like BBC. White headers become a ribbed collar in the site's link colour.
4. **Strict sites block our pictures too.** A site's security policy (CSP) that refuses `data:` images also refuses ours: Hacker News does. The font still loads, because it's handed over as bytes. The theme then falls back to gradient wool. A shipped version could serve the tiles from a scheme of Morph's own that policies don't apply to; that's not tried.
5. **Eyes miss contrast problems.** By eye the first version looked fine. Measured from pixels, white text on orange buttons was at 2.8. Now the wool itself gets darker or lighter until its text can be read.

## Numbers (2026-12-24, debug build, off-screen, 1280 x 800)

**Reading.** Contrast of the text on screen against the worst 5% of the wool behind it. "Low" is under 4.5, or under 3 for large text.

| Page | Pieces of text | Low before | Low after | Median after |
|---|---|---|---|---|
| Demo, light | 17 | 2 | 0 | 7.0 |
| Demo, dark, strict policy | 17 | 2 | 0 | 7.5 |
| Encyclopedia (Wikipedia) | 93 | 0 | 0 | 5.3 |
| News (BBC) | 30 | 2 | 1 | 5.4 |
| Shop (IKEA) | 50 | 0 | 3 | 5.5 |
| Documentation (MDN) | 46 | 0 | 0 | 8.9 |
| Forum (Hacker News) | 248 | 211 | 0 | 5.3 |
| Forum (Discourse Meta) | 55 | 2 | 2 | 5.4 |
| Video (YouTube) | 40 | 4 | 4 | 5.2 |

The BBC piece reads 1.05 at worst but 9.6 typically, and the three IKEA ones 2.5 to 3.0 at worst but 9.8 or more typically; they're probably partly under a banner or pop-up, which wasn't checked one by one. Three of YouTube's four are the player's time display over the video; the fourth reads 5.7 typically. Discourse's two are at 4.1 and 4.2. Median contrast is lower than the sites' own: wool is softer than white.

**Layout.** No page gained sideways scrolling. The most any checked box moved or grew was 67 px on BBC (a page about 5,600 px tall), 37 px on Wikipedia (25,540 px), 13 px or less elsewhere. The cause is stitched headings wrapping differently.

**Forms and safety** (demo pages): password fields and frames get no marks and keep their own colours; the keyboard focus ring shows; buttons keep their names; content added later is dressed; text hidden in the page's own background colour is still reported to agents as hidden; undo gives back identical HTML. `theme.test.js` covers put on, keep, reload, "Show original", "Show remix" and refused names. The 36 existing lens and screenshot tests pass. The full suite wasn't run on this branch.

**Speed.** The theme kept, so it goes on at page start; medians of 5, on and off taking turns.

| | 5,000 elements | 20,000 elements |
|---|---|---|
| First paint | 44 → 88 ms | 104 → 204 ms |
| All of the page dressed | 128 ms | 1,154 ms |
| Longest the page is held up | 0 → 51 ms | 54 → 222 ms |
| Processor time for 60 steps of scrolling | 199 → 225 ms | 172 → 263 ms |

Earlier runs of the same test gave 60 to 110 ms of extra paint time and up to 358 ms for the longest hold-up, so read these as rough. Off-screen Morph draws at most 30 frames a second, so whether scrolling stays smooth at 60 or 120 wasn't measured; processor time went up 13% to 53%.

**Size.** 134 KB of tiles and font, about 180 KB as text. While no theme is kept, only pages you dress get them. Once one site's theme is kept, every site's pages get them in their start script, worn or not; what that costs wasn't measured, and it should be fixed before shipping.

## Known gaps
- The keep question still says "A remix can't run scripts", which isn't true of a theme.
- The page can tell: it can see the marks (`data-morph-yarn`) and the added styles.
- Text a site hides by giving it the background's colour can show faintly to a person on the knit.
- The theme beats an agent's own CSS on the same page, since it sits in an `!important` layer.
- Site logos and icons keep their colours. Closed web components and embedded frames stay undressed.
- Headings in scripts the font lacks (Arabic, Chinese and so on) keep the site's font.
- Not tried on signed-in pages, or in a visible window by this session.

## Parts and licences
- **Tiles** (`knit`, `fine`, `rib`, `pin`, `isle`): drawn by our own `tools/tiles.html`. AGPL-3.0 like the rest.
- **Morph Stitch**: made from [Pixelify Sans](https://github.com/eifetx/Pixelify-Sans) by `tools/stitch_font.py`, which turns every pixel into an X. SIL Open Font License 1.1 with no reserved name; it may be bundled with AGPL software and stays under the OFL (`crates/lens/src/sweater/OFL.txt`). Latin and Cyrillic; we redrew ґ and Ґ, since upstream shows a Y for ґ.

## More push-button remixes
Effort is in bites of half a day or less.

| | What it looks like | What lenses can't do today | Risk | Effort |
|---|---|---|---|---|
| **Newsprint** (prototyped) | Any page as an old broadsheet: paper, black ink, Bodoni headlines, grey photos | Nothing. [`newsprint.css`](newsprint.css) is an ordinary lens and ran on the demo, BBC and Wikipedia | Low. Loses colours that mean something, such as red for an error. A dark site's own logos can vanish | 1 to 2 |
| **Dress it like…** (mixing sites) | "Show Hacker News dressed like Wikipedia": one site's colours, type and corners on another's content | Read a second site's look as plain numbers (colours, sizes, font names) and turn them into a lens. The result is an ordinary lens | Medium. A site wearing a bank's look is a disguise, so the mark must name both sites and sign-in pages should be left out | 3 to 4 |
| **Patchwork** (mixing sites) | One quilt of squares, each a live piece of a page you picked: headlines, weather, a forum | Morph's own page that holds several sites, each kept apart, with a click opening the real one | High. Signed-in content from several sites side by side; one must never read another. Needs its own design | 8 or more |
| **Mixtape** (music) | The page gets a quiet soundtrack made from it: headings pick the chords, scrolling moves the song, long reads slow it down | Sound. A theme of ours could make it with no downloads. Playing the person's own music needs a link to their player | Medium. Never starts by itself, stops with the tab, must not talk over a video or screen reader | 4 to 5 |

![Newsprint, an ordinary lens](shots/newsprint-after.jpg)

Recommended next: **Newsprint** (almost free, and proves the button works for more than one look), then **Dress it like…**

## Choices for Gabe
1. **Where the button lives.** Default: in the "Remixed" mark's corner, with a small "Remix" button when a page is plain.
2. **One site or everywhere.** Default: per site, like other remixes. "Every site" would be a separate switch.
3. **How loud.** Default: what's in the pictures. Quieter: no cross-stitch headings, or no buttons on photos.
4. **Body text.** Default: the site's own font. A rounder, softer one is possible but shifts more layout.
5. **Collar colour.** Default: white headers take the site's link colour.

## Files
`crates/lens/src/sweater/` is the theme; `tools/` has `look.mjs` (before and after), `check.mjs` (contrast and usability) and `speed.mjs`. Pictures of other people's sites stay out of git (`local/`).
