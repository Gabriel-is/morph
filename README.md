# Morph

A browser you and your AI agents share. It runs Chromium, blocks ads and trackers from the first
launch, and lets you change how any site looks and keep it that way.

![A made-up page before and after Morph's knitted theme](docs/img/knitted.jpg)
*A made-up page as it was, and knitted. The knitted look is an experiment, off unless you start Morph with `--themes`.*

**Status: early.** It works on a Mac and changes every day. There are no downloads yet, so you build it
yourself. Expect rough edges, and don't make it your only browser. **Right now (December 2026) its Chromium
is missing Chrome's latest security fixes,** so don't use it for sites that matter to you
([details](docs/design/security.md#behind-chromes-fixes)).

## What it does

- **Remix any site.** Hide, move, restyle or reword parts of a page, with an agent's help. A remix can't
  run scripts, load anything from the network or read a password, and only your click keeps one for next time.
- **Lets agents in, on your terms.** Agents drive real pages through an MCP server. Morph has no open
  debugging port. A program that wants in needs a token, and a window you can see asks you first.
- **Treats pages as untrusted.** Text a page sends to an agent is fenced off and marked, and text hidden
  from you is left out.
- **Blocks ads and known trackers,** with EasyList and EasyPrivacy. A site's cookies last a week at most,
  unless you choose to keep that site. The tested [tracking matrix](docs/tracking-matrix.md) lists what's
  covered and what isn't yet, such as fingerprinting.
- **Works as a browser.** Tabs that come back, downloads, saved passwords locked with your Mac's Keychain,
  and bookmarks and history brought over from Chrome.

| Platform | State |
|---|---|
| Mac | Works. Built on Apple silicon; Intel is untested |
| iPhone | In progress, on Apple's WebKit: tabs, blocking, remixes. No agents ([design](docs/design/iphone.md)) |
| Windows | Designed, not built; see [design](docs/design/windows.md) |
| Linux | Later. Some of it compiles; nobody tests it |

## Build it

You need a Mac with Xcode's command line tools, [Rust](https://rustup.rs), CMake, Ninja and Node 22 or
newer, and 5 GB of free disk space. The first build downloads Chromium (through
[CEF](https://bitbucket.org/chromiumembedded/cef) and [cef-rs](https://github.com/tauri-apps/cef-rs)).

```sh
brew install cmake ninja node
git clone https://github.com/Gabriel-is/morph.git
cd morph
./scripts/fetch-filters.sh      # the ad and tracker lists
cargo run -p morph-bundle       # makes target/bundle/morph.app
```

Try it without leaving anything behind:

```sh
target/bundle/morph.app/Contents/MacOS/morph --headed --temp-profile --url=https://example.com
```

Or put it in `~/Applications`:

```sh
./scripts/install.sh
```

[Using Morph](docs/using.md) covers profiles, bringing your things over, and every switch.

## Let an agent use it

```sh
cargo build -p morph-bridge
claude mcp add morph -- "$PWD/target/debug/morph-mcp" --launch
```

`--launch` gives the agent a Morph of its own, with a temporary profile. Without it, the agent connects
to the Morph you have open, and Morph asks you first. Any MCP client works; this example is for Claude
Code. The tools are listed in [Using Morph](docs/using.md#agent-bridge-mcp).

## Find your way around

| Path | What |
|---|---|
| `crates/shell` | the browser |
| `crates/bridge` | `morph-mcp`, the server agents talk to |
| `crates/lens` | remixes and themes |
| `crates/bundle` | makes `morph.app` |
| `crates/phone`, `ios/` | the iPhone app |
| `tests/` | end-to-end tests, against pages served locally |
| `docs/design/` | why things are the way they are |

[CONTRIBUTING.md](CONTRIBUTING.md) has how to test and send a change. For anything about security, read
[SECURITY.md](SECURITY.md) first.

## License

[AGPL-3.0-only](LICENSE). If you share Morph, or run a changed one as a service for others, offer them its source.
The filter lists are downloaded when you build, not kept here; they're EasyList's, under GPLv3 or
CC BY-SA 3.0.
