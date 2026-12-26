# Design: Morph as a daily driver

Status: **building** (2026-12-24). This is also the roadmap for the milestone.

## Scope and success
A person can open Morph from the Dock, stay signed in where they chose to, find yesterday's tabs, and bring their bookmarks, history and passwords along. Agents and tests keep what they have: off-screen, temporary profiles, no prompts.

- **Success:** quit and reopen, and kept sites, bookmarks, history and tabs are still there; nothing secret in the profile can be read with a public key; every importer works on made-up fixture profiles.
- **Never weakened:** the 7-day cookie cap (imported cookies obey it too), tracker blocking, "only an explicit keep keeps a site" (`tracking.md`).
- **Out of scope:** sync, Morph's own password manager, release signing and auto-update, changing anyone's default browser for them.

## Decisions

### 1. Which launches keep a profile
| Option | Notes |
|---|---|
| (a) Every launch keeps one | Agents and tests would share and pollute the person's profile. |
| (b) **Headed launches keep one; off-screen launches stay temporary** | A window means a person. `--profile-dir` still wins in both cases. |
| (c) A new `--keep-profile` flag | Safe, but the normal launch would lose everything by default. |

**Choice: (b).** The profile is `~/Library/Application Support/Morph/Profile`, 0700, refused if it belongs to someone else or others can read it. `--temp-profile` gives a headed window a throwaway one. A window started by a program holding a lifeline (`morph-mcp --launch -- --headed`) stays temporary too: that program is never asked for approval, so it must not get the person's signed-in profile just by asking for a window. For the same reason Morph refuses to open that profile off-screen or for a lifeline holder, even when `--profile-dir` names it.

### 2. What opening the app does
Today a double-click starts Morph off-screen, with no window at all.

| Option | Notes |
|---|---|
| (a) Make headed the default everywhere | Breaks every script and agent that relies on off-screen. |
| (b) **An app launch (Finder, Dock, `open`, a clicked link) is headed; running the binary is not** | macOS sets the bundle's `LSEnvironment` only for app launches, so the bundle can mark them. Morph clears the mark at startup, so nothing it starts inherits it. |

**Choice: (b).** A second launch on the same profile hands its URL to the running Morph instead of failing, and leaves the profile alone. Links from macOS open only if they're `http` or `https`; files only if the person picked them. `scripts/install.sh` builds a signed copy in `~/Applications`.

**No copy of the app per launch (2026-12-24).** At every launch on macOS, Chromium copies the whole app to a per-user folder (`X/ai.my2b.morph.code_sign_clone`), so that a running app keeps a valid signature when an update replaces it. It deletes the copy at an orderly quit and never sweeps (its source says macOS clears that folder at a restart), so each kill or crash left one: 444 on one Mac. A copy shares its disk blocks with the app until the app is rebuilt or removed; after that it holds about 390 MB of its own.

| Option | Notes |
|---|---|
| (a) Make the clean-up work | It does already, at an orderly quit. A killed process can't run it. |
| (b) Sweep unused copies at launch | Keeps the protection, but the last crash's copy stays until the next launch, and Morph has to tell which copies are in use. |
| (c) **Turn it off** (`MacAppCodeSignClone`) | Nothing to clean up, ever. |

**Choice: (c).** Measured with a running Morph: swapping the app changes nothing, but once the old app is deleted macOS no longer accepts the process's signature (`codesign -v +<pid>`), and the Keychain could then refuse it or ask again. Camera and microphone permission may be affected too; neither was tested. Pages and quitting still worked. `install.sh` checks for a running Morph before building and again right before the swap. Two cases remain: a person deleting the app by hand, and `morph-bundle` rebuilding a developer's copy in place. **If Morph ever updates itself, turn this back on together with (b).**

### 3. The Keychain key
The approved design (`security.md`, section 5) wants a Morph-owned item, never shared with a Chromium install. CEF 158 hard-codes the name `Chromium Safe Storage` and has no setting for it.

