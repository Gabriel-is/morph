# The language dial: some of the page in Ukrainian

**Question:** can Morph swap a share of a page's words, 0 to 30%, into Ukrainian at a learner's level, without breaking sentences? And is it better done free on the Mac or with Claude Haiku?

**Answer:** yes up to about 20%, with Haiku, once a grammar check in front of it throws out what doesn't fit. **30% isn't reached** on most pages. The Mac's own translator is free but gets more wrong and tops out near 10%.

| | Mac, free | Haiku alone | Haiku, then the check |
|---|---|---|---|
| Wrong swaps (blind, see below) | 19 of 180 (11%) | 19 of 100 (19%) | 3 of 80 (4%) |
| Most of a page it can fill | 5–14% | 34–38% | 12–27% on ten of twelve pages, 40% on a very short one, 0% on one |
| Same, with only words a learner likely knows | 0–5% | 1–8% | 0–5% |
| Cost for 1,000 words of page | nothing | about 1.5¢ | about 1.6¢ |
| Time for 1,000 words | about 48 s | about 39 s | about 41 s |

The cost is what the API would charge. Times are for the whole page; once picked, moving the dial takes under 10 ms.

![10%](shots/dial-10.png)
![30% asked for](shots/dial-30.png)

*The Happy Prince*, Project Gutenberg. Gold is a word on the learner's lists, blue is a new one. In this run the dial was set to 30% and only 12.6% was left after the check; the same page gave 21–24% in the three runs before it. Haiku picks differently every time.

## How it works

1. Morph reads the paragraphs (not menus or buttons) in a world the page can't see.
2. **Haiku** translates each sentence and names stretches that can stand in Ukrainian. **The Mac way** translates with Apple's on-device translator and looks for the same phrase on both sides with a dictionary.
3. `words.py` checks every stretch: real Ukrainian words, endings that agree with each other, the case the preposition needs, the case the English spot needs ("a lack of" wants *чистої води*), no verbs, nothing in front of an *'s*. If it can't tell, the English stays.
4. The dial takes the easiest words first, spread over the page. Turning it up only adds words.
5. Hovering shows the English, each word's dictionary form with stress, its meaning, and why it has that ending.

Turning the dial to 0 puts back the very same pieces of text. Links keep working. A swap never crosses a link or bold text.

## How the wrong ones were counted

- Round one: 200 swaps from six pages, 100 each way, shuffled with no label. I marked them, then Claude Opus marked them separately. A swap is wrong if **either** of us said so.
- The check for Haiku was written after round one. On round one's swaps it drops 16 of the 19 wrong ones, **and 31 of the 81 good ones**. That is why less of the page fills.
- Round two: 160 swaps from six pages not used before, 80 each way, marked the same way. The 4% comes from here.
- Awkward but correct swaps aren't in the table. In round two Opus called 9 of 80 Haiku ones and 4 of 80 Mac ones clumsy.

**Both judges are Claude. No Ukrainian speaker has looked at this**, and Haiku is Claude too. 80 swaps is a small sample: the true figure could be anywhere from about 1% to 11%.

## What still goes wrong

- "Never a broken sentence" is **not** met. At 4%, a page with 90 swaps has three or four mistakes. A learner can't spot them, which is the real risk here.
- Seen after the judging: "tire of *його кохана*" (should be *своєї коханої*). It passes because *кохана* is also a form of a rare old word. It is in `check.js` as a known miss. Two others seen the same way, *з мною* for *зі мною* and "when *восени* came", are now caught.
- The Mac's mistakes are of a worse kind: "Dogs" became *Сови* (owls), "the players" became *Грачі*, "the colonists" became *колонізаторів* (colonizers).
- Haiku sometimes picks whole sentences. The check refuses anything with a verb, so the National Archives page got nothing at all.

## The learner's words

The levels come from Slava's word lists, read in place and not copied here. **Its list of words the learner has proven to know is still empty** (no placement test yet), so "likely known" is a guess from Duolingo lists and how common a word is.

That guess matters: with likely-known words only, the dial stops at 5% or less, or 9% with common words added. Past that it is teaching new words: a bit over half the swaps at 10%, about three quarters at 20%. A real known-words list would change these numbers more than a better model would.

## If this gets built

- Use Haiku plus the check, offer **0–20%**, and say "about".
- Ask Haiku for more stretches, without verbs, so the check has more to choose from.
- Have a Ukrainian speaker mark a few hundred swaps first.
- Let the hover card say "this looks wrong", and drop that swap everywhere.
- Work paragraph by paragraph as the page scrolls. Nobody should wait 40 s.
- Page text goes to Claude with Haiku. The Mac way keeps it at home, so it could be the choice for private pages if its mistakes come down.
- The word meanings come from Wiktionary (CC BY-SA 4.0), which must be credited if shipped.

## Run it

Needs Slava's word lists and its Python, a signed-in `claude`, and Apple's Ukrainian language download.

```bash
swiftc -O -o /tmp/read lab/dial/read.swift
node lab/dial/check.js /tmp/read            # dial, highlights and pop-up on a made-up page
node lab/dial/read.js /tmp/read OUT         # both ways over pages.json (add pages-second.json for round two)
```

`check.js` passes 12 of 12. `judge.js` is the second opinion.
