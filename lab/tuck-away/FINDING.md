# Lab: tuck away a set of tabs

**Question** (2026-12-26, roadmap idea 5): can a set of tabs be squeezed into a "ball" that costs nothing, says what's in it, and opens again whole?

**Verdict: adopt, as saved balls.** It works, it's small, and the memory comes back. Two things need a decision or a model: back history is lost, and the "topics" summary isn't good enough without AI.

`ball.js` does the tucking and the summaries, `shelf.html` is how it could look, `run.js` tests and measures both, `discard.js` tries the alternative. This branch never merges.

## What it does
- **Tuck:** notes each page's address, title, scroll position, what you typed, ticked and chose, how far a video had played, and the pages before it. Then it closes the tabs. Nothing closes until every page is noted.
- **Never kept:** passwords, card numbers, one-time codes, hidden fields and chosen files. Tested.
- **Open:** loads each page and puts those things back.
- **The shelf:** one ball per set, bigger with more pages, a tile per page. A switch says how much to say: count, sites or topics. Click a ball to see the pages, open one, or open all.

![The shelf](shots/real-inside.png)

## Numbers
One run each on the Mini, off screen, standard Morph code on the Devolutions engine build that was already there. Memory is macOS's own "footprint" of all Morph's processes.

| 11 real pages (Wikipedia, MDN, GitHub, two baking sites) | |
|---|---|
| Morph with nothing open | 262 MB |
| All 11 open | 2,856 MB |
| Tucked, after 4 s | 613 MB |
| Tucked, after 20 s | 394 MB |
| Size of both balls on disk | 4.9 KB |
| Time to tuck | 0.26 s |
| Time to open 5 again, all at once | 12.8 s (8.7 s in an earlier run) |
| Came back at the same scroll position | 5 of 5 |

- With made-up pages, everything typed, ticked and chosen came back, and nothing secret was in the ball.
- **An empty tab costs about 40 MB.** So a ball can't be a row of sleeping blank tabs; the shelf has to be one page.

## The summaries, without AI
| Ball | Sites | Topics |
|---|---|---|
| Bread | 3 Wikipedia, 1 King Arthur Baking, 1 The Perfect Loaf | sourdough (3), and 2 others |
| Browser work | 2 MDN, 2 GitHub, 2 Wikipedia | api provides (2), browser (2), chromium (2), and 2 others |

**Count and sites are right, instant and private.** Topics only finds words that pages share: "sourdough" is good, "api provides" is not. A real "what is this about" needs a model. The titles and descriptions it would read are already in the ball, so it would never need the whole pages.

## The alternative: Chromium's own unloading
Chromium can unload a tab and leave it in the tab strip. Its `chrome://discards` page works in a Morph window.
- 5 heavy test tabs: 1,326 MB open, 384 MB unloaded, 355 MB with none open. So about 6 MB each.
- By Chromium's design an unloaded tab keeps its back history. I couldn't check that: a window kept in the background never loads the tab again.
- It doesn't replace a ball: the tabs still fill the strip, and nothing is saved when Morph quits.
- **Worth having anyway** for tabs that nobody has looked at for hours. That's a separate, small idea.

## What a ball loses
- **Back history.** Chromium can't be given one. The ball remembers the earlier pages, so the shelf can list them.
- **Anything a site keeps only in memory,** such as an unsaved draft in a web editor that isn't a plain form. Morph should notice when a page would warn about leaving, and ask before tucking that one.
- **Pages that have changed or gone.** An offline copy would fix that at a cost in disk space. Not tried.
- **Scrolling inside a part of the page,** and forms inside embedded frames.

## Not checked
- Pages that need a sign-in, video position on a real site, private windows (they should never be saved), and 100 tabs at once.
- Text that a script checks as you type: putting it back worked in plain forms only.

## If it's built
1. **Tuck and open** from a menu, saved in the profile like last time's tabs (0600, web pages only, never private windows). What was typed is private, so it needs the profile's encryption or has to be left out.
2. **The shelf** as Morph's own page, with count and sites.
3. **Open lazily:** load the page you look at first, and the others when you get to them. All at once took 9 to 13 seconds for five.
4. **Topics** when Morph has a model to ask, on request, from titles and descriptions only.
5. **Sync:** a ball is a small piece of data, so it fits what `docs/design/sync.md` already carries.

**For Gabe:** does a ball leave the shelf when you open it, or stay as a saved set? I'd say it stays until you forget it, because then nothing is lost by opening it.
