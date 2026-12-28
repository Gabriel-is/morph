# Run Morph

Needs Rust, CMake, Ninja and Node 22 or newer. From the root:

```sh
./scripts/fetch-filters.sh       # the ad and tracker lists; without them, only a few trackers are blocked
cargo run -q -p morph-bundle     # build target/bundle/morph.app; the first time downloads Chromium to .cef
cargo build -q -p morph-bridge   # build target/debug/morph-mcp
```

Start it on a throwaway profile, never a person's own:

```sh
target/bundle/morph.app/Contents/MacOS/morph --temp-profile --url=https://example.com           # no window
target/bundle/morph.app/Contents/MacOS/morph --temp-profile --headed --url=https://example.com  # a window
```

With no window it exits by itself after 10 minutes without a client.

- **From an agent:** `target/debug/morph-mcp --launch -- --url=https://example.com` starts a private Morph that ends with the bridge.
- **From Playwright:** add `--cdp-loopback`; see "Agent bridge" in `docs/using.md`.
- **iPhone:** `ios/build.sh sim` prepares the Xcode project (needs `xcodegen`).
- **Install for a person:** `./scripts/install.sh` replaces `~/Applications/Morph.app`. Only when they ask.

Most switches are in `crates/shell/src/config.rs`; a few are read in `main.rs` and `app.rs` beside it.
