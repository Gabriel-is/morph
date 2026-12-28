# Where features live

Shell files are in `crates/shell/src`, bridge files in `crates/bridge/src`, bundle files in `crates/bundle/src`. Tests are numbers in `tests/e2e`; notes are in `docs/design`.

| Feature | Files | Tests | Note |
|---|---|---|---|
| Command-line switches | shell `config.rs` | 01 | |
| Windows, tabs, popups | shell `app.rs`, `surface.rs`, `tabs.rs` | 31, 33, 36, 39 | `daily-driver.md` |
| Bringing back last time's tabs | shell `session.rs` | 33 | `daily-driver.md` |
| Quitting, unsaved work | shell `quit.rs` | 06, 40 | |
| Profiles | shell `profile.rs` | 30 | `daily-driver.md` |
| Importing bookmarks and history | shell `import.rs` | 35 | `daily-driver.md` |
| Cookies, passwords and their Keychain key | shell `keychain.rs`, bundle `keychain.rs` | 31, 34 | `security.md` |
| Cookie lifetimes, forgetting a site, asking after sign-in | shell `cookies.rs` | 19-22 | `tracking.md` |
| Tracking parts of links | shell `linkparams.rs` | 23 | `tracking.md` |
| Blocking ads and trackers | shell `adblock.rs`, `tracker-floor.txt`, bundle `filters.rs`, `websockets.rs` | 08, 24, 25 | `adblock.md` |
| Ad lists that update themselves | shell `lists.rs` | 44 | `adblock.md` |
| Hiding empty ad boxes and leftover ads | shell `hide.rs`, `hide.js` | 41, 45 | `adblock.md` |
| Links to other apps (mail, Zoom) | shell `applinks.rs` | 38 | |
| Page remixes (lenses) | `crates/lens`, shell `lenses.rs`, `marks.rs`, bridge `lens.rs` | 26, 28, 29 | `lenses.md` |
| Themes (sweater mode) | `crates/lens/src/sweater` | 37 | `themes.md` |
| Asking before a program takes control | shell `approval.rs` | 15 | `security.md` |
| Private socket, discovery file, loopback | shell `cdp_socket.rs`, `runtime.rs`, `loopback.rs` | 09, 12, 14 | `security.md` |
| Finding a running Morph | bridge `instances.rs` | 13 | `security.md` |
| Agent tools: snapshot, click, type, screenshot | bridge `tools.rs`, `snapshot.rs`, `actions.rs`, `diff.rs`, `hidden.rs`, `screenshot.rs` | 02-05, 16-18, 27 | `security.md` |
| New-tab page | bundle `newtab.rs`, `newtab.html` | 43 | |
| Built-in pages say Morph | bundle `names.rs`, `pak.rs` | 42 | |
| What macOS is told, permission reasons | bundle `app.rs` | 32 | `daily-driver.md` |
| Hidden windows in tests | shell `platform/mac.rs`, `tests/lib/harness.js` | 46 | |
| iPhone app | `ios/App`, `crates/phone`, bundle `ios.rs` | `ios/Tests` | `iphone.md` |
| Risky parts of Chromium switched off | shell `app.rs` (`RISKY_FEATURES`) | 47 | `security.md` |
| Sync: merging changes made apart (nothing uses it yet) | `crates/sync` | in the crate | `sync.md` |
