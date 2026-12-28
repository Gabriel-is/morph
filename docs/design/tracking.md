# Design: "no tracking", and proof of it

Status: **approved by Gabe, 2026-12-18** (decisions below; claim wording deferred) (Design stage; D7: no Ship code before an approved design). Prompted by Drey Dossier's reel of 2026-12-16 (https://www.instagram.com/reel/DhBzVKbtO9R/):
- login.gov's redesign sets a first-party ID cookie, `nds_experiment_uuid`, through Rails `cookies.permanent` (~20 years). It "persisted" after she cleared her cookies and opened a private window.
- A GSA request for information (RFI) for login.gov asks for a **persistent device identifier** that survives VPNs, residential proxies, incognito, cookie clearing and "browser tampering", plus trust-risk scores and device-to-person link graphs.

## Problem, scope, success
If Morph says "no tracking", the claim must hold against **every** common way a site re-identifies a browser, not just third-party cookies, and each part must be **proven by an automated test**, not asserted.

- **What actually happened in the reel, technically:** the cookie was almost certainly *re-issued*, not undeletable. Visiting the site again sets a fresh ID, and an ID cookie only has to last until your next visit to link visits. Two notes:
  - Chromium already caps cookie lifetimes at 400 days, so in Morph a "2046" cookie expires in about 13 months. To be confirmed by test T0.
  - The RFI is the real threat: **stateless fingerprinting**, which no cookie setting touches.
- **Honest limits (never claimed):**
  - Morph can't hide your IP address; that needs a VPN or Tor.
  - Morph can't stop a site you **sign in to** from knowing it's you. Garden aliases (per-site identities) come later.
  - Morph can't make you indistinguishable from *all* browsers. It can stop the browser itself from being the thing that re-identifies you.
- **Claim wording (proposed):** "Morph blocks known trackers, keeps sites from tagging your browser with long-lived IDs, and resists fingerprinting. A VPN hides your IP; Morph makes sure your browser doesn't give you away." Never "untrackable".
- **Success:**
  - every technique below has a fixture and a CI test;
  - each test shows **stock Chromium tracks** (a positive control, so a pass means something) and **Morph doesn't**, or a documented limit;
  - the generated matrix is published as `docs/tracking-matrix.md`, the way `docs/metrics.md` is generated.

## The catalogue
Every row: what the technique is, what Morph does, how it's proven. Fixtures are served from two *sites*, `127.0.0.1` and `localhost`, so first-party and third-party behaviour can be tested without DNS.

