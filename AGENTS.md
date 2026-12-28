# Morph, for coding agents

Morph is a browser for people and their agents: a Rust shell around Chromium (CEF), an MCP bridge, and an iPhone app.

1. **Start here:** `scripts/guide` lists the topics. `scripts/guide <topic>` prints one, and `scripts/guide <word>` finds the files for a feature. No web search needed.
2. **After each small change**, run the fastest check for the part you touched, then its narrowest test:
   - Rust: `cargo check -q -p morph` (or `morph-bridge`, `morph-bundle`, `morph-lens`, `morph-phone`), then `cargo test -q -p <crate> <test name>`. "0 passed" isn't a pass: many files are only tested end to end, and `scripts/guide features` says where.
   - Tests in JS: `node --check <file>`, then `node --test tests/e2e/<file>`. After any change in `crates/`, JS included, rebuild first: `cargo run -q -p morph-bundle && cargo build -q -p morph-bridge`. Otherwise you test the old build.
3. **Before a pull request:** `./scripts/test.sh`, everything, about 10 minutes. One at a time, never two.
4. **Before you build:** read `scripts/guide traps`. Disk space, signing and Chromium all have some.

The guide is `docs/agents/`. When you change where something lives or how it's run, change it there too.
