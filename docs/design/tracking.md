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
- **T8, Lab:** CNAME uncloaking (A7), HSTS/favicon over HTTPS (A4), public-suite runs.

Farbling lives in the renderer (Blink). Without patching Chromium it means **injected main-world shims** at document start in every frame and worker. Shims are detectable (a "lying" fingerprint is itself a signal, discussed below), and Brave does this inside Blink. Spike question for T5: is the shim approach good enough, or does Morph need a Chromium patch set? A patch set is a big step: Morph builds on CEF's binaries today.

## Decisions for Gabe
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
