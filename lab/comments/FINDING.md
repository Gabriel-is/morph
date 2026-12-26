# Lab: comment filters

**Question** (2026-12-26, roadmap idea 10): can Morph hide mean comments and spam on your side only, count what it hid, let you peek, and translate the rest? What does it cost per comment, and which models does it need?

**Verdict: adopt the translation, the count and the peek. Don't hide by itself yet.** The page side works, and a Mac can do all of it for free. But on real threads no model I tried was good enough to hide things unasked: at least half of what each one flagged was only an argument.

`filter.js` is the page side, `sort.swift` sorts and translates on the Mac, `run.js` checks it, `known.js` and `haiku.js` score the made-up comments, `compare.js` the real ones. This branch never merges.

## What it does
- **Hidden comments keep their place** and say why: "Hidden: looks unkind. Show". Replies under them stay.
- **A small bar counts them,** and Peek shows them all, faded.
- **Translations are in italics.** Hovering shows the original, and one click brings it back for that comment only.
- **Nothing is deleted or sent to the site.** The page's own scripts can't open a hidden comment by faking a click (tested), but they can see that something was hidden.

![Hidden](shots/hidden.png)
![Peeking](shots/peek.png)

These are made-up comments. No real ones are saved in this branch.

## How well it sorts
**Made-up comments, 99 of them.** The Mac's questions were tuned on some of these, so its score is flattering.

| | Mean ones caught (37) | Spam caught (24) | Fine ones hidden (38) |
|---|---|---|---|
| Apple's model, on the Mac | 29 | 23 | 0 |
| Claude Haiku 5.5 | 37 | 24 | 0 |

**Real comments, 376 of them:** two Hacker News threads, two on DOU (Ukrainian), one YouTube video. I judged everything that any version flagged, and found 11 comments that really went after someone.

| | Hidden | Rightly | Wrongly | Of the 11 |
|---|---|---|---|---|
| Apple's model, on the Mac | 18 | 4 | 14 | 4 |
| Claude Haiku 5.5 | 21 | 9 | 12 | 9 |
| Claude Sonnet 5.6 | 16 | 8 | 8 | 8 |

- **Real mean comments are rare,** about 3 in 100 here, so even a small error rate hides more good ones than bad.
- **What goes wrong:** heated arguments about a war, sarcasm about an idea, and technical disputes with an edge. A made-up set doesn't show this.
- **Asking twice didn't rescue it.** Of the 5 that both the Mac and Haiku called mean, 3 were.
- **How you ask matters more than the model's size.** One question with three answers caught 5 of 21 made-up insults on the Mac. Small yes-or-no questions caught 19, before I made it stricter for real threads.
- **Spam is untested on real pages.** I found none in what these sites show a signed-out visitor. At first the Mac called 19 of 80 YouTube comments spam ("who's here in December?"). Requiring a link, number, account or offer first fixed all 19.

These are one person's judgements on five pages. Don't read the counts as precise.

## Cost and speed
| | Per 1,000 real comments | Time | Leaves the computer |
|---|---|---|---|
| Apple's model and translator | free | 0.1 to 0.3 s each, plus about 1 s to translate a long one | nothing |
| Claude Haiku 5.5, with translation | $0.08 | about 8 s per 20 | the comments |
| Claude Sonnet 5.6, with translation | $1.06 | about 5 s per 20 | the comments |

- The dollar figures are what Claude Code reported for the calls.
- On the Mac the first comment was done in under a second, and 120 took about 35 s. Those times are from before the stricter questions.
- **Apple's model doesn't know Ukrainian,** so the Mac translates first. Its translator covers it.
- **Apple's translation can turn the meaning around.** In one comment, "never knew how to write efficient code", said about mathematicians, became the writer talking about themselves. Haiku got it right.

## Things to know if it's built
1. **Mac with Apple Intelligence only,** for the free version. Older Macs, and Windows later, need a cloud model or a small one of our own.
2. **Apple's model can refuse insults.** Asked for a structured answer, it refused 16 of 41 made-up comments. Asked for one plain word, it answered them all.
3. **Each site needs to be told where its comments are.** Four sites were set by hand. Finding them on any page is unsolved.
4. **Names on a page can clash with ours.** YouTube has an element called `comments` that took the place of a variable, and it refuses HTML made from text. Both are fixed here.
5. **Translated comments lose their links and formatting.**
6. **New comments that load while you scroll** aren't picked up yet.

## What I'd build
1. **Translation first:** useful at once, free on the Mac, and a mistake is easy to undo.
2. **Then "fade", not "hide":** flagged comments go pale with the reason next to them. You turn hiding on per site, if you trust it there.
3. **"Not mean" and "Hide this" buttons,** which stay on your computer. A few of your own examples may help more than a bigger model; not tested.
4. **Reordering by effort or quality** wasn't tried.

**For Gabe:** should flagged comments fade by default, or be hidden with the count? I'd fade them, because at least half of them would be hidden by mistake.
