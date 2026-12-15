# LAB FINDING: CDP over a private Unix socket, no TCP port (2026-12-15)

**Question** (bite 1 of docs/design/security.md, decision S2): can Morph serve CDP without opening any network port, using CEF's in-process DevTools API?

**Tried** (branch `lab/cdp-socket`, never merged): `crates/shell/src/cdp_socket.rs`.
- `--cdp-port=0` disables Chromium's TCP debugging server.
- `--cdp-socket=<path>` makes the shell register a `DevToolsMessageObserver` on the first browser and listen on a Unix socket (folder 0700, socket 0600).
- Each newline-delimited JSON line is posted to the UI thread and passed to `BrowserHost::send_dev_tools_message`. Every reply and event comes back raw through the observer.

## Results (Mac Mini, CEF 158)
| Check | Result |
|---|---|
| TCP listeners for the process | **0** |
| Socket folder / file permissions | **700 / 600** |
| `Runtime.evaluate` | ✅ (1+1 = 2) |
| Events | ✅ frameStartedNavigating, frameStartedLoading, frameNavigated, domContentEventFired, **loadEventFired**, frameStoppedLoading |
| `Page.navigate`, then read the title | ✅ |
| `Accessibility.getFullAXTree` (what snapshots use) | ✅ (button, heading, … present) |
| `Target.getTargets`, `Browser.getVersion` | ✅ (the browser-level domains are available) |
| `Target.attachToTarget` | domain present (the test used a fake id) |

## Verdict: ADOPT
The no-port design is feasible with CEF's own API. Next bites, per docs/design/security.md:
1. Make the socket the bridge's default transport: `morph-mcp --socket <path>`, flattened sessions through `Target.attachToTarget` over the socket (to verify).
2. A per-launch token and an owner check, plus the "Allow?" prompt for visible windows (S1).
3. Remove the TCP default (S2); `--cdp-loopback` stays for Playwright tests.

## Notes
- The startup log still says "CDP on 127.0.0.1:0" when TCP is off. Fix it in the real bite.
- One client at a time in the spike. The real version needs per-client message ids, or one connection per client with id remapping.
- The observer must stay registered for the browser's lifetime (the spike leaks the registration on purpose).
