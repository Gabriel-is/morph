# Design: Morph on the iPhone

Status: **approved by Gabe, 2026-12-26,** with all four recommendations (see Decisions at the end). Building; I1, I2 and I3 are done. The lab app and what it proved are in [`lab/iphone/FINDING.md`](https://github.com/Gabriel-is/morph/blob/lab/iphone/lab/iphone/FINDING.md) on branch `lab/iphone`.

**What a real phone has shown so far (2026-12-26):** the lab app installs, signs in to a Google account with a password, and changes a big public site with the ready-made morphs. Two things got in the way: passkeys don't work without Apple's approval, and an article on that site put up a notice about ads not showing.

## Scope and success
Morph on the phone is a browser you'd pick up every day: quick, no trackers, and pages look the way you want them.

- **In scope:** browsing, tabs, morphs by touch, tracker blocking as strong as the Mac's, kept sign-ins, downloads.
- **Not now:** agents driving pages (they need Chromium's automation, which WebKit lacks), an iPad layout, extensions, driving a computer's tab from the phone. Sync has its own design (`sync.md`).
- **Success:**
  - you use it instead of Safari for a week, by choice;
  - hiding something on a page takes three taps or fewer, and undo puts back exactly what was there;
  - the tests that prove blocking on the Mac pass here too, with a control run where the trackers do arrive;
  - it opens to a usable address bar in under a second on a real phone, after the first launch.

## Decisions

### 1. The screen
```
┌──────────────────────────┐
│                          │
│         the page         │
│                          │
├──────────────────────────┤
│  ‹   ( example.com )  ✦ ▢ │
└──────────────────────────┘
   back    address   morph tabs
```

| Option | Notes |
|---|---|
| (a) Address bar on top, tools below | Familiar from older browsers. Out of a thumb's reach, and it takes two strips of a small screen. |
| (b) **One bar at the bottom** | Everything is within reach. It shrinks to the site's name as you scroll down and comes back when you scroll up. |
| (c) No bar, only gestures | Most room for the page, but nothing shows where you are or that the page was changed. |

**Proposed: (b),** with four things in it: Back, the address, Morph, Tabs. Swiping along the bar goes to the next tab. Bookmarks and history move from the bar into the tabs screen, because five icons left too little room for the address. A new tab is blank with the address field ready, as decided for the Mac.

**The "Remixed" mark is the Morph button itself.** On the Mac it's a small mark in the window's corner. On the phone that would cover part of the page, so the button changes shape and says "Remixed". It stays visible when the bar shrinks. The app draws it, so a page can't cover or fake it.

**Press and hold the Morph button to see the original,** and let go to get the morph back. The same switch is in the Morph sheet, for VoiceOver and for people who can't hold a press.

### 2. Making a morph by touch
On the Mac an agent makes them. The phone has no agent.

| Option | Notes |
|---|---|
| (a) Ready-made looks, plus morphs made on the Mac | Works today in the lab app. You can't fix what annoys you on the phone. |
| (b) **(a), plus pointing at things** | Tap "Change something", tap a part of the page, then choose Hide, Bigger, Smaller or Move up/down. No AI, nothing leaves the phone. |
| (c) Ask an AI in words | The most powerful. It costs money per use and sends the page's content to a company, signed-in pages included. |
| (d) Ask the agent on your computer | No new company involved. Needs sync, a computer that's awake, and a way to show the page there. |

**Proposed: (b) first.** (d) is the natural next step once sync exists. (c) needs its own design for cost and privacy.

How pointing works: the tapped part gets an outline. **Wider** and **Narrower** pick the box around it or inside it, because the first guess is often one level off. While you point, the page itself gets no taps. The result is an ordinary morph with the same operations and the same limits (`lenses.md`): no scripts, no rewriting buttons, never part of a link or button. Selectors are built only from tag, id, class and position, never from field values.

Only your tap on "Keep on this site" keeps one, as on the Mac.

### 3. "You're using an ad blocker" notices
Sites notice that their ads didn't load and say so. Some let you close the notice, others lock the page. EasyList, which Morph already uses, removes some of them.

| Option | Notes |
|---|---|
| (a) Leave them | Honest and simple, but annoying on many sites, and it teaches people to switch blocking off. |
| (b) **Add the list made for this,** and pointing for the rest | The [Adblock Warning Removal List](https://github.com/easylist/antiadblockfilters), from the EasyList project. It hides notices and blocks the scripts that show them, and it's updated often. It has a rule for the site from the phone test. |
| (c) Trick the site into thinking ads loaded | Works on more sites, but means running our own code inside the page, and it's an endless race. |
| (d) Let the site show ads | Goes against "tracking is off, and turning it on is deliberately hard" (`tracking.md`). The typed exception (H4) is there for anyone who wants it. |

**Proposed: (b), on the phone and the Mac.** Details:
- **On the Mac it only blocks scripts for now.** Morph there can't hide parts of a page from a list yet (`adblock.md`, bite 3). On the phone the list does both.
- **It can't weaken blocking.** Lists like this contain exceptions that let ad scripts load. On the iPhone each list is compiled on its own, so an exception in one can't switch off another. On the Mac, Morph's built-in tracker list is checked first and on its own, but EasyList and EasyPrivacy share one engine, so the notice list gets a separate one there. Both get a test. The price is that notices which can only be avoided by loading the ad script will still show.
- **Exceptions about hiding do have to reach the other lists** (`#@#`, `$generichide`, `$elemhide`): they stop EasyList from hiding the empty ad slots a site checks for, or real content, and they let no request through. Compiled on their own they'd do nothing, so the bundler applies them to every list before converting. The test puts the hiding rule in one list and the exception in another.
- **For a notice the list misses:** point at it and choose Hide. If the page behind is locked in place, that Hide also lets it scroll again.
- **Morph never opens a wall by itself.** Beyond the list, it does nothing on its own about paywalls, sign-in walls or sites that lock their content. Your own Hide works on whatever you point at, and Morph can't reliably tell a notice from a wall, so there it's your choice. Content the site never sent can't be shown either way.
- **To check first:** that the list's rules convert, that they remove the notice on the site where it was seen (not tested yet), and the licence. The list's header points to EasyList's licence page (GPLv3 or CC BY-SA 3.0), but that page doesn't name this list.

### 4. Tracking
The rules are the Mac's; the means differ.

| Protection | On the iPhone |
|---|---|
| Known trackers | Works in the lab app, workers and live connections included. If the built-in list fails to load, no page opens. |
| List updates | Fetched in the background and compiled on the phone (about 3 s in the simulator). The old list stays in use until the new one is ready. |
| 7-day limit on cookies | WebKit limits the ones scripts set. Morph shortens the ones servers set. Kept sites are exempt. **To prove by test.** |
| "Keep me signed in on this site?" | Asked after a sign-in, answered only by a tap, as on the Mac. |
| Forget this site | Clears its cookies, storage and cache at once. |
| Tracking codes in links | Stripped from pages you open. |
| Privacy signal (`Sec-GPC`) | Only on pages the app opens itself; WebKit doesn't let an app add it to the rest. The matrix will say so. |
| Fingerprinting | **Not covered in this design.** WebKit has its own defences; which of them an app like Morph gets hasn't been checked. |
| Number of trackers blocked | WebKit doesn't tell the app. The phone says blocking is on and never shows a made-up count. |

The exception for one site works as in H4: you type the site's name, it lasts at most 24 hours, and a bar stays on screen meanwhile.

### 5. Tabs and memory
A tab that isn't on screen can leave memory and come back with its scroll position and Back history (works in the lab app). Four stay awake; B0 below checks that number on a real phone. When iOS ends a page to save memory, it reloads by itself; if that happens twice in a row, Morph stops and shows a Reload button instead of looping.

**Private tabs** use their own storage that never touches the disk. They aren't saved, listed in history or shown in the app switcher, and closing the last one erases everything. Kept morphs apply there, but nothing can be kept from there.

### 6. Passwords and passkeys
Passwords come from Apple's own filling, as `sync.md` proposes. Whether that works in Morph hasn't been tried. Passkeys need Apple's browser approval, so until then Morph should say so. When a sign-in page asks for a passkey, Morph shows one line, "Passkeys don't work in Morph yet. Choose another way to sign in", if it can tell; checking whether it can is part of I6.

### 7. How it's built
| Option | Notes |
|---|---|
| (a) Clean up the lab app and merge it | Fast, but lab code never merges, and it was written to answer questions. |
| (b) **A new app in `ios/`, taking the lab's proven pieces one bite at a time** | Each piece comes in with its test. |
| (c) A cross-platform kit | The web view and the lists are Apple-only anyway. |

**Proposed: (b).** SwiftUI for the app, `WKWebView` for pages.
- **`lens.js` is shared** with the Mac, not copied. The Rust checks in `crates/lens` are compiled in as well, so a morph file is checked twice, as on the Mac.
- **Lists** are converted by the bundling step that already makes the Mac's, and it fails if one of Morph's own rules doesn't convert.
- **Files** move out of the folder the Files app can see (the lab app used it for convenience). Tabs, history and morphs are encrypted while the phone is locked. Tracker lists are public, so they get the weaker setting that lets a background update open them on a locked phone.
- **Tests** run in the simulator on our own machine, through the same check that gates merges today, and only when `ios/`, `crates/lens` or the lists change.
- **The signing team** is never in the repository.

## When things go wrong
| Case | What happens |
|---|---|
| The built-in tracker list doesn't load | No page opens, and the screen says why. |
| A downloaded list is damaged | The previous one stays in use. |
| No connection | A plain page with Try again. The address stays typed in. |
| A morph makes the page unreadable | Hold the Morph button to see the original; "Stop morphing this site" is one tap further. |
| A site changes and a morph matches nothing | The Morph sheet says so. The page is untouched. |
| Pointing picks the wrong thing | Wider, Narrower or Undo. Nothing is kept until you say so. |
| The app is closed by iOS | Tabs, scroll positions and kept morphs come back. Private tabs don't. |

## Red team
- **A page fakes Morph's own questions.** It can draw a sheet that looks like ours. Ours slide over the bar, which a page can't reach, and always name the site. Nothing a page can fake gives it anything: the answers that count are taps in the app.
- **A page tricks you into pointing at something.** Pointing only hides, resizes or moves. It can't press, send or read a field.
- **Hiding can mislead,** such as hiding a warning. The mark and press-and-hold are the way back, as on the Mac.
- **A notice list is somebody else's list.** It could hide more than notices. It has no scripts in what we read of it, Morph would drop any it had, and it can't switch off the tracker rules.
- **A stolen, unlocked phone** has your sign-ins, as with any browser. An optional Face ID lock for private tabs comes with them.
- **Apple may say no** to the browser request, as it has to at least one other maker. Then Morph works, but isn't the default, has no passkeys, and some sites lack offline features. That's why the request goes in as soon as the app is good enough, and not after everything else is done.
- **Google may change its mind** about sign-ins from apps like this. Its rule is written about "Continue with Google" on other sites, which hasn't been tried yet.
- **Licences.** Apple's store terms and GPL-style licences have clashed before. Morph's own code is Gabe's to license, but the lists and libraries need a check before TestFlight or the store. That's a legal question for him at I9, not now.

## Tests
- **Carried over from the lab:** its 12 tests, including the blocking run and its control.
- **The bar:** the mark shows on every remixed page, also when the bar is small, and a page that tries to cover it can't.
- **Pointing:** hide, resize and move on a fixture, then undo gives back the same page. Attempts on a password field, half a button and a form are refused. A page that listens for taps hears none.
- **Notices:** a fixture that checks for ads and shows a notice: with the list it doesn't appear, without it it does. A list with an exception for a tracker doesn't let that tracker through, on either device. An exception that protects real content from being hidden still works.
- **Lists:** a damaged download leaves the old one in use; without the built-in list no page opens; an update works while the phone is locked.
- **Crashes:** a page that ends twice in a row stops at a Reload button.
- **The typed exception** ends after 24 hours on a moved clock, and a page can't grant one.
- **Forget this site** leaves nothing that brings an old ID back, with the Mac's fixture. **Link codes** never reach the server.
- **Cookies:** a server sets one for 20 years; it's gone after 7 days on a moved clock, and stays on a kept site.
- **Hiding a notice** lets a locked page scroll, and undo locks it again.
- **"Keep me signed in"** can't be answered by a page. **`Sec-GPC`** arrives with the pages the app opens.
- **Private tabs:** after closing, nothing of the visit is found in the app's files, and nothing can be kept from one.
- **By hand, on a real phone, at the end of each bite:** five everyday sites, one sign-in, ten minutes.

## Bites (each at most half a day, one PR, own test)
0. **B0, on the phone, needs Gabe:** Apple's password filling, five everyday sites, memory and battery. "Continue with Google" waits for I2: many sites do it in a second window that has to talk to the first, and neither the lab app nor I1 has windows.
1. **I1, a browser (done 2026-12-26):** the `ios/` project, the bar, address and search, page errors, the tracker lists, tests in the merge check. `ios/install.sh` puts it on a plugged-in iPhone.
2. **I2, tabs (done 2026-12-26):** the tabs screen, swiping, sleeping and waking, coming back after a restart, and windows a page opens as real tabs that can talk to it.
   - The tabs screen is a plain list. Pictures of pages would have to be kept somewhere, signed-in ones included.
   - Back at the start of a window closes it and returns to the page that opened it. A page and a window that can talk to it are awake or asleep together, since they only can while both are awake. Most links that open a tab don't allow talking, so those sleep on their own.
   - A page that answered a form asks before it's loaded again, so waking "Order placed" can't order twice. "No" leaves the page you were on, and the next Back goes past the form. A tab that's sending a form doesn't go to sleep.
   - The address in the bar comes from the page itself, through a script world it can't reach. WebKit's own address and Back list can both already be at a page that never came, and a page could wait for that to sit under another site's name.
   - The tabs file can hold forms you sent, because WebKit keeps them for Back. It's encrypted while the phone is locked and never goes into a backup.
   - Known gaps: a tap that opens an ad window still opens it (the lists' pop-up rules don't convert), and a tab playing sound sleeps like any other.
3. **I3, morphs (done 2026-12-26):** the Morph sheet, the mark, hold for the original, keep and forget, the Rust checks. **First useful point:** as good as the lab app, and built to last.
   - Four ready-made looks: Dark, Paper, Bigger text, Less clutter. They're built from the same operations as any other morph, and can be combined.
   - The phone runs the Mac's own script and the Mac's own checks (`crates/lens`, through the small `crates/phone`), and keeps morphs in the same file format, so sync has nothing to translate.
   - A morph you haven't kept survives the tab going to sleep, but not the app being closed.
   - Known gap: themes made on the Mac stay in the file but don't show on the phone yet.
   - **Library (done 2026-12-26):** bookmarks and history in the tabs screen, both only on this phone. History is searchable, goes back 90 days like the Mac's, is encrypted while the phone is locked and never goes into a backup.
   - **Bringing them over:** from Safari's export (Settings > Apps > Safari > Export), from the bookmarks page any browser can save, or from a Chromium browser's `Bookmarks` file. The Rust in `crates/phone` reads the file. Safari's zip also holds passwords and cards in plain text: Morph skips the passwords, looks at no more than the first kilobyte of any other file to see whether it's history (names are in the phone's language, so they don't say), stores nothing from those, and reminds you to delete the file. Bookmarks that aren't web pages, such as scripts, are left out.
   - Known gaps: a bookmark can't be renamed or moved to a folder yet, and nothing suggests pages from history while you type an address.
4. **I4, pointing:** Hide, with Wider, Narrower and Undo.
5. **I5, more pointing:** Bigger, Smaller, Move. **Notices:** the list on the phone, and unlocking a stuck page.
6. **I6, sign-ins:** the 7-day limit, "Keep me signed in", forget this site, the passkey line.
7. **I7, everyday things:** a page's own questions (alert, confirm), mail and phone links, downloads, share, find on page, private tabs with the Face ID lock. Split if it's too big.
8. **I8, the rest of tracking:** list updates, link codes, the typed exception.
9. **I9, Apple:** the browser request and TestFlight. Needs Gabe, and the licence check first.

**On the Mac, separately:** one bite adds the notice list to the bundle, in an engine of its own, and its source to `NOTICE.txt`. The WebSocket rules are made from the same lists, so its exceptions have to be kept out of those.

Then sync's B6 brings the Mac's morphs and tabs over.

## Decisions (Gabe, 2026-12-26)
1. **Changing a page on the phone:** point at things and choose Hide, Bigger, Smaller or Move, plus the ready-made looks. Asking an AI in words comes later: it costs money and sends the page to a company.
2. **"You're using an ad blocker" notices:** Morph removes them by itself with the public list, on the phone and the Mac (where it only blocks their scripts for now). Beyond that list, it leaves paywalls and locked pages alone unless you point at something and hide it yourself.
3. **One bar at the bottom,** with the Morph button showing when a page is changed. Hold it to see the original.
4. **This comes before the rest of the Mac's tracking work** (the typed exception, privacy signal and cookie banners).
