# Lab: Morph on the iPhone

2026-12-25. Question: outside the EU and Japan, an iPhone browser has to use Apple's WebKit, so how much of Morph survives there? A small app answers it, tested in the simulator (iPhone 17, iOS 27.3). Lab branch, never merged.

**Verdict: adopt.** The parts that make Morph Morph carry over: page morphs run from the Mac's script and file format unchanged, and tracker blocking is as strong as on the Mac, stronger in one place. What stays behind is everything built on Chromium's automation (agents driving pages) and anything that needs Apple's approval as a browser.

**Tried on a real iPhone** (2026-12-26): it installs, opens, and signs in to a Google account with a password. Signing in with a passkey doesn't work. The ready-made morphs work on a big public site. An article there showed a notice about ads not showing; `docs/design/iphone.md` covers those.

**Not checked:** more real websites, "Continue with Google" on another site, memory and battery use, and how the app looks and feels. Everything else here is from automated tests against local pages.

## What carries over

| Part | Result | How it was tested |
|---|---|---|
| **Page morphs** (restyle, hide, move, rewrite, undo) | `lens.js` runs as it is, in its own script world the page can't see, under a strict page policy. Undo gives back exactly the original page. | The Mac's lens fixture |
| **What a morph may not do** | Loading a picture, testing a field's value, writing on a button and hiding part of a button are all refused. | Five attempts, none got through |
| **Kept morphs** | A file in the Mac's format works untouched. The page's own script never saw the original colour, and none of the first frames had the hidden sidebar. | A page that records its own colour and sidebar, frame by frame |
| **"Remixed" mark, show original, keep, forget** | Work, drawn by the app outside the page. | One test through the tab code |
| **Tracker blocking** | With blocking off, 143 requests from 26 tracker hosts arrive. With it on, none, before or after "Reject all". Facebook login and the site's own live connection still work. | The Mac's "Reject all" fixture, with a local proxy standing in for the internet |
| **Trackers in workers** | Blocked in shared workers too, live connections included. That's an open gap on the Mac. | Same fixture |
| **The built-in list always wins** | A list that allows everything can't switch it off. | Its own test |
| **Tabs** | A tab that isn't on screen can leave memory and come back with its scroll position and Back history, also after a restart. The Mac loses that history today. | Unload, restore, go back |
| **Bookmarks and history from Chrome** | The two files the Mac's import writes can be read directly. | Made-up files in the same format |
| **H.264, HEVC** | WebKit says it can play both, so no codec question on the iPhone. | Asked, not played |

**The lists.** 112,731 of the 115,805 rules about requests convert (97%), and 24,590 of the 24,967 that hide page elements. Of the 3,074 lost, 2,767 are pop-up rules, which the converter (the `adblock` crate) doesn't translate. One of Morph's own 35 rules (Google's ad pixels) didn't convert and is written out by hand; the converter stops if that ever happens to another. Compiling takes about 3 s once per list version; after that, loading takes about 0.1 s. (On the Mini's simulator. A phone will differ.)

## What doesn't carry over

| Part | Why | Instead |
|---|---|---|
| **Agents driving pages** (the MCP bridge, snapshots, clicks) | They're built on Chromium's DevTools protocol, which WebKit doesn't have. | Agents work on the computer; the phone gets the morphs they make. Remote control of a computer's tab is its own later step (P3). |
| **Chromium extensions and flags** | Another engine. | The content rules replace the blocking extension. |
| **Counting what was blocked** | WebKit doesn't tell the app. | The phone can say blocking is on, not "12 blocked here". |
| **Moving a part with a video or frame inside** | WebKit lacks `moveBefore`, so the frame starts over. | Hiding and restyling are fine. |
| **Sign-ins** | Cookies aren't imported, as decided. | Sign in again. |
| **Saved passwords** | An app can't read Chrome's. | See `docs/design/sync.md` on `main`. Whether Apple's own password filling works in Morph wasn't tested. |

**Not built, probably possible:** the 7-day cookie limit, "forget this site", stripping tracking codes from links. The privacy signal (`Sec-GPC`) isn't there; an app can add a header only to the pages it opens itself, not to what they load.

## Apple account and money

The simulator work needed no account. What each step needs:

| Step | Needs |
|---|---|
| Simulator | Nothing |
| Your own iPhone, from Xcode | A free Apple account is enough, but then the app stops after 7 days and has to be installed again, at most 3 such apps per phone. |
| TestFlight, App Store | The paid developer program. The phone build was signed with a profile that lasts a year, not 7 days, so the account in use looks like a current paid one and this should cost nothing new. **Stopped here, as asked.** |
| Being the default browser | Apple's approval on request (`com.apple.developer.web-browser`). One browser maker on Apple's forum says theirs was declined. |

**The approval matters beyond "default".** Without it the app has no service workers (measured), so some sites lose offline use and similar features. An Apple engineer says passkeys need it as well, and on the real phone Google's passkey sign-in didn't work without it. With the approval switched on in the simulator, service workers run, and trackers inside them were still blocked.

**Signing in with Google works, with a password.** This was the biggest unknown, because Google says it refuses sign-in from web views inside apps. It let Morph in on the real phone (one account, one try). Google's rule is written about the "Continue with Google" step that other sites use, and that hasn't been tried yet.

Sources:
- Free account limits: https://developer.apple.com/support/compare-memberships
- Default browser: https://developer.apple.com/documentation/xcode/preparing-your-app-to-be-the-default-browser
- Passkeys and a declined request: https://developer.apple.com/forums/thread/837755
- Other engines, EU and Japan only: https://developer.apple.com/support/alternative-browser-engines and https://developer.apple.com/support/alternative-browser-engines-jp
- WebKit rule (2.5.6): https://developer.apple.com/app-store/review/guidelines/
- Google and web views: https://developers.googleblog.com/en/upcoming-security-changes-to-googles-oauth-20-authorization-endpoint-in-embedded-webviews/

## Effort, in bites (each at most half a day, one PR, own test)

| # | Bite | Size |
|---|---|---|
| 1 | **Try it on a real phone:** Google sign-in (done), "Continue with Google", five everyday sites, memory, battery | 1 bite, needs Gabe |
| 2 | Short design doc for the app: how it looks and moves (D7) | 1, needs Gabe |
| 3 | App shell: address bar, tabs, private tabs, downloads, page errors | 3–4 |
| 4 | Tracking at the Mac's level: cookie limit, forget a site, link codes, list updates | 2–3 |
| 5 | Morphs: the shared Rust checks (`crates/lens`) as a second gate, a list of kept morphs | 1–2 |
| 6 | Pairing and sync (`docs/design/sync.md` on `main`) | its own list there |
| 7 | TestFlight and the request to Apple | 1, needs the paid program |

About 9 to 12 bites before sync. The code is the quick part: this spike's 900 or so lines were written and passing within the morning. Real sites, a real phone and Apple's answer set the pace.

## Trying it

Needs Xcode, `xcodegen` and the filter lists (`./scripts/fetch-filters.sh`). From `lab/iphone`:

- `./build.sh` converts the lists and makes the Xcode project; then run it from Xcode on a simulator.
- `./test.sh` runs the 12 tests.
- On a real iPhone, build with `CODE_SIGNING_ALLOWED=YES CODE_SIGN_STYLE=Automatic DEVELOPMENT_TEAM=<your team> -allowProvisioningUpdates` and install with `xcrun devicectl device install app`. The team stays out of the project file.

Kept morphs, `Bookmarks` and `History` go in the app's Documents folder.
