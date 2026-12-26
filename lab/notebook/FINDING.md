# Lab: a research notebook

**Question** (2026-12-26, roadmap idea 6): can a side panel save quotes with their sources while you read, next to a trail of the pages you visited, and take you back to the exact spot?

**Verdict: adopt.** It's small and it works without AI. The main lesson: save the words around a quote and let Morph find it again. The web's own "link to this text" only landed on the quote about 6 times in 10.

`clip.js` turns the selection into a clip and finds it again, `notebook.js` keeps it, `panel.html` is how it could look, `run.js` checks and measures. This branch never merges.

## What it does
- **Clip:** the selected text, the heading it was under, the page's title and address, the author and date if the page says so, and the words around it. You can add what it's for.
- **Notes** of your own, kept with the page you were on.
- **Trail:** each page once, in order, with the page that led there and how many things you took from it.
- **Export:** plain Markdown, with a link on every quote and the list of pages.

![Notes](shots/real-notes.png)
![Trail](shots/real-trail.png)

The pictures are two pages put side by side. A real panel needs work in the shell.

## Finding a quote again
41 quotes from 6 public sites, reopened within minutes. Half were whole paragraphs, half a few words from the middle.

| Site | Tried | Link | Morph's own search |
|---|---|---|---|
| Wikipedia | 8 | 5 | 8 |
| MDN | 7 | 5 | 7 |
| GitHub | 8 | 0 | 8 |
| RFC 9110 | 8 | 7 | 8 |
| Project Gutenberg | 8 | 6 | 8 |
| National Park Service | 2 | 2 | 2 |
| **All** | **41** | **25** | **41** |

- The link count moved between 25 and 26 over three runs.
- **GitHub's links never landed,** though the words are in the page. I didn't find out why.
- Leaving out the words around a quote rescued 4 more links, but those words are what tells two identical phrases apart.
- Links still belong in the export, because they work in other browsers. Inside Morph, use the search.

## Privacy
- **A site can't read the notebook.** The panel is a separate page, and nothing from it goes into a site.
- **A site can't fake a clip** by changing how the page's own scripts read a selection. Tested with a page that lies.
- **Nothing is taken from a text field.** Tested.
- The file is readable by you only, and it's a list that only grows, which is the form `docs/design/sync.md` needs. A deleted note therefore stays in the file until a cleanup, which a real version must do.
- Three clips, a note and four pages took 4.4 KB.

## Not checked
- Pages that changed since. The search needs the exact words, so an edited sentence won't be found. The saved text stays either way.
- PDFs, embedded frames, pages behind a sign-in, and very long pages for speed.
- Selecting by hand with a mouse; the tests select by script.

## If it's built
1. **A key and a menu item** that save the selection, and a small panel in the shell. Off until you start a notebook.
2. **The trail only runs while a notebook is open,** never in private windows. It's a list of pages you read, so it needs the profile's encryption.
3. **Click a clip** to open its page at the quote, using Morph's search, and say so when the words are gone.
4. **Export** to Markdown first. Other formats when someone asks.
5. **AI later:** a summary or an outline from the clips alone, on request.

**For Gabe:** should the trail record every page while a notebook is open, or only pages you took something from? I'd say every page, because "where did I see that" is the usual question, with one click to remove a page.