### A. Stored identifiers ("tag the browser")
| # | Technique | Morph | Proof (fixture tries it; test asserts) |
|---|---|---|---|
| A1 | **Long-lived first-party ID cookie** (this reel) | Cap cookie lifetimes for sites you haven't chosen to keep: **7 days** by default (Safari ITP caps script-set ones similarly). Kept sites (you signed in and said "keep me signed in", or allowlisted) keep their lifetimes, up to Chromium's 400 days. | The fixture sets `Max-Age=630720000` (20 y) by header and by `document.cookie`. Asserts the stored expiry ≤ cap. Positive control: stock gets ≤ 400 days. |
| A2 | Third-party cookies | Blocked. | An iframe from the other site sets and reads a cookie: Morph can't read it back. |
| A3 | **Respawning** ("evercookie"): an ID copied into localStorage, IndexedDB, Cache API, a service worker, `window.name`, or a **cached resource** (ETag / Last-Modified echoed back) | **"Forget this site" clears every store at once** (cookies, all storage types, HTTP cache, service workers), so no copy survives to refill the cookie. The same runs for every non-kept site after its cap expires. Third-party storage is partitioned (Chromium default, confirmed by test). | The fixture writes the ID to every store, the test clears cookies only, revisits, and checks: stock respawns the ID (positive control). After Morph's "forget", nothing comes back. |
| A4 | **Cache-side supercookies:** HSTS pinning bits, favicon cache (F-cache, 2021), Alt-Svc / HTTP/3 tokens, TLS session resumption | Cache partitioned by top-level site (Chromium's network-state partitioning; confirmed by test). "Forget" clears the favicon DB, HSTS and network state for the site. | Favicon and ETag fixtures read the ID back across two top-level sites (must differ) and after "forget" (must be gone). HSTS needs HTTPS fixtures: Lab first. |
| A5 | **Link decoration:** IDs in URLs (`gclid`, `fbclid`, `msclkid`, `mc_eid`, `_hsenc`, `utm_*`, …) | Strip known tracking params on navigation (lists from Brave's and Firefox's query-stripping lists). | The fixture links out with each param; the server records what arrives: none. |
| A6 | **Bounce tracking:** redirect through a tracker's first-party domain to set its cookie | Chromium's bounce-tracking mitigation (DIPS) on, and storage set during a bounce is cleared. | A redirect chain through the other site; its cookie must not persist. |
| A7 | **CNAME cloaking:** a tracker hidden behind a first-party subdomain | adblock-rust CNAME uncloaking (resolve, then match the canonical name). | Lab: needs a local DNS resolver in the test; recorded as a gap until then. |

### B. Fingerprinting (the RFI: survives incognito, cookie clearing and VPNs)
Fingerprinting reads stable traits and hashes them. There are two defences:
- **Uniformity:** look like many others. Tor does this; it's only strong when *everyone* runs it.
- **Randomization ("farbling"):** tiny per-site, per-session noise. Brave does this; the fingerprint changes every session and differs per site, so it can't link visits.

**Proposed: both.** Uniform values for low-entropy traits (cheap, breaks nothing) and farbling for the high-entropy ones.

| # | Trait | Morph | Proof |
|---|---|---|---|
| B1 | Canvas 2D readback (`toDataURL`, `getImageData`) | Farble: deterministic noise keyed by (site, session seed). | The fingerprint fixture hashes the canvas. Same site, same session: equal (nothing breaks). New session or other site: different. Stock: always equal (positive control). |
| B2 | WebGL: `UNMASKED_VENDOR/RENDERER`, `readPixels`, parameter list | Uniform renderer string; farbled `readPixels`. | As B1. |
| B3 | AudioContext (OfflineAudioContext hash) | Farble. | As B1. |
| B4 | Fonts (measure-text probes, `queryLocalFonts`) | Expose a standard font set only; `queryLocalFonts` denied. | The probe for a non-standard installed font fails in Morph and succeeds in stock. |
| B5 | Hardware: `hardwareConcurrency`, `deviceMemory`, screen size and `devicePixelRatio`, `maxTouchPoints` | Uniform buckets (e.g. 8 cores, 8 GB; screen reported as the window size, rounded). | The values equal the bucket. |
| B6 | Locale and time: timezone, languages, `Intl` | Unchanged by default (changing them breaks sites). Optional "travel mode" spoofs them to match a VPN exit. | Documented limit plus the opt-in test. |
| B7 | User-Agent Client Hints (`Sec-CH-UA-*` high-entropy) | Only the low-entropy defaults; high-entropy hints refused unless kept. | The server records the request headers. |
| B8 | WebRTC local-IP leak | mDNS host candidates only (Chromium default, confirmed by test); opt-in "no non-proxied UDP" for VPN users. | ICE candidates gathered by the fixture contain no LAN IP. |
| B9 | Media devices, speech voices, battery, sensors, keyboard layout, `navigator.plugins` | Device labels hidden without permission (Chromium default); voices and keyboard layout uniform; battery and sensors off. | Values checked. |
| B10 | **The whole fingerprint** | — | An aggregate fixture combines B1–B9 into one hash (a CreepJS-style set of surfaces). Asserts: two sessions → different; two sites → different; one site within one session → stable. A Lab run also checks the public suites (EFF Cover Your Tracks, CreepJS, FingerprintJS demo); those are external sites, so they're not in CI. |

### C. Network level
| # | Technique | Morph |
|---|---|---|
| C1 | IP address | **Out of scope; stated plainly.** Recommend a VPN or Tor. A Mesh-era option could route through Gabe's own exit. |
| C2 | TLS / JA4, HTTP/2 fingerprints | **Deliberately unchanged:** Morph's network stack *is* Chrome's, so it blends in with the largest crowd. Changing it would make Morph unique. |
| C3 | DNS observation | Optional DNS-over-HTTPS (Chromium supports it); off by default until chosen. |

### D. Behaviour and automation
- Typing and mouse rhythm can identify people; agents' synthetic input is itself a signal. Out of scope for "no tracking", but listed so the claim doesn't imply it.
- CDP detection (`navigator.webdriver`, side effects of `Runtime.enable`): Morph keeps `Runtime.enable` off already. A separate "agent stealth" design if wanted; *not* part of the privacy claim.

## Interfaces
- **Settings** (theme/config file, VISION §2.9):
  - `privacy.cookie_cap_days` (default 7);
  - `privacy.kept_sites` (list);
  - `privacy.fingerprint = farble | uniform | off` (default farble);
  - `privacy.strip_link_params` (default on).
- **Agent tools (MCP):**
  - `tracking_report`: what this page tried, per category, and what was blocked, capped or farbled;
  - `forget_site(origin)`.
- **UI** (when the headed shell gets chrome): a per-site shield with the same report and a "keep this site" toggle.
- **Proof:**
  - `tests/e2e/2x-tracking-*.test.js` plus `tests/fixtures/tracking/`;
  - `npm run tracking-matrix` writes `docs/tracking-matrix.md` with columns technique | stock CEF 158 | Morph | limit.

## Order of bites (each ≤ half a day, own test, positive control included)
- **T0, Lab:** what CEF 158 already does. Confirm by test the 400-day cap, the third-party cookie default, storage and network-state partitioning, DIPS and WebRTC mDNS. Output: the first `tracking-matrix.md` (stock only) and the fixture server for two sites.
- **T1:** cookie lifetime cap + third-party cookies off + kept sites (A1, A2).
- **T2:** `forget_site` across every store + the respawn fixtures (A3, A4 partial).
- **T3:** link-decoration stripping + bounce tracking (A5, A6).
- **T4:** uniform low-entropy traits + client hints (B5, B7, B9).
- **T5:** farbling for canvas, WebGL and audio, with the seeds design (B1–B3), and the aggregate fingerprint test (B10).
- **T6:** fonts (B4) + WebRTC options (B8).
- **T7:** `tracking_report` + the published claim wording.
- **T8, Lab:** CNAME uncloaking (A7, now in H5), HSTS/favicon over HTTPS (A4), public-suite runs.
- **H1–H7:** hard-blocked tracking; see the next section. H1 and H4 come before T4.

Farbling lives in the renderer (Blink). Without patching Chromium it means **injected main-world shims** at document start in every frame and worker. Shims are detectable (a "lying" fingerprint is itself a signal, discussed below), and Brave does this inside Blink. Spike question for T5: is the shim approach good enough, or does Morph need a Chromium patch set? A patch set is a big step: Morph builds on CEF's binaries today.

## Tracking is off, and turning it on is deliberately hard (Gabe, 2026-12-22)
The trigger: a study by OpenDingo, reported by Cybernews on 2026-12-21 (https://cybernews.com/security/websites-ignore-reject-all-cookie-button-study/). It tested 9,260 EU sites that have a "Reject all" button:
- 42% (3,877) kept loading well-known trackers after the click.
- On 3,747 of those, the trackers had loaded before the person could choose, so the click changed nothing.
- 206 sites told Google the person had *agreed*.

The most common trackers were Google advertising (3,706 sites) and Google Analytics (2,791), then Meta Pixel (1,264). Microsoft Clarity, LinkedIn Insight, Microsoft Ads, HubSpot, Amazon Ads, TikTok Pixel, Criteo, Comscore and Adobe Analytics loaded on hundreds each. Across 40,215 sites, 49.5% loaded a known tracker before any consent. The study counted only well-known services, so the real figure is higher.

**Principle.** Morph never relies on a site's consent banner. Known trackers are blocked by the browser whatever the banner says, before the page runs and whether or not the person clicks anything. Tracking happens only if the person goes out of their way to allow it, one site at a time. Allowing it is meant to be annoying.

**Status 2026-12-23:** H1 parts 1 and 2 are in. With no flags, Morph blocks the floor list below (compiled in) plus EasyList and EasyPrivacy, about 140,000 rules, compiled into the app bundle. The bundler does the compiling (`crates/bundle/src/filters.rs`), so loading takes about 5 ms instead of 440 ms. Still to do: updating the lists in the background. Until then they're as old as the last `scripts/fetch-filters.sh`; the bundler warns after 7 days.

Bites (each with its own test and a positive control):
- **H1, blocking on by default.**
  - Ship EasyPrivacy + EasyList in the bundle and load them with no flags.
  - Add Morph's own **floor list**: the hosts of every vendor named above (Google Analytics, Google Tag Manager, Google Ads/DoubleClick, Meta Pixel, Microsoft Clarity/Ads, LinkedIn Insight, HubSpot, Amazon Ads, TikTok Pixel, Criteo, Comscore, Adobe Analytics).
  - The floor list is compiled in, so a missing or corrupt list folder can never turn blocking off.
  - Lists update in the background, never at the cost of the floor.
  - EasyList and EasyPrivacy are dual-licensed GPLv3 / CC BY-SA 3.0. GPLv3 is compatible with Morph's AGPL. The bundle carries a `NOTICE.txt` with the attribution, the exact versions and links to their source.
  - Known cost: Google Tag Manager, Adobe's tag manager and the HubSpot loader are blocked whole, so the rare site that loads real features through them loses those features until H4's exception exists.
  - Test: a fixture with a "Reject all" banner that loads all these vendors before and after the click. None of their requests reaches the server, in both phases. The positive control is a stock CEF launch, where they all arrive.
- **H2, consent signals.** Send `Sec-GPC: 1` and expose `navigator.globalPrivacyControl = true`, which is legally binding in some US states. These are signals only; H1 does the blocking. Morph never answers a consent framework (TCF, Google Consent Mode) with "granted".
  - Test: the header and the property are present, and the stock control has neither.
- **H3, banner auto-reject.** This is for comfort, not protection.
  - Hide or auto-reject common consent banners (port Consent-O-Matic-style rules, MIT).
  - Record a site that sets Consent Mode to "granted" after a reject (the 206-site case). `tracking_report` names it.
- **H4, the deliberately annoying exception.**
  - There is no global "allow tracking" switch.
  - Exceptions are per site, made by the person in the window. They must type the site's name, and the exception lasts for that session only (at most 24 h).
  - While one is on, a persistent bar stays in the window.
  - It can't be granted by a page, an agent, the MCP bridge, a URL or a config file.
  - Flags that weaken protection (`--cookie-cap-days=0`, a missing list) print a warning every launch.
  - The agents decision (a per-site off switch) uses this same path, so an agent can ask but never flip it.
  - Test: the bridge and a page each try to grant an exception and fail. A typed exception expires.
- **H5, first-party disguises.** These are trackers served from the site's own domain: CNAME uncloaking (A7, from T8, moved earlier) plus path rules for proxied tag managers.
  - Server-side tracking (the site forwarding data from its own servers) can't be blocked by any browser. The published matrix says so.

- **H6, Morph's own calls home (done 2026-12-24).** Found while testing H1: with no page asking, every launch contacts `www.google.com/async/folae` and `update.googleapis.com/service/update2/json` (measured for 45 s, off-screen and headed). A page-level blocker can't see these, because the browser makes them. Turn them off, then add a test that a fresh launch on a local page contacts nothing but that page. Since 2026-12-26 there is one call Morph makes on purpose, only with a window on a kept profile: easylist.to, every 4 days, for newer ad lists.
  - A proxy in front of Morph showed two more: a clock check at `clients2.google.com/time`, and a connection to `www.google.com` held open for the next search. All four are off (`no_calls_home` in `crates/shell/src/app.rs`), and `tests/e2e/32-calls-home.test.js` checks that nothing else appears.
  - The cost: Chromium's component updates are off, and with them everything it fetches that way: its list of revoked certificates, its certificate-transparency data and the Widevine module some paid video needs. The first two are now as old as the CEF release Morph is built with; Widevine isn't there at all.

- **H7, WebSockets (done, one gap left).** CEF's request hook never sees a `wss://` connection. Chromium's rule engine for extensions does, so the bundle carries a small extension with rules and no code: block WebSockets to about 99,000 tracker hosts, taken from the same lists with their exceptions (`crates/bundle/src/websockets.rs`). Chromium writes into an extension's folder, so Morph runs it from a copy in the profile, never from inside the app.
  - Tried first: CDP `Network.setBlockedURLs` and `Fetch` don't stop WebSockets.
  - Left open: shared and service workers. Chromium doesn't apply extension rules to sockets that belong to no page. Refusing to resolve the hosts (`--host-resolver-rules`) should stop them too, but some of those hosts are click-throughs (a Google search ad goes via `googleadservices.com`), so your own click would fail.
  - The extension follows the bundled lists even when `--adblock-lists` replaces them.

Order: H1 → H7 → H4 → H2 → H6 → H3 → H5. H1 and H4 come before T4 (fingerprinting).

**Settled 2026-12-22:** this principle overrode decision 2, under which signing in kept a site automatically. Only the person's explicit "keep" keeps a site now; see decision 5. H4 also makes decision 4's per-site off switch for agents last one session (at most 24 h).

H1 is more than half a day of work; split it when it's picked up (lists in the bundle, then the floor list, then background updates).

## Decisions for Gabe (asked 2026-12-18; answered below)
1. **Claim wording:** the proposed sentence, or another?
2. **Cookie cap:** 7 days, 1 day, or session-only for sites you haven't kept? And does signing in keep a site automatically, or only an explicit "keep"?
3. **Fingerprinting:** farble + uniform (proposed), uniform only (Tor-like, weaker unless widespread), or off?
4. **Agents:** the same protections when an agent drives Morph? Farbling can make bot checks challenge more often. Proposed: on by default, with a per-site off switch.

## Red team
- **"No tracking" is a legal and reputational claim.** One counterexample, and someone will post it. Hence the narrow wording, the published matrix, and listing the limits next to the claim.
- **Randomization can be detected.** Fingerprinting vendors flag inconsistent or noisy traits. Being flagged as "a privacy browser" is still not being *identified*, but some sites will add friction (captchas). This is why the per-site off switch exists.
- **Shims leak:** iframes created before the shim runs, workers, `Function.prototype.toString` checks. Each needs a test; the aggregate test covers workers and iframes.
- **Uniform values must match reality:** reporting 8 cores while timing attacks show 4 is itself a tell. Keep buckets plausible for the actual machine class.
- **The positive control can rot:** if a Chromium update starts blocking a technique by itself, the control test fails loudly, which tells us to update the matrix rather than silently claim credit.
- **Kept sites are trackable by design.** The report says so per site.
- **Licenses:** Brave's farbling and query-stripping code is MPL-2.0 (AGPL-compatible) if we port pieces. The EFF/CreepJS suites are only visited, not bundled.

## Decisions (Gabe, 2026-12-18)
1. **Claim wording: decide later.** Build the protections and the proof matrix first; pick wording once the tests show what holds.
2. **Cookie cap: 7 days** for sites you haven't kept. **Signing in keeps a site** (with "keep me signed in"), as does an explicit allowlist; kept sites retain lifetimes up to Chromium's 400 days.
3. **Fingerprinting: randomize + uniform.** Per-site, per-session farbling for canvas, WebGL and audio; common fixed values for low-entropy traits.
4. **Agents: same protections, on by default,** with a per-site off switch for sites where bot checks get in the way.
5. **Only an explicit "keep" keeps a site (Gabe, 2026-12-22).** This replaces the automatic half of decision 2. After a sign-in (a password form you submitted), Morph asks in the window: "Keep me signed in on <site>?". Only "Keep me signed in" keeps it. The site's own "remember me" box doesn't count, and a page script can trigger the question but can't answer it. Off-screen (agent) runs have no window to ask in, so they never keep a site this way. Signing in again every week is acceptable, because Morph will make signing in easy (decision 6).
6. **Passwords (Gabe, 2026-12-22): roadmap item.** Make signing in cheap enough that the 7-day cap doesn't hurt.
   - First, work well with Chromium's built-in password manager, which already offers "Save password?" in Morph, and with the common third-party ones (1Password, Bitwarden; Apple Passwords on macOS).
   - Later, maybe Morph's own password manager: free or at cost, end-to-end encrypted, and synced across devices.
   - It needs its own design doc before any code (threat model, sync, recovery).
