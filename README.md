# Morph

An agent-native browser: a Rust shell embedding Chromium through
[CEF](https://bitbucket.org/chromiumembedded/cef) (via [cef-rs](https://github.com/tauri-apps/cef-rs)).
The agent sees everything (network via CDP, the DOM, history) and reshapes the UI live.

License: AGPL-3.0-only.

## Layout

| Path | What |
|---|---|
| `crates/shell` | `morph` (browser process) + `morph_helper` (Chromium sub-processes) |
| `crates/shell/src/platform` | Per-OS setup (macOS `NSApplication`, others no-op) |
| `crates/bridge` | `morph-mcp`: MCP server (stdio) that drives Morph over CDP |
| `crates/bundle` | `cargo run -p morph-bundle` → `target/bundle/morph.app` |
| `tests/` | Node + `playwright-core` end-to-end tests against local fixtures |

## Build and run

Requires Rust, CMake, Ninja (`brew install ninja`), Node 22+.

```sh
cargo run -p morph-bundle                      # builds and bundles (first run downloads CEF to ./.cef)
target/bundle/morph.app/Contents/MacOS/morph --url=https://example.com --cdp-port=9222
```

Switches: `--url`, `--cdp-port` (default 9222), `--headed` (native window; default is off-screen),
`--profile-dir` (default: fresh temp dir, removed on exit), `--adblock-lists=<dir>` (ad and tracker
blocking with every `*.txt` Adblock Plus list in the folder; `./scripts/fetch-filters.sh` downloads
EasyList + EasyPrivacy to `.cef/lists`). See `docs/design/` for design notes.

Off-screen is the default so it runs headless in CI and on the Mini without a Dock icon.

## Agent bridge (MCP)

```sh
cargo build -p morph-bridge
target/debug/morph-mcp --cdp http://127.0.0.1:9222     # or MORPH_CDP=...
```

Register it with an MCP client as a stdio server, e.g.
`claude mcp add morph -- /path/to/morph/target/debug/morph-mcp --cdp http://127.0.0.1:9222`.

Tools: `get_url`, `navigate`, `click(ref)`, `type(ref, text)`, `select_option(ref, option)`, `snapshot`. Actions return a one-line digest plus only what changed since your last snapshot (`observe: diff|full|none`), and `snapshot {diff: true}` polls for async changes (compact a11y tree with `ref=eN` per actionable element; see [docs/metrics.md](docs/metrics.md)).

## Test

```sh
./scripts/test.sh
```

## Disk

CEF lives in `./.cef` (~500 MB) and the build in `./target` (~2 GB). Both are gitignored and
rebuildable. Delete them to reclaim space.
