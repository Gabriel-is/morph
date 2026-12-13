# LAB FINDING: whole-browser memory vs Chrome (2026-12-13)

**Goal (D12):** Morph uses 10–20% of Chrome's memory for the same task.

**Method** (`tests/bench/memcmp.js`): fresh profiles on Chrome 158.0.8127.109 (headless=new) vs Morph (CEF 158.0.8127.108, off-screen). macOS `footprint` over the browser's **entire process tree**, counting shared memory once. Measured after the page(s) settle.

| Scenario | Chrome | Morph | Morph + adblock-rust |
|---|---|---|---|
| weather.com, 1 page (15 s) | 1,889 MB, 56 processes | 2,892 MB (153%) | **409 MB, 7 processes (22%)** |
| 5 sites in one tab, 8 s each (weather, cnn, wikipedia, dailymail, speedtest) | 2,119 MB, 61 processes | 3,931 MB (186%) | **1,304 MB, 15 processes (62%)** |
| Idle (about:blank) | ~230–280 MB | ~250 MB | ~250 MB |

## What this says
1. **Ads and trackers dominate memory on real sites.** Blocking them takes one heavy page to ~20% of Chrome on its own, mostly by never creating ~50 ad-iframe renderer processes.
2. **Sustained browsing retains memory** (62% after 5 sites). Likely causes, all to measure: renderer reuse and caches, V8 heap growth, and leftovers from previous pages. Chrome reclaims more between navigations.
3. **Plain Morph is worse than Chrome** because of the iframe-stall bug (frames never finish, so their processes stay alive). Fixing that bug is a memory fix too.
4. **The idle floor equals Chrome's:** nothing is trimmed yet.

## Levers to try next (each is its own Lab measurement, before any of it ships)
- Fix the iframe-stall bug.
- Purge on navigation: memory-pressure signals and `HeapProfiler.collectGarbage` / `Memory.simulatePressureNotification` after a page change. Cap the HTTP/code cache sizes.
- Fewer processes: renderer process limit, no spare renderer, GPU-process trade-offs off-screen.
- Turn off unused Chrome services: translate, optimization guide, safe-browsing pings, component updater, media router, background networking, field trials.
- V8 flags: Lite mode / smaller heaps for background pages, `--js-flags` tuning (with a speed trade-off to measure).
- Background-tab freezing and discarding once tabs exist (Chrome's Memory Saver, but more aggressive).
- Block more than EasyList: EasyPrivacy+, annoyance lists, and third-party iframes by default.

**Verdict:** the pillar is achievable for single heavy pages now; multi-page needs the levers above. The benchmark should go into CI as a tracked metric (alert on regressions).