| Option | Notes |
|---|---|
| (a) Accept the shared name | Simple, but any Chromium install would share Morph's key, against the approved design. |
| (b) Patch Chromium | Means building CEF ourselves. |
| (c) **The bundler renames it in Morph's copy of the framework, before signing** | The name appears exactly once. The replacement, `MorphApp Safe Storage`, has the same length (21), and the build fails if the count is ever not one. |

**Choice: (c).** The mock key remains only for temporary profiles and behind `--insecure-mock-keychain`, which warns on every launch.
- **Tests:** the harness always passes the mock flag.
- **Off-screen with `--profile-dir`** also uses the real key, so an agent can meet a Keychain prompt there. That's the price of keeping secrets; without `--profile-dir` there is none.
- **Moving from D1 to D2:** cookies saved under the mock key can't be read with the new one. They're dropped, once, with a log line. D1 and D2 ship in one PR, so there is never a kept profile on the public key by default.
- **A profile remembers which key it uses** (`morph-key`). One with a real key is never opened with the mock flag, which would drop its cookies.
- **"Deny"** stops Morph before Chromium starts, so nothing in the profile is lost. It says why, in a window if there is one.

Bundles are signed with the "Apple Development" certificate when there is one, so "Always Allow" survives rebuilds.

### 4. Session restore
| Option | Notes |
|---|---|
| (a) **Chromium's own session files** | Checked 2026-12-24: a headed Morph already writes them (`Sessions/`). Chrome's startup code, which reads them back, doesn't run under CEF. Its "reopen closed tab" command does (tried), but it brings tabs back out of order, reopens ones closed on purpose, and has nothing after a crash. |
| (b) **Morph saves the open tabs' URLs and reopens them** | Small and testable. Loses back/forward history. |

**Choice: (b).** Only `http` and `https` pages are saved, never private windows, in a 0600 file inside the profile. If Morph dies while bringing tabs back, the next launch asks before trying again, so one bad page can't lock the person out. `--no-restore` leaves the tabs alone, saved for next time. The list always includes tabs that are still loading, so a slow page or a crash can't drop one. Several windows come back as one.

### 5. Import
| Option | Notes |
|---|---|
| (a) **Read files the person points Morph at, before the browser starts** | The profile isn't in use yet, so nothing races Chromium. |
| (b) Drive Chromium's import UI | Its importer list has no "from Chrome" entry. |

**Choice: (a)** for bookmarks and history. For passwords, use Chromium's own CSV import: its password manager page loads in Morph and offers it (tested in Morph with made-up data, 2026-12-24). It encrypts with the profile's key, and Morph never handles the plain text. When it finishes, the page itself offers a box that deletes the CSV, so Morph needs no reminder of its own.

### 6. Cookies and direct passwords (design only)
**Direct password import: don't build it.** The CSV route works (D8) and Morph never sees the passwords. Going direct would need Chrome's key and Morph writing into Chromium's password store, to save the person one export.

**Cookies** would keep people signed in across the move. They need Chrome's `Chrome Safe Storage` Keychain key, so macOS asks the person first. Not built until Gabe says so. The design:
- **Import only kept sites.** The person ticks sites; each tick is a "keep". Anything else would arrive with up to 400 days of life and be cut to 7 by the sweep anyway.
- **Reading:** the browser is closed (as for D6), its `Cookies` file is copied 0600 into the profile and deleted afterwards. Values are AES-128-CBC with a key derived from the Keychain password. Chromium 158 marks them `v10` (salt `saltysalt`) in its default folder, `v11` (salt `pepper`) in a custom one; the importer handles both and stops on any other mark.
- **Newer values start with a hash of their domain.** The importer checks it and skips mismatches, so a value can't be moved to another site.
- **Writing goes through CEF's cookie manager**, not into the database: Chromium validates each cookie and encrypts it with Morph's own key.
- **The cap applies before the first page loads:** each cookie is set with its expiry already capped unless its site was ticked, and no tab opens until all are set. The sweep stays as the second line.
- **The key** is held in memory for the import, then overwritten; it is never written, logged or passed to another process.
- **Some sites will still sign you out**, because they tie the session to the old browser or device. The result says how many sites came over, not that you're signed in.
- **Only a person can start it:** refused off-screen and for a window a program launched, like the kept profile itself.
- **Tests** use a made-up `Cookies` file encrypted with a made-up key in a throwaway Keychain, never Chrome's own item.

