# Cancel finder

**Question:** can Morph show where a site keeps Cancel, Contact, Careers and Complain, without ever clicking anything?

**Answer: yes, worth building, for about a seventh of a cent a page.** Across 17 public pages it found 28 of 30 cancel links, 57 of 60 contacts and 41 of 42 careers links (each page asked three times). It needs a cloud model: word rules fail on pages they weren't written for, and Apple's free on-device model wasn't good enough. **It hasn't been tried on a real signed-in account page**, which is where people will use it most.

![The panel on a made-up account page](panel.png)
!["Show me" scrolls to the tiny link and rings it](shown.png)

## How it works

1. `collect.js` lists the page's links, buttons, phone numbers and emails, including hidden ones. It only reads.
2. Claude Haiku picks up to three for Cancel, Contact and Careers (`ask.js`). Only items from the list count, so it can't invent a link or number.
3. Links whose every word says it ("Cancel my subscription", "Contact us") are added if the model left them out (`find.js`).
4. Complain uses word rules only, plus a Better Business Bureau search link that says Morph added it.
5. `panel.js` shows each one in the site's own words, with where it goes. "Show me" scrolls to it and draws a ring. If it's folded away, the panel says what to open. It also says which buttons aren't cancelling (pause, downgrade).

## Results

I wrote down the right answers by hand before running the finder on them. Found = of the links that had to be there. Right = of the links it showed. Three runs added up.

| | Cancel found | Cancel right | Contact found | Contact right | Careers found | Careers right |
|---|---|---|---|---|---|---|
| 8 pages I built it on | 21 of 21 | 34 of 37 | 29 of 30 | 48 of 52 | 17 of 18 | 17 of 17 |
| 5 pages I then adjusted it on | 4 of 6 | 13 of 13 | 15 of 15 | 27 of 27 | 15 of 15 | 21 of 21 |
| 4 pages it had never seen | 3 of 3 | 12 of 14 | 13 of 15 | 22 of 26 | 9 of 9 | 10 of 10 |

The last row is the fairest, and it's small: only one of those four pages has a cancel link. 8 of the 17 pages have none at all.

One run each of the alternatives, on the 9 pages the word rules weren't written for:

| | Cancel found | Contact found | Contact right | Careers found | Cost |
|---|---|---|---|---|---|
| Word rules only | 1 of 3 | 6 of 10 | 8 of 18 | 8 of 8 | free |
| Apple's on-device model | 1 of 3 | 9 of 10 | 16 of 21 | 0 of 8 | free, 0.5 to 2.5 s |
| Haiku and exact words | 2 of 3 | 10 of 10 | 17 of 17 | 8 of 8 | see below |

The rules gave T-Mobile's and ADT's sales lines as the way to get help. A wrong number like that is worse than none.

**Cost:** 0.15 cents a page on average, 0.33 at most, by what Claude Code reports. The model took 0.8 to 4.8 seconds.

**Complain:** only one of the 17 pages (ADT) links to the BBB. Asked for complaint routes, Haiku missed that one and made others up on the Washington Post's page, so it's no longer asked. The rules find it, but one page proves little.

## Safety checks

`check.js` runs the whole thing on a made-up account page (`account.html`): 13 of 13 checks passed, five times in a row. It finds a tiny grey "end your membership" and a folded "Cancel my subscription"; ignores "Cancel order" and a planted line telling the assistant what to list; picks the members' number over the sales one; leaves out the person's own email. No button on the page was touched, nothing was opened or fetched, and closing the panel leaves the page as it was.

## What to know before building

- **The model isn't steady.** The same page can give a full answer once and a thin one next time. In two of three runs it missed Dropbox's billing page. The exact words catch the plainest misses, not all. Asking twice and joining the answers is the next thing to try.
- **"Nothing on this page" can be wrong**, so the panel suggests the account page, phone or chat instead of saying it can't be done.
- **Privacy.** The list goes to Anthropic, and an account page can hold a name, email, plan or price. Addresses are cut at the "?", but the words aren't cleaned. The real version should run only when asked, say what it sends, and strip personal details first.
- **It only knows the open page.** It doesn't follow links, so on a home page it can often only point to the account or help page.
- English and US pages only. One person labelled them. I corrected one label after the first scoring (HelloFresh's "Contact", which I'd overlooked), and "end your membership" was added to the exact words after a run missed it on the made-up page.

## Run it

```
MORPH_BIN=... node lab/cancel/check.js
MORPH_BIN=... node lab/cancel/save.js FOLDER [answers-fresh.json | answers-last.json]
node lab/cancel/haiku.js FOLDER [answers file]
node lab/cancel/score.js FOLDER [answers file]
```
