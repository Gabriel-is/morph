# Architecture

- **`crates/shell`**: `morph`, the browser process, and `morph_helper`, Chromium's sub-processes. Chromium comes through CEF, pinned in the root `Cargo.toml` and downloaded to `.cef`. `app.rs` holds CEF's handlers, the way into almost every feature. `platform/` is what differs per system.
- **`crates/bridge`**: `morph-mcp`, an MCP server that drives a running Morph.
- **`crates/bundle`**: puts `morph.app` together from CEF's files and Morph's, changes Chromium's texts, compiles the ad lists, signs.
- **`crates/lens`**: what a page remix may do. The shell, the bridge and the iPhone app share it.
- **`crates/phone`** and **`ios/`**: the iPhone app. Swift on the system's WebKit, with Rust for what it shares with the Mac.
- **`crates/sync`**: merges changes made on two devices. Nothing uses it yet.
- **`tests/`**: Node, against the bundled app and local pages.

How an agent reaches a page: agent → MCP (stdio) → `morph-mcp` → Chromium's DevTools protocol over a private unix socket (`cdp_socket.rs`) → page. Each launch writes a discovery file with the socket's path and a token. There is no debugging port.

A visible Morph asks before a program may control it. `morph-mcp --launch` isn't asked for the Morph it started.

Why it's built this way: `docs/design/security.md` and the other notes in `docs/design/`. How work is done: `docs/METHOD.md`.
