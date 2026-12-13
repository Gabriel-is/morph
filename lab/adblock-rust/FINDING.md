# LAB FINDING: adblock-rust inside the shell (2026-12-13)

**Question:** can Morph block ads natively, Grab-style (EasyList + EasyPrivacy), fast enough to be foundational? And how does Morph's page load compare with Chrome's?

**What was tried** (branch `lab/adblock-rust`, never merged):
- `crates/shell/src/adblock.rs`: Brave's `adblock` crate (MPL-2.0, AGPL-compatible; `single-thread` feature off so the engine can be shared with the IO thread) checks every request in CEF's `on_before_resource_load` and cancels matches. Enabled with `--adblock=<dir of .txt lists>`; the lists are in `.cef/lists`, not committed.
- `tests/bench/loadcmp.js`: cold loads, fresh profiles, median of 3, Chrome 158.0.8127.109 vs Morph (CEF 158.0.8127.108).
- `tests/bench/abdiag.js`: requests and third-party hosts with and without blocking, 8 s after load.

## Results
**The engine** loads EasyList + EasyPrivacy (141k lines) in ~430 ms and sees every request (149/149 on CNN).

**Request cascades collapse** when the ad loaders are blocked:

| Site, 8 s after load | No blocking | adblock-rust |
|---|---|---|
| weather.com | 5,011 requests, 537 third-party hosts | 177 requests, 34 hosts |
| speedtest.net | 3,904 / 389 | 39 / 10 |
| dailymail.co.uk | 840 / 208 | 188 / 16 |

**weather.com load event** (median of 3):

| | Load | Requests | Transferred | JS heap |
|---|---|---|---|---|
| Chrome 158 | 3,348 ms | 386 | 1,988 KB | 191 MB |
| Morph | **80,235 ms ⚠️** | 471 | 2,072 KB | 179 MB |
| Morph + adblock | **1,352 ms** | 149 | 1,213 KB | **33 MB** |

**cnn.com:** CNN serves almost no third-party ads to a fresh profile, so it's not a useful ad benchmark. Morph alone matches Chrome (1,068 vs 1,214 ms).

## Side findings
1. **Naive blocking via CDP is wrong.** `Network.setBlockedURLs` with 186k wildcard patterns built from Grab's domain list made CNN *slower* (3.8 s). The patterns matched first-party `cnn.io` hosts and triggered thousands of retries. Blocking has to be an indexed engine inside the shell.
2. **Bug: cross-origin ad iframes stall in Morph** (load event ~80 s vs 3.3 s in Chrome). Ruled out: site isolation, process limit, off-screen rendering (headed is also slow), throttling flags. Filed as a Ship bug. Ad blocking hides it but doesn't fix it.

## Verdict: ADOPT (per D9, it's a port of Grab)
Ship it as a proper port through a short design note:
- network blocking (this approach)
- Grab's own rules (`grab.json`)
- cosmetic hiding (Grab's `cosmetic.css`, or adblock-rust's cosmetic resources)
- list download and refresh
- a per-site off switch
- deterministic tests with a committed test list, so CI doesn't depend on live sites
