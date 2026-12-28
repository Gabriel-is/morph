# Design note: ad and tracker blocking (port of Grab)

Status: approved as a port of proven work (decision D9, 2026-12-13). Lab proof: branch `lab/adblock-rust`, `lab/adblock-rust/FINDING.md`.

## What we're porting
Grab (Gabe's Chrome MV3 extension) blocks ads and trackers with **EasyList + EasyPrivacy**, converted to declarativeNetRequest rules, plus Grab's own rules (`grab.json`) and **cosmetic CSS** that hides leftover ad slots. Morph does the same *natively*, with no extension.

## Decisions
| Question | Options | Choice |
|---|---|---|
| Engine | (a) CDP `Network.setBlockedURLs` (b) CDP `Fetch` interception (c) **adblock-rust in the shell** | **(c)**. (a) was measured in the Lab: linear matching plus collateral blocking made pages *slower*. (b) costs a CDP round trip per request. adblock-rust (Brave's engine, MPL-2.0, AGPL-compatible) is indexed and runs in-process. |
| Where to block | CDP bridge, or **CEF `on_before_resource_load`** (IO thread) | **CEF hook.** Blocked requests never leave the browser, and it works with no agent attached. |
| What is never blocked | — | **Top-level documents**: the user or agent asked for that page. Everything else (scripts, frames, images, XHR, pings…) follows the lists, including `@@` exception rules. |
| Lists (bite 1) | bundled / downloaded / flag | `--adblock-lists=<dir>` loads every `*.txt` in the folder. `scripts/fetch-filters.sh` downloads EasyList and EasyPrivacy for development. **Since 2026-12-23** the lists are compiled into the app bundle and on by default, and the flag replaces them. **Since 2026-12-26** a Morph with a window on a kept profile also fetches newer ones from easylist.to every 4 days, the interval the lists ask for, and uses them at once (`crates/shell/src/lists.rs`). Agents' own Morphs use what was fetched but never fetch. Chromium's settings show the lists' age. The WebSocket rules still change only with the app. |
| Threading | `Mutex<Engine>` / shared `Engine` | Shared, read-only engine (`single-thread` feature off, so `Engine` is `Send + Sync`). Each request takes its own handle to it, so newer lists can take its place while Morph runs. |

## Bites
1. **Network blocking + deterministic tests** (this PR). A committed test list; the fixture server records which requests actually arrive; covers first-party vs third-party, exception rules, and never blocking the document.
2. Grab's custom rules (`grab.json`, converted) plus list download and refresh; on by default.
3. Cosmetic hiding: generic and site-specific element hiding (Grab's `cosmetic.css` / adblock-rust cosmetic resources) injected into each frame. **Done 2026-12-26** for the top page (`crates/shell/src/hide.rs`, `hide.js`); frames of the same site, and rules that need more than a CSS selector, are left.
4. Per-site off switch plus stats as commands (MCP `adblock_status`, `adblock_toggle`).

## Failure modes
- **Lists missing or unparseable:** log it and run with only the built-in tracker list (`tracker-floor.txt`, tracking design H1). Never refuse to start.
- **A bad download** (a Wi-Fi sign-in page, half a list, an older one): nothing changes, and Morph tries again an hour later.
- **Over-blocking breaks a site:** the per-site off switch (bite 4); the exception rules in the lists already cover most cases.
- **Memory:** the engine with both lists costs ~430 ms to load (measured) and some tens of MB. It's measured in the memory benchmark (D12) and must pay for itself, which it does on ad-heavy sites.

## Red team
- **Is blocking at the IO thread enough?** Service workers and requests with no frame still pass through `on_before_resource_load`; they have no frame, so the referrer is used as the source.
- **Is it a privacy leak?** Blocking is all local, with no list telemetry. Fetching the lists tells easylist.to that someone at this address uses them: two public files, no cookies.
- **Anti-adblock scripts:** out of scope for bite 1. Cosmetic and scriptlet rules (bite 3+) are where that fight happens.
- **Licenses:** EasyList is dual GPLv3 / CC BY-SA 3.0, and GPLv3 is compatible with AGPL (§13). The lists are *downloaded*, not committed; the committed test list is our own.
