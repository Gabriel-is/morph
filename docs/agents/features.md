# Where features live

Shell files are in `crates/shell/src`, bridge files in `crates/bridge/src`, bundle files in `crates/bundle/src`. Tests are numbers in `tests/e2e`, with a word where two files share a number; notes are in `docs/design`.

| Feature | Files | Tests | Note |
|---|---|---|---|
| Command-line switches | shell `config.rs` | 01 | |
| Windows, tabs, popups | shell `app.rs`, `surface.rs`, `tabs.rs` | 31-popups, 33-offscreen-tabs, 36-windows, 39 | `daily-driver.md` |
| Bringing back last time's tabs | shell `session.rs` | 33-session | `daily-driver.md` |
| Quitting, unsaved work | shell `quit.rs` | 06, 40 | |
| Not outliving its controller, exits that hang, crashed runs | shell `main.rs`, `runtime.rs` | 10, 11 | `security.md` |
| Chromium's sandbox | shell `main.rs`, `bin/morph_helper.rs` | 30-sandbox | `security.md` |
| Morph contacting nobody by itself | shell `app.rs` | 32-calls-home | `tracking.md` |
| Crashed pages, dialogs, other page trouble | bridge `cdp.rs`, `browser.rs`, shell `app.rs`, `cdp_socket.rs` | 34-page-trouble | |
| Nothing left behind on disk | shell `app.rs`, `tests/lib/harness.js` | 35-no-leftovers, 36-no-app-copies | `daily-driver.md` |
| Profiles | shell `profile.rs` | 30-kept-profile | `daily-driver.md` |
| Importing bookmarks and history | shell `import.rs` | 35-import | `daily-driver.md` |
| Cookies, passwords and their Keychain key | shell `keychain.rs`, bundle `keychain.rs` | 31-keychain (with `MORPH_TEST_KEYCHAIN=1`, or part is skipped), 34-downloads-passwords | `security.md` |
| Cookie lifetimes, asking after sign-in | shell `cookies.rs` | 19, 20, 22 | `tracking.md` |
| Forgetting a site | bridge `browser.rs` (`forget_site`), `tools.rs` | 21 | `tracking.md` |
| Tracking parts of links | shell `linkparams.rs` | 23 | `tracking.md` |
| Blocking ads and trackers | shell `adblock.rs`, `tracker-floor.txt`, bundle `filters.rs`, `websockets.rs` | 08, 24, 25 | `adblock.md` |
| Ad lists that update themselves | shell `lists.rs` | 44 | `adblock.md` |
| Hiding empty ad boxes and leftover ads | shell `hide.rs`, `hide.js` | 41, 45 | `adblock.md` |
| Links to other apps (mail, Zoom) | shell `applinks.rs` | 38 | |
| Page remixes (lenses) | `crates/lens`, shell `lenses.rs`, `marks.rs`, bridge `lens.rs` | 26, 28, 29 | `lenses.md` |
| Themes (sweater mode) | `crates/lens/src/sweater` | 37, 43-theme-readable | `themes.md` |
| Asking before a program takes control | shell `approval.rs` | 15 | `security.md` |
| Private socket, discovery file, loopback | shell `cdp_socket.rs`, `runtime.rs`, `loopback.rs` | 09, 12, 14 | `security.md` |
| Finding a running Morph | bridge `instances.rs` | 13 | `security.md` |
| Agent tools: snapshot, click, type, screenshot | bridge `tools.rs`, `snapshot.rs`, `actions.rs`, `diff.rs`, `hidden.rs`, `screenshot.rs` | 02-05, 07, 16-18, 27 | `security.md` |
| New-tab page | bundle `newtab.rs`, `newtab.html` | 43-new-tab-page | |
| Built-in pages say Morph | bundle `names.rs`, `pak.rs` | 42 | |
| What macOS is told, permission reasons | bundle `app.rs` | 32-app-launch | `daily-driver.md` |
| Hidden windows in tests | shell `platform/mac.rs`, `tests/lib/harness.js` | 46 | |
| iPhone app | `ios/App`, `crates/phone`, bundle `ios.rs` | `ios/Tests` | `iphone.md` |
| Risky parts of Chromium switched off | shell `app.rs` (`RISKY_FEATURES`) | 47 | `security.md` |
| Sync: merging changes made apart (nothing uses it yet) | `crates/sync` | in the crate | `sync.md` |
| Windows (designed, nothing built) | shell `platform/other.rs`, bundle `main.rs` (its Windows arm) | — | `windows.md` |
