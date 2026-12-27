# The materials language

A Morph theme isn't a colour scheme. It remakes a page out of a real material, and you can watch it being made. Sweater mode is the first. This page says what a material has to have, how the parts turn up and down, and what fabric's parts are.

Status: lab prototype, 2026-12-27, whose look is now built into the real theme on branch `themes/fabric` ([themes.md](https://github.com/Gabriel-is/morph/blob/main/docs/design/themes.md) has the design once that's merged). This page stays the guide for the material and for the next ones.

## Rules
1. **Made, not patterned.** Nothing is a picture of wool. Every stitch is a strand with thickness, twist and a place in front of or behind its neighbours, and one lamp lights them all.
2. **Keep the material's limits.** Thread can't draw a hairline, so small letters get finer thread. A knitted picture has one colour per stitch and only as many yarns as a basket holds. The limits are what make it look real.
3. **Say how it's attached.** Knitted in, sewn on, drawn in thread or buttoned: each looks different, and the page's structure decides which.
4. **Loud where nobody reads, quiet where they do.** Chunky knit at the edges, smooth sweatshirt under paragraphs.
5. **Flaws are part of it.** Loose fibres, uneven stitches, corners that bunch.
6. **It can be watched being made,** in the order it really was made.
7. **Everything comes off,** piece by piece or all at once.

## What every material must answer
| Part | Fabric | Chalkboard | Pencil | Magazine |
|---|---|---|---|---|
| **Ground:** what it's on | knit, ribbing, cable, sweatshirt, felt | slate, green or black, with old wiping | parchment, graph paper, canvas, vellum | glossy stock |
| **Mark:** what draws | pile, cord, chain, satin stitch | chalk on its side or its edge | hard or soft lead, hatching | ink dots |
| **Join:** how things sit together | overlock, blanket stitch, buttons | drawn boxes, taped notes | ruled lines, paper clips | staples, a bound middle |
| **Light** | soft, soaks in | flat, dusty | shine on dark lead | gloss that moves as the page bends |
| **Limits** | one yarn per stitch | no thin lines, few colours | no colour | columns, page size |
| **Wear** | fuzz, pilling | smudges, dust in the tray | rubbing out | creased corners, frayed edges |
| **Making** | knitted, then stitched | drawn stroke by stroke | sketched, then shaded | pages turn |
| **Sound** (off at first) | needles clicking | chalk taps | scratching | a page flipping |

Paint, whiteboard, cork board collage, projector, clay, newsprint with pictures that move slightly, and fruit fit the same rows. A new material is mostly a new ground, mark and join. The rest of the machinery is shared.

## Fabric's parts, and what they're for
| On the page | Made as |
|---|---|
| Background | chunky plain knit, in the site's own colour |
| Top bar | cables, with names on sewn labels |
| Divider under it | a Fair Isle band |
| Reading area | sweatshirt fleece, sewn on with a thick overlocked edge |
| Side boxes | fleece in a second colour, blanket stitch |
| Page title | chenille: fat looped pile |
| Section headings | cord or chain stitch, following each letter's centre line |
| Smaller headings, labels, captions | satin stitch |
| Long text | thread-coloured, but still crisp letters |
| Links | a running stitch underneath |
| Buttons | felt patches with stitched words |
| Text fields | a blank patch, tacked round the edge |
| Choices | sewn-on buttons: thread through the holes means chosen |
| Photos | embroidered in long and short stitches that follow the shapes, or knitted in, one colour per stitch |

## Dials
Each goes from 0 to 1, for the whole page or one part of it. Start at the full version and let the person turn it down.

- **Amount:** how much of the page is remade.
- **Which parts:** background, headings, text, pictures, controls.
- **Size of the stitch:** fine to chunky.
- **Relief:** flat to puffy.
- **Fuzz and wear:** new to well loved.
- **Colour:** the site's own to the material's own.
- **Pictures:** untouched, framed, embroidered, knitted.
- **Making:** off, quick, full; with or without tools in view.

An agent should turn words into dials ("cosier but I can't read the menu": more fuzz, less relief on the menu), change one or two at a time, and keep what the person settles on. Materials mix by part, for example a pencil page with embroidered photos.

## Making it, as stop motion
Twelve poses a second and no in-between frames, with things set down slightly crooked and then straightened. The order is real, because the renderer records when each bit of thread went down:

1. The background is knitted down over the old page, on a wooden needle.
2. Pieces of sweatshirt are laid on, and their edges stitched round.
3. The title's pile goes in, then headings along their strokes, then text.
4. Photos fill in one yarn at a time, darkest first.

It must never keep anyone waiting: a click or key finishes it at once, and people who ask their computer for less motion don't get it. *The real theme has the first step and sewn headings, in 1.3 seconds, with both of these. The full film exists only here.*

## What the prototype showed
- Drawing is fast enough to be real. The basic cloths take about 0.45 s once per page, a title 0.15 s, a photo 0.4 to 0.6 s. What is on screen took 1.6 to 3 s on the three pages tried, measured off screen on one Mac. The film then plays at full speed.
- Film: 122 to 137 frames, 10 to 11 seconds. Likely too long for everyday use; quick should be about 2.

## Solved in the real theme
- **Any site.** It finds the reading blocks itself, instead of the hand-written lists in `sites.mjs`.
- **Readable.** Measured from pixels, drawn headings included.
- **Drawn in slices** of about 8 ms, nearest first, and kept, so the page can carry on.
- **Photos from other addresses** are knitted by a filter the browser applies, which never reads them.
- **It follows the page.** A heading whose words change drops its drawing at once and is drawn again.
- **Fonts.** SignPainter is used by name where the Mac has it, otherwise the site's own font. Nothing is shipped.
- **Copying** still works, since the words stay underneath. Not tried with a screen reader yet.

## Not solved
- Embroidered photos, cables on bars, name labels and sewn-button choices are only here.
- The dials, and an agent that learns them.
- The full film, piece by piece and photo by photo.

## Try it
From the top of the repo, with the tests' packages installed (`cd tests && npm install`) and Google Chrome on the Mac:

    node lab/fabric/sites.mjs wiki live

`dog` and `news` work too. `board.html` shows every material by itself.

`node lab/fabric/try.mjs <folder> <address...>` puts the real theme's script on any page in Chrome and reports what changed (`FILM=1` keeps the frames, `DARK=1`, `SCROLL`, `WIDTH`); run it on a branch that has `crates/lens/src/sweater/yarn.js`. `node lab/fabric/tiles.mjs` draws the theme's cloth tiles.
