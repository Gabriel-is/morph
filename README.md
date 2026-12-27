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
target/bundle/morph.app/Contents/MacOS/morph --url=https://example.com
```

Switches: `--url`, `--headed` (native window; default is off-screen), `--cdp-loopback` (see below),
`--profile-dir` (see below), `--adblock-lists=<dir>` (Morph blocks
ads and trackers with no flags; this uses the `*.txt` Adblock Plus lists in the folder instead of the
bundled EasyList + EasyPrivacy), `--themes` (Morph's own remixes, such as a page as if knitted; not
finished, see `docs/design/themes.md`). Run `./scripts/fetch-filters.sh` before bundling to include those lists. See `docs/design/` for design notes.

**Install it as an app:** `./scripts/install.sh` builds, signs and puts `Morph.app` in `~/Applications`.
Opened as an app (Finder, Dock, a link), Morph shows a window; run from a terminal it stays off-screen
unless you pass `--headed`. To make it your default browser, pick it in System Settings → Desktop & Dock →
Default web browser. Morph never changes that itself.

**Profiles.** A window you open keeps its profile in `~/Library/Application Support/Morph/Profile`, so
cookies on kept sites, history and bookmarks survive a restart. Opening Morph again adds a tab to the
window that's running. Off-screen runs, and windows a program starts (`morph-mcp --launch`), get a
temporary profile that's removed on exit; `--temp-profile` gives you one too. `--profile-dir=<dir>` picks
any folder, but only a window you open can use your own profile, and Morph refuses a folder that other
users can open.

Your tabs come back when you open Morph again, after a crash too (`--no-restore` starts without them, and leaves them for next time).
Private windows are never saved.

**Bringing bookmarks and history over.** Quit your old browser (Chrome or another Chromium one) and Morph,
then start Morph once with its profile folder, which it shows as "Profile Path" on `chrome://version`:

```sh
~/Applications/Morph.app/Contents/MacOS/morph --headed \
  --import-from="$HOME/Library/Application Support/Google/Chrome/Default"
```

Morph reads only the bookmarks and history there and changes nothing in that folder. Importing again adds
only what's new.

**Bringing passwords over.** Export them from your old browser as a CSV, open `chrome://password-manager/settings`
in Morph and choose "Select file". The CSV holds your passwords in plain text: tick the box that deletes
it when the import finishes.

A kept profile's cookies and saved passwords are encrypted with a key in your login Keychain
("MorphApp Safe Storage"), so macOS may ask you to allow Morph; choose "Always Allow". A build that isn't
signed with a certificate asks again after every rebuild. `--insecure-mock-keychain` uses a public key instead, for tests.
History and site storage are never encrypted by Chromium, whatever the key.

Every page runs in Chromium's sandbox, so a hostile one can't read your files. `--no-sandbox` turns that
off for debugging and prints a warning; never browse with it.

Off-screen is the default so it runs headless in CI and on the Mini without a Dock icon.

## Agent bridge (MCP)

```sh
cargo build -p morph-bridge
target/debug/morph-mcp                       # connect to the only running Morph (found via its discovery file)
target/debug/morph-mcp --instance <pid>      # pick one when several are running
target/debug/morph-mcp --launch -- --url=https://example.com   # start a private Morph that exits with the bridge
```

Register it with an MCP client as a stdio server, e.g.
`claude mcp add morph -- /path/to/morph/target/debug/morph-mcp --launch`.

Morph talks CDP over a private unix socket (owner-only, per-launch token in
`~/Library/Application Support/Morph/run/<pid>.json`); the bridge verifies the
socket is really served by that Morph. See docs/design/security.md.

There is no Chromium debugging port (`--cdp-port` was removed: it had no
authentication). For Playwright and other CDP tools, start Morph with
`--cdp-loopback`: the discovery file then has a `"loopback"` URL on 127.0.0.1,
which needs the token as a header:

```js
const { loopback, token } = JSON.parse(readFileSync(discoveryFile, 'utf8'));
const browser = await chromium.connectOverCDP(loopback, { headers: { Authorization: `Bearer ${token}` } });
```

Several clients can be connected at once (the bridge, Playwright, scripts);
Morph keeps their message ids and page sessions apart.

A visible (`--headed`) Morph asks first: "<program> wants to control Morph.
Allow?" "Allow" is remembered in `~/Library/Application Support/Morph/allowed-clients.json`;
"Don't Allow" (or no answer within 60 s) lasts until Morph quits. Off-screen
instances and the program that launched Morph (`morph-mcp --launch`) are never
asked. `--approve-clients=ask` turns the prompt on for off-screen runs too.

Tools: `get_url`, `navigate`, `click(ref)`, `type(ref, text)`, `select_option(ref, option)`, `snapshot`, and `apply_lens` / `remove_lens`, which restyle and rearrange the page you're looking at and put it back (`docs/design/lenses.md`), `keep_lens`, which asks you in Morph's window whether to show the site that way on every visit, `list_lenses` / `forget_lens` for the ones you keep, and `screenshot`, with secrets left out. Actions return a one-line digest plus only what changed since your last snapshot (`observe: diff|full|none`), and `snapshot {diff: true}` polls for async changes.

## Test

```sh
./scripts/test.sh
```

Tests never show a window or take the focus: windows they open are invisible and let clicks through.
`MORPH_TEST_SHOW=1` shows them, to watch one.

Before a merge, a Mac of ours runs the same tests on the pushed commit and reports to GitHub:

```sh
./scripts/ci-mini.sh
```

The pull request's `e2e` check waits for that result, for up to 80 minutes. The script takes only
commits on this repo's own branches (never a fork's), builds in a temporary folder and deletes it.
A pull request brings its own copy of `ci.yml`, so look closely at any that changes `.github/`.
After a merge, GitHub's own Mac runs everything again on a clean machine; nothing waits for it.

## Disk

CEF lives in `./.cef` (~500 MB) and the build in `./target` (~2 GB). Both are gitignored and
rebuildable. Delete them to reclaim space.
