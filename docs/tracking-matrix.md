# Tracking matrix

What Morph does about each way a site can re-identify a browser (design: [tracking.md](design/tracking.md)). Every row is backed by the tests named in its last column (`tests/e2e/`). **Stock** is CEF 158 as Morph ships it today, before any Morph tracking protection.

Last updated by tracking bite T3, 2026-12-20. Status: A1, A3 and A5 protections shipped; this is not yet a "no tracking" claim.

| # | Technique | Stock CEF 158 | Morph | Test |
|---|---|---|---|---|
| A1 | Long-lived first-party ID cookie (the login.gov case) | **Trackable for 400 days.** A 20-year cookie, set by header or by script, is capped at 400 days. | **Capped at 7 days** on sites you haven't kept (`--cookie-cap-days`, `--keep-sites`). Header and script cookies alike; value, path, HttpOnly and host-only are kept. A new cookie can carry its full expiry for up to one 2 s sweep. **Signing in asks; only you keep a site** (T1b, decision 5): after a password form you submitted to the page's own site, Morph asks "Keep me signed in on <site>?" in the window. Only "Keep me signed in" keeps the site's registrable domain, saved in the profile. The site's "remember me" box doesn't count. Script-made submits aren't asked about, and a page can't answer the question. Off-screen runs have no window, so they never keep a site this way. Limits: sign-ins done by `fetch` (many single-page apps) aren't seen yet, so keep those with `--keep-sites`. To un-keep a learned site, remove it from `morph-kept-sites.json` in the profile; `forget_site` doesn't un-keep it yet. | `A1 baseline`, `20-cookie-cap`, `22-signin-asks` |
| A3 | Respawn: a cleared cookie restored from localStorage | **Trackable.** The same ID comes back after "clear cookies". | **`forget_site`** (MCP tool) erases cookies for the host and its subdomains plus every kind of site storage at once, so no copy is left to respawn the ID. It's on request only for now; clearing sites you haven't kept automatically when their cap runs out is a later bite. The HTTP cache isn't cleared per site (A4). | `A3 positive control`, `21-forget-site` |
| A3 | Third-party storage across sites | **Protected.** It's partitioned by top-level site. | Same | `A3 baseline` |
| A5 | Link decoration: per-click IDs in URLs (`gclid`, `fbclid`, `msclkid`, `mc_eid`, `_hsenc`, `utm_*`, …) | **Trackable.** IDs arrive with the page. | **Stripped** from every page and frame navigation before the request leaves (about 45 names, from Brave's and Firefox's lists, plus `utm_*`). Other parameters and the fragment are kept. Server redirects to a decorated URL are cleaned too. Subresource requests (`fetch`, images) aren't changed. | `23-link-params` |
| B1 | Canvas fingerprint | **Trackable.** It's identical on every read and on every site. | Planned T5: per-site, per-session farbling | `B1 positive control` |
| B8 | WebRTC local IP | **Protected.** Host candidates are mDNS `.local` names. | Same; a VPN-mode option is planned in T6 | `B8 baseline` |
| A2 | Third-party cookies | Not tested yet: needs HTTPS fixtures (`SameSite=None; Secure`) | Planned T1 | — |
| A4–A7, B2–B7, B9–B10, C | See the design | Not tested yet | T2–T8 | — |

Not covered by any browser setting: your IP address (use a VPN or Tor), and sites you sign in to.