## Bites (each ≤ half a day, one PR, its own test)
1. **D1** (one PR with D2) Kept profile for headed launches, private folder checks, second launch hands over.
2. **D2** Real Keychain key for kept profiles; stable signing.
3. **D3** App launches are headed; links and HTML files can be opened with Morph (registered, never set as default).
4. **D4** Session restore.
5. **D5** Downloads: confirm what Chromium's window gives, fix what it doesn't.
6. **D6** Import bookmarks.
7. **D7** Import history.
8. **D8** Passwords from a CSV.
9. **D9** (needs Gabe) Cookies of kept sites.

D2 comes before anything that imports secrets.

## Test plan
- **D1:** a cookie on a kept site survives quit and relaunch in the default profile; off-screen runs still use and remove a temporary one; a folder others can read is refused; a window started by a program is temporary; a second launch opens its page in the running window.
- **D2:** with a throwaway Keychain under a temporary `HOME`, the item has Morph's name and a saved cookie does not decrypt with the public mock key; with the mock flag it does (positive control). `scripts/test.sh` turns it on (`MORPH_TEST_KEYCHAIN=1`). It first checks that the default Keychain is the throwaway one. The real login Keychain is never touched.
- **D2, denied prompt:** Morph stops, says why, and the cookies are still there afterwards.
- **D3:** the bundle's `Info.plist` declares the schemes; a launch with the app marker is headed; one without it, even started from Morph, is not.
- **D4:** two tabs come back after a quit; after a kill too.
- **D5:** a download lands in Downloads under a throwaway home, carries macOS's quarantine mark, and is recorded.
- **D8:** a made-up CSV comes in through Chromium's page, the passwords are encrypted in the profile, and its box deletes the CSV. macOS owns the file panel, so a test hook (`--test-only-pick-file`) answers it.
- **D6, D7:** generated fixture profiles only: nested folders, duplicates, odd characters, a browser that's still open, a damaged file. Importing twice adds nothing. Chromium 158 also keeps an encrypted copy of the bookmarks, but reads the plain file; the test imports into a profile that has both, so it fails if that changes.

## Red team
- **A kept profile is worth stealing.** Before D2 its cookies are readable by anyone holding the files. History, localStorage and the tab list stay plain text even after D2, so folder permissions and disk encryption still matter.
- **Renaming a string inside Chromium** could break silently on an upgrade. The bundler fails on any count but one, and the D2 test checks the item's name.
- **"Deny" on the Keychain prompt:** Chromium then can't decrypt saved cookies. Morph must say so rather than quietly fall back to the mock key.
- **"Allow" then "Deny":** Chromium reads the key again after Morph's check. Someone who picks "Allow" (once) and then "Deny" can still start Chromium without it. The text says "Always Allow"; not solved further.
- **An agent attached to the window** can reach a much more valuable profile. The approval prompt (S1) stays on for every headed window, except for the program that launched it, which gets a temporary profile (decision 1).
- **`javascript:` bookmarks and `file:` history** from an import run or open local files when clicked. Bookmarklets are kept, because the person made them; restore and history import take only web pages.
- **Imported cookies could smuggle in year-long IDs.** The cap runs on them first.
- **A plain-text CSV** outlives the import if the person leaves Chromium's delete box unticked, and in backups either way. With the box ticked, it's deleted within about 10 seconds of starting Morph; quit sooner than that and it stays (2026-12-26: it was up to 3 minutes).
- **Tests on a real machine** could touch real data. The harness always sets its own config folder and profile, and the Keychain test refuses to run against the login Keychain.
