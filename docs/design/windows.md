# Design: Morph on Windows

Status: **proposed, nothing built** (2027-01-01). Gabe asked for this track to start. The open questions
at the end need his answers before W2. Builds on decisions already taken in
[`security.md`](security.md) (the sandbox, the private socket, the helper bundles),
[`sync.md`](sync.md) (one shared Rust crate so "the Mac, Windows and the iPhone run the same code")
and [`daily-driver.md`](daily-driver.md) (profiles, the key, session restore, import).
It does not re-open any of them.

**How to read the claims in here.** Every claim about how something behaves is marked:

- **read** — read out of a named file in this repo, in `~/.cargo/registry` (cef-rs 158.1.1,
  cef-dll-sys 158.1.1, download-cef 3.0.1) or in CEF's own headers under `.cef/`;
- **measured** — a command was run on a Mac while writing this and its output is quoted;
- **assumed** — reasoning, not evidence. Treat it as a question, not a fact.

No part of this was run on Windows. Nobody has built Morph on Windows.

## Scope and success
A person on Windows builds Morph, opens it, browses with ads and trackers blocked, remixes a site, and
lets an agent drive it — the same Morph, not a cut-down one.

- **In scope:** the CEF bootstrap and the Chromium sandbox, the private channel agents use, a window
  with a page in it, the questions only a person can answer, the profile and its permissions, blocking,
  remixes, import, and a `windows-latest` CI job.
- **Not now:** code signing, auto-update, an installer, being anyone's default browser, Arm Windows,
  and the iPhone app's Windows counterpart (there isn't one).
- **Success:**
  - `--headed --temp-profile --url=` shows a real page in a real window on Windows;
  - Chromium's sandbox is on, and the test that says so is **seen to fail** with `--no-sandbox`;
  - there is no TCP port, and a client without the token gets nothing — the same four hostile-client
    tests as on the Mac (09, 12, 13, 14);
  - the merge gate builds and tests Morph on `windows-latest`, with no self-hosted runner anywhere;
  - `crates/lens`, `crates/sync` and `crates/phone` compile and pass their tests unchanged.

## What is already portable, and what is Mac-shaped

| Part | State | How I know |
|---|---|---|
| `crates/lens`, `crates/sync`, `crates/phone` | **Portable.** No `cfg(target_os)`, no `libc`, no `std::os::unix`, no `~/Library`. | read: `grep` over those three crates finds none of them |
| `crates/shell/src/platform/` | **Built for this.** Its own comment: "Everything OS-specific lives behind these functions so the macOS window, Windows and Linux paths drop in without touching the core." `other.rs` is already the non-Mac set: every window, alert and prompt is a no-op, and `ask_allow` returns `None`, which security S1 treats as a refusal. | read: `platform/mod.rs`, `platform/other.rs` |
| `crates/shell/src/main.rs` | **Half there.** `execute_process` is already called at the top of `main`, with the comment "Sub-processes re-enter here on platforms without a separate helper", and exits when the code is ≥ 0. | read: `main.rs:52-56` |
| `keychain.rs` | **Fails open, on purpose.** `prepare` returns `Ok(())` when `!cfg!(target_os = "macos")`, and `check` has a non-Mac arm that does nothing. | read: `keychain.rs:21-23, 47-52` |
| `picker.rs` | **Portable.** It is only a `DialogHandler` that answers `on_file_dialog` for tests; Chromium owns the real panel on both systems. | read: `picker.rs` |
| `cdp_socket.rs` | **Mac-shaped throughout.** `UnixListener`/`UnixStream`, `getpeereid`, `umask(0o177)`, `O_NOFOLLOW`, `F_DUPFD_CLOEXEC`, `libc::pipe`, `dup2` onto fds 3 and 4. | read: `cdp_socket.rs:29, 652-679, 733-914` |
| `bridge/src/cdp.rs`, `instances.rs` | **Mac-shaped.** `unix:<path>` endpoints, `getsockopt(SOL_LOCAL, LOCAL_PEERPID)`, `~/Library/Application Support/Morph/run`. | read: `cdp.rs:328-398`, `instances.rs:17-32` |
| `runtime.rs`, `profile.rs`, `approval.rs`, `session.rs`, `import.rs`, `config.rs` | **Mac-shaped in the small:** `0o700`/`0o600` modes, `getuid`, `kill(pid, 0)`, `getentropy`, `proc_pidpath`, `~/Library/Application Support/Morph`. | read: the `libc`/`os::unix` lines in each |
| `main.rs` lifeline and owner | **Mac-shaped.** An inherited fd plus `getppid`. | read: `main.rs:69-71, 113` |
| `bundle/src/main.rs` | **Mac-only past the filter lists.** Its Windows arm is `anyhow::bail!("Windows bundling is not wired up yet")`; `ios`, `keychain`, `names`, `newtab`, `app` and `pak` are all `cfg(target_os = "macos")`. | read: `bundle/src/main.rs:7-17, 99-101` |
| `import.rs::browser_open` | **Mac-shaped.** It reads `SingletonLock` as a symlink and asks whether the pid's path contains `.app/Contents/MacOS/`. | read: `import.rs:53-59` |
| `tests/lib/windows.c` | **Mac-only**, despite the name: it asks CoreGraphics how many windows a pid has. | read: its first lines |

## Decisions

### 1. The CEF bootstrap
This is the hard part, and the two systems are not variations on one idea.

**What the Mac does** (read: `security.md` section 2, `bin/morph_helper.rs`, cef-rs `src/sandbox.rs`,
`src/build_util/mac.rs`): a separate `morph_helper` binary is copied into five
`Morph Helper (…).app` bundles inside `morph.app`; each sub-process is one of those; the helper
`dlopen`s `…/Chromium Embedded Framework.framework/Libraries/libcef_sandbox.dylib` by a path relative
to itself and calls `cef_sandbox_initialize` before `LibraryLoader::load`.

None of that exists on Windows. `cef::sandbox` is `#[cfg(target_os = "macos")]`
(read: cef-rs `src/lib.rs:15-16`), and `cef::library_loader` is too (`src/lib.rs:12-13`), so
`platform::load_cef` has nothing to do there — which is why `other.rs` already returns an empty
`ProcessGuard`.

| Option | Notes |
|---|---|
| (a) One `morph.exe` that re-enters `main` for each `--type=` sub-process, with the sandbox off | Nearly free: `main.rs` already calls `execute_process` first thing, and `cargo build` already puts the CEF runtime beside the binary (decision 3). But pages would run unconfined, against `security.md`'s success criterion (2), and the first thing Morph promises is that it treats pages as untrusted. |
| (b) One `morph.exe` that links `cef_sandbox.lib` itself | What CEF clients did for years. Morph would declare `cef_sandbox_info_create`/`_destroy` itself — they are **not** bound by cef-dll-sys (read: absent from `src/bindings/x86_64_pc_windows_msvc.rs`), and `wrapper.h` includes `cef_sandbox_mac.h` under `__APPLE__` and never `cef_sandbox_win.h` (read) — and pass the pointer to both `execute_process` and `initialize`, where Morph passes `null_mut()` today (read: `main.rs:54, 242`). The static lib wants `/MT`, while Rust's MSVC target is `/MD` by default, so the whole binary would have to move to `+crt-static`, and CEF checks a `sandbox_compat_hash` that ties the lib to a matching toolchain (read: `include/cef_version_info.h:83-87`, `include/cef_api_hash.h:134`). |
| (c) **CEF 158's bootstrap: build `morph` as a DLL and ship CEF's own `bootstrap.exe` renamed `morph.exe`** | cef-rs's `build_util::win` does exactly this when the cargo `sandbox` feature is on: it builds `-p morph --lib`, copies `morph.dll` and `morph.pdb` next to the output, and copies `<cef dir>/bootstrap.exe` to `morph.exe` (read: cef-rs `src/build_util/win/mod.rs:44-78, 99-116`). The sandbox lib stays inside CEF's binary, so Morph never links it and never has to match its toolchain. This is the path `security.md` reserved the cargo `sandbox` feature for. |

**Choice: (c).** It is the only one that gets the sandbox without Morph taking on CEF's MSVC toolchain,
and it is the one cef-rs actually supports. (a) is rejected because an unsandboxed renderer is not a
Morph; (b) is rejected because it puts a toolchain match and a hash check on the critical path of every
CEF upgrade, which `traps.md` already calls urgent work.

What (c) costs:
- On Windows, `morph` becomes a `cdylib` as well as a binary, and `main` becomes an exported entry
  point the bootstrap calls. **The entry point's name, signature and how it is handed the API version
  are unknown** — cef-rs never mentions them (read: the only occurrence of "bootstrap" in the whole
  `cef` crate is that one `fs::copy`), and the macOS distribution in `.cef/` has no
  `cef_sandbox_win.h` and no bootstrap header (read: `include/` has `cef_sandbox_mac.h` and nothing
  else matching). W0 answers this from a Windows distribution.
- **`bootstrap.exe` may not be in the archive Morph downloads.** `download-cef` only ever takes the
  `minimal` build (read: `download_archive_from` calls `self.minimal()`, `src/lib.rs:261, 386-391`).
  Whether the Windows *minimal* distribution contains `bootstrap.exe` is unknown; W0 checks it first,
  because if it does not, decision 1 falls back to (b) and every later bite changes shape.
- `morph_helper` has no job on Windows. Keep the binary Mac-only rather than shipping a second exe
  that nothing launches.

### 2. The sandbox
**Does cef-rs 158 support the Windows sandbox?** Precisely: only through the bootstrap of decision 1.
There is no `cef::sandbox` for Windows, no binding for `cef_sandbox_info_create`, and
cef-dll-sys emits no `rustc-link-lib=static=cef_sandbox` on any platform (read: its `build.rs`
`"windows"` arm emits `libcef_dll_wrapper`, `libcef` and fourteen Windows SDK import libs, and nothing
else). The cargo `sandbox` feature does two things and no more (read: cef-dll-sys `build.rs:161-165, 204-207`
and cef-rs `build_util/win/mod.rs`): it passes `USE_SANDBOX=ON` to the `libcef_dll_wrapper` CMake build,
and it switches `build_util::win` from "copy the exe" to the DLL-and-bootstrap layout.

**The feature is off in the workspace today.** Measured, 2027-01-01, `cargo metadata --offline` on this
checkout: `cef` resolves with `["anyhow", "build-util", "cargo_metadata", "clap", "plist", "semver",
"serde", "serde_json", "thiserror"]` and `cef-dll-sys` with `[]`. `security.md`'s bite 10 asked for it
to be turned on for the future Windows bootstrap; the root `Cargo.toml` sets
`default-features = false` and the members add only `build-util`, so it never arrived. On the Mac this
changes nothing about whether pages are confined: `cef::sandbox` is gated on `target_os`, not on the
feature, the dylib is found at run time by `dlopen`, and `tests/e2e/30-sandbox.test.js` asks the kernel
rather than the build (read: `security.md` status note for bite 10). What it does change is the flags
`libcef_dll_wrapper` is compiled with, so:

**Choice: turn the `sandbox` feature on in the root `Cargo.toml` as part of W0, and re-run the whole
Mac suite in the same bite.** Flipping `USE_SANDBOX` flips a compile-time define in CEF's wrapper on
macOS too, and a change that silently alters the Mac is exactly the kind `traps.md` warns about. W0
reports whether anything on the Mac moved.

**What happens if the sandbox is absent** on Windows — whether Chromium refuses to start sub-processes,
starts them unconfined, or fails in some third way — is **unknown**. It matters because the answer
decides whether W2 can show a page before W3 proves the sandbox. W0 is to try the bootstrap layout once
with `no_sandbox: false` and once with `--no-sandbox` and write down both.

### 3. Target, toolchain and the CEF distribution
| Option | Notes |
|---|---|
| (a) `x86_64-pc-windows-gnu` | Rejected, and not a close call. `download-cef` maps only the three `*-pc-windows-msvc` triples and errors on anything else (read: `src/lib.rs:75-77, 189-191, 653-662`), and cef-dll-sys's Windows arm drives an MSVC CMake build (`CMAKE_MSVC_RUNTIME_LIBRARY`, `PROJECT_ARCH`) and links MSVC import libraries (read). CEF's own Windows binaries are MSVC-built. |
| (b) **`x86_64-pc-windows-msvc`** | What the whole dependency chain expects. |
| (c) (b) plus `aarch64-pc-windows-msvc` | `download-cef` maps it (read), but there is no Arm Windows machine here and GitHub's hosted Windows runners are x64. Later, and only if asked. |

**Choice: (b).** Build needs: the MSVC build tools with the Windows SDK, CMake, Ninja, Rust and Node 22,
the same as the Mac minus Xcode.

**Fetching CEF needs no new code.** Read from cef-dll-sys `build.rs:80-130, 168-175` and
`download-cef` `src/lib.rs:253-340, 495-560`: the build script resolves `CEF_PATH` — which
`.cargo/config.toml` already pins to `.cef` for every crate in the workspace — downloads the `minimal`
archive from `cef-builds.spotifycdn.com` (overridable with `CEF_DOWNLOAD_URL`), checks it against the
SHA1 the index gives for it, unpacks `Release/` as the CEF directory, flattens `Resources/` into it,
and then `copy_cef_runtime_files` copies every file in it plus `locales/` next to the built binary.
That last step is Windows-and-Linux only; on macOS the framework is placed by the bundler instead.

**So a plain `cargo build` on Windows already lays out a runnable CEF beside the exe.** That is the
single best piece of news in this document, and it is why W1 can be cheap.

**Licences.** Nothing new. CEF and Chromium are BSD-3-Clause with Chromium's own notices, shipped as
`CREDITS.html` in the distribution (read: it is in `.cef/158.0.7/cef_macos_aarch64/`); `bootstrap.exe`
and `cef_sandbox.lib` are parts of that same distribution, so carrying them raises nothing the
framework does not already. The `windows` and `windows-sys` crates cef-rs pulls in on Windows are
`MIT OR Apache-2.0` (read: cef-rs `Cargo.toml`). All AGPL-3.0-only compatible. The filter lists are
downloaded, never committed, as today.

### 4. CI
The factory's rule is hosted runners only on public repos, never self-hosted, and `ci.yml` says the
same in its own words: "There are no self-hosted runners" (read). The Mac gate works round that with
`scripts/ci-mini.sh`, which tests a pushed commit on a maintainer's Mac and posts the commit status
`e2e-mini` that the `e2e` job waits for (read: `ci.yml`, `scripts/ci-mini.sh`).

| Option | Notes |
|---|---|
| (a) An `e2e-win` mirror of `e2e-mini` on Gabe's PC | Gabe has a Windows PC, but this makes the merge gate depend on one machine being awake and current, and it is the same trust shape as a self-hosted runner. Rejected. |
| (b) **A `windows-latest` job, narrow at first and widened bite by bite** | GitHub's own Windows, so a fork's pull request runs on it safely, like the Mac job does today. |
| (c) Cross-compile from the Mac with `cargo xwin` | cef-dll-sys goes out of its way to support `clang-cl` and cargo-xwin (read: `configure_clang_cl`, and the comment about `llvm-lib` and XFG hash maps). Useful as a fast compile check, but a cross build runs no tests, so it can never be the gate. |

**Choice: (b),** with (c) available to whoever wants a quick check from the Mac. The job starts as
`cargo check --workspace` plus the three portable crates' unit tests (W1) and grows to the e2e suite
(W8). It caches `.cef`, `~/.cargo/registry` and `target` with the same key shape the Mac action uses
(read: `.github/actions/test/action.yml`).

**Whether a `windows-latest` job can build this at all inside its time budget is unknown.** It has to
download about 500 MB of CEF and compile `libcef_dll_wrapper` with MSVC and Ninja on a cold cache. W1's
real job is to measure that and put the number here.

### 5. The private channel agents use
`security.md` S2 promises no CDP listener anyone can reach without a secret, and Morph keeps that with
a unix socket in a 0700 directory, a token in a 0600 discovery file, `getpeereid` for same-uid, and the
bridge checking the serving pid with `LOCAL_PEERPID` (read: `cdp_socket.rs`, `runtime.rs`,
`bridge/src/cdp.rs:388-398`).

| Option | Notes |
|---|---|
| (a) `AF_UNIX` on Windows 10 1803+ | Windows does have it, and the path-length trap would go away. But Rust's std has no `UnixListener` on Windows, there is no `getpeereid`, and the socket file is protected by an ACL rather than by mode bits — so almost none of the existing code carries over anyway. |
| (b) **A named pipe**, `\\.\pipe\morph-<pid>-<random>`, created with a security descriptor that grants only the current user's SID, peer identity from `GetNamedPipeClientProcessId` | The Windows-native equivalent of every property S2 leans on: not reachable from the network in the default configuration, per-user, and the peer's pid is available for the same "is it really Morph?" check the bridge does today. |
| (c) Use the `--cdp-loopback` TCP path as Windows's only transport | Rejected outright. It would trade away success criterion (1) and the "no debugging port" line in the README. |

**Choice: (b).** This is the largest piece of code after the bootstrap. `cdp_socket.rs` is about 900
lines and the unix specifics are spread through it, so W4 puts one transport trait in front
(`listen`, `accept`, `peer_pid`, `peer_is_us`, `cleanup`) with a unix and a windows implementation,
and the bridge's `cdp.rs` gets the matching pair. The discovery file keeps its shape; only the
`socket` field's contents change, and `morph-mcp --cdp <endpoint>` gains a `pipe:` form beside `unix:`.

**The lifeline has no obvious equivalent.** Today a launcher passes an inherited fd, Morph marks it
`FD_CLOEXEC` so helpers never inherit it, watches it for EOF, and takes the owner to be `getppid`
(read: `main.rs:69-71, 113`, `security.md` decision on lifelines). On Windows the candidates are an
inherited handle to one end of an anonymous pipe, or putting the pair in a Job object. Which, and how
the owner is identified without `getppid`, is **unknown**; W5 settles it.

### 6. The window, and the questions only a person can answer
On the Mac, `WindowInfo::default()` lets CEF make the NSWindow, and `platform/mac.rs` — 25 KB of it —
adds the alerts, the sheets, the "Remixed" mark drawn over the browser's view, bringing the app
forward, and hiding windows for tests (read). `platform/other.rs` is the same surface with every
function a no-op and both `ask_*` returning `None`, which S1 reads as "refuse" (read).

| Option | Notes |
|---|---|
| (a) CEF's Views framework (`cef_window_capi`, `cef_browser_view_capi`, both in the bindings) | One window implementation that would later serve Linux too. But it replaces how the Mac makes windows, or the two diverge, and it is a much bigger first step than "show a page". |
| (b) No window at all in v1: off-screen plus the bridge only | Honest and very cheap, and it would give agents a Windows Morph quickly. But nothing a person can use, and the approval question (S1) has nowhere to appear, so a headed Morph could never follow. |
| (c) **Win32 for v1:** `CreateWindowExW` for the top-level window with the browser as a child, task dialogs for the questions, a layered child window for the mark | Smallest step that leaves the Mac untouched, which is what `platform/` was built for. |

**Choice: (c),** revisiting (a) when Linux starts, since that is when one shared implementation starts
paying for itself. Details:
- `WindowInfo::default()` on Windows is all zeros, so no style, no bounds and no parent. **What CEF
  does with that is unknown** — W2 establishes it. cef-rs gives Windows both `set_as_child(parent,
  bounds)` and `set_as_popup(parent, title)` (read: `src/window_info.rs:7-47`), so there is a way
  through either way.
- **The questions must stay real OS windows.** The iPhone design's red team makes the point that a page
  can draw a convincing picture of our sheet, and the answer is that ours are windows a page cannot
  reach and that only a click in them counts. That holds on Windows only if the approval prompt, "Keep
  me signed in on <site>?" and the app-link question are Win32 windows, not anything rendered in the
  page. They are, in (c).
- **No native menu bar.** Windows browsers do not have one, and Morph has nothing to put in it yet.
  Listed under "not in v1".
- **File dialogs need no work.** Chromium owns them, and `picker.rs` is only the test hook that answers
  `on_file_dialog`, which is OS-independent (read).

### 7. Where Morph keeps things
macOS: `$MORPH_CONFIG_DIR` or `~/Library/Application Support/Morph`, with `Profile` and `run` inside it,
each created `0700` and refused if its owner is not us or if others can read it (read: `profile.rs:42-78`,
`runtime.rs:20-40`).

| Option | Notes |
|---|---|
| (a) `%APPDATA%\Morph` | Roams. In a managed setup the whole profile would be copied to a file server at sign-out — a browser profile is large and full of secrets. Rejected. |
| (b) **`%LOCALAPPDATA%\Morph`**, with `Profile` and `run` inside it | Where Chrome keeps its own on Windows, and it never roams. |

**Choice: (b).** `HOME` is not set on Windows, so `profile::config_dir` and `instances::runtime_dir`
grow a Windows arm reading `%LOCALAPPDATA%` (falling back to `%USERPROFILE%`). The tests keep working
unchanged because the harness already sets `MORPH_CONFIG_DIR` rather than relying on a real home
(read: `tests/lib/harness.js:57`).

The `0700` check becomes an ACL check: the directory's DACL must grant no one but the current user's
SID, with SYSTEM and Administrators ignored because they sit above `security.md`'s trust boundary,
which is "the logged-in macOS user" — read as "the logged-in user" here. `main.rs::repair_profile`,
which fixes mode bits an old Morph could leave behind, is Mac-only history and stays `cfg(unix)`.

### 8. The key for saved cookies and passwords
`daily-driver.md` decision 3 is about the Keychain: CEF hard-codes `Chromium Safe Storage`, and the
bundler renames it to `MorphApp Safe Storage` in Morph's copy of the framework so no Chromium install
shares Morph's key.

Windows has no counterpart to any of that. Chromium on Windows protects its own storage key with DPAPI
under the signed-in account; there is no prompt, so there is nothing for `keychain.rs::check` to check,
and `prepare` already returns `Ok(())` off macOS (read). So:

**Choice: use Chromium's own Windows store, unchanged, and write down plainly what it does and does not
give.** No rename, no `morph-key` marker, no `--insecure-mock-keychain` equivalent needed — which also
means the Mac's mock-key machinery stays Mac-only and the tests that use it skip on Windows with a
named reason (W8).

What must be said plainly, because `SECURITY.md` and the tracking matrix are written about a Mac:
DPAPI binds the key to the Windows account, not to an application, so on Windows the promise is
"another Windows user cannot read it", not "only Morph can read it". That is a different sentence from
the Mac's and the documents have to carry both before a Windows build is offered to anyone (W9).
This is a property of the platform, decided here; it is not a gap in anything Morph ships today.

### 9. The key store for sync
`sync.md` decision 4 says keys live in the Keychain, marked never to leave the device, and that
"Windows uses its own equivalent". Here is the equivalent. Nothing stores a key yet — `crates/sync` is
`files.rs`, `lib.rs`, `size.rs`, `tests.rs` and no cryptography at all (read) — so this is a
recommendation for sync's B2/B3 to adopt, not something W-anything builds.

| Option | Notes |
|---|---|
| (a) Windows Credential Manager (`CredWriteW`, `CRED_TYPE_GENERIC`) | A named item per key, which a person can see and delete by hand. Readable by any process running as that user — the same exposure as the Keychain without an ACL — so it buys nothing over (b) and adds a thing that can be deleted out from under Morph. |
| (b) **DPAPI (`CryptProtectData`) with a per-install entropy value, the sealed blob kept in `<profile>\sync\keys.bin`** | No store to name, nothing for a person to delete by accident, and it is what Chromium itself does on this system. Matches `sync.md`'s storage rule that `<profile>/sync/` is owner-only. |
| (c) A non-exportable CNG key in the Platform Crypto Provider (TPM) | The only one that genuinely means "marked never to leave the device", which is `sync.md`'s actual wording. Needs a TPM, so it needs (b) as a fallback anyway, and it has to be squared with the printed recovery code, which by design can reconstruct the vault somewhere else. |

**Choice: (b),** with (c) named as the upgrade once sync has a device-key bite of its own. Whoever
builds sync B2 should copy this table into `sync.md` and make the call there, where the recovery code
and device removal are in view.

### 10. Bringing things over from Chrome
`--import-from=<dir>` takes a folder the person points Morph at, before Chromium starts, and reads
`Bookmarks` and `History` out of it (read: `config.rs:50-51, 203-208`, `import.rs`). The person
supplies the path, so nothing hard-codes a Mac location and nothing needs a Windows location either.
Two things do need a Windows arm:

- **`browser_open`** reads `SingletonLock` as a symlink and then asks whether the running pid's
  executable path contains `.app/Contents/MacOS/` (read: `import.rs:53-59`). Chromium on Windows does
  not leave that symlink, so on Windows the check has to be made another way or the import has to
  refuse when it cannot tell. Refusing is the safe default and is what W7 should do until someone
  establishes the Windows equivalent.
- **`approval::exe_path`** uses `proc_pidpath` (read: `approval.rs:198-200`); the Windows counterpart
  is `QueryFullProcessImageNameW`.

For the person's benefit the docs should name where Chrome keeps a profile on Windows
(`%LOCALAPPDATA%\Google\Chrome\User Data\Default`), but **the exact set of variants across Chrome,
Edge and Brave on Windows is not something I can establish from this repo** — it goes in W7 with a
fixture per variant, generated, never a real profile.

### 11. Default-browser registration
`daily-driver.md` decision 3 registers the schemes in the bundle's `Info.plist` and never sets Morph as
anyone's default. Windows wants registry entries under
`HKCU\Software\Clients\StartMenuInternet` and `RegisteredApplications` plus a ProgID, and then the
person confirms in Settings — Windows does not let an application make itself the default.

**Choice: register nothing in v1.** Writing those keys is an installer's job, and Morph has no
installer. Links still work the way they already do: a URL on the command line, and a second launch
hands its URL to the running Morph rather than starting a second one (read: `main.rs` handing-over
path, `daily-driver.md` decision 2).

### 12. Signing, and what an unsigned build means
The Mac bundler signs ad hoc, and must: Apple silicon kills a binary whose signature does not match its
bundle (read: `bundle/src/main.rs::sign` and its comment). Windows has no such requirement, so an
unsigned `morph.exe` runs.

What it means instead: an unsigned executable that arrives over the web carries the Mark of the Web and
SmartScreen shows "Windows protected your PC" on first launch, which the person has to click past. An
Authenticode certificate would remove that; it costs money, and I have not priced one, so it is Gabe's
call and a question at the end.

**Choice: no signing in v1.** The Windows bundler does no signing at all, and the README says the
first-launch step out loud rather than letting someone think the build is broken.

One consequence worth writing down: because there is no signature, **the folder Morph runs from has to
be one only the person can write.** The bootstrap loads `morph.dll` from beside the exe, and
Chromium's own `libcef.dll` and `chrome_elf.dll` sit in the same folder (read: `copy_cef_runtime_files`
puts them there). A world-writable folder would be a bad place to keep any of that — so the Windows
bundler writes to `target\bundle\` for developers, and any "install" step, when it exists, goes
somewhere per-user and not into a downloads folder.

### 13. Auto-update
Out of scope, as on the Mac (`daily-driver.md` scope). One Windows-specific note for whoever picks it
up: `daily-driver.md` decision 2 turned off Chromium's `MacAppCodeSignClone`, which exists so a running
app keeps a valid signature when an update replaces it, and said to turn it back on if Morph ever
updates itself. Windows has no such mechanism and a different problem — a running executable cannot be
replaced in place — so a Windows updater has to rename-then-replace and restart. Nothing to decide now.

## What will NOT work at first
Written as a promise, not an apology. At the end of W8 a Windows Morph will **not** have:

- **Any signature**, so first launch goes through SmartScreen.
- **An installer, a Start menu entry, or default-browser registration** (decision 11).
- **Auto-update** (decision 13).
- **A menu bar**, and no keyboard shortcuts beyond what Chromium handles inside the page.
- **Arm Windows** (decision 3).
- **The Mac's Keychain promises.** Windows gives "another Windows user cannot read it"; the wording has
  to be platform-specific (decision 8).
- **Importing from a browser that is still open.** `browser_open` cannot tell on Windows, so the import
  refuses rather than guesses (decision 10).
- **Themes (sweater mode).** Nothing in it is Mac-specific as far as I can tell from `crates/lens`
  being portable, but nothing has run it there either, so it stays off the list of things claimed.
- **Any benchmark, memory or battery number.** None has been taken on Windows, and `METHOD.md` says
  measure before claiming.
- **The iPhone's counterpart of anything.** There is no Windows phone app and no plan for one.

And a gap that is only a gap until W8 finishes: some e2e tests are written against macOS (the window
count via CoreGraphics, the Keychain test, the app-launch test, `36-no-app-copies`). Each will either
get a Windows counterpart or be skipped with its reason named in this document, never skipped quietly.

## When things go wrong
| Case | What happens |
|---|---|
| `bootstrap.exe` is not in the minimal distribution | W0 stops and says so, and decision 1 falls back to option (b). Nothing later is built on the wrong assumption. |
| The bootstrap cannot find or load `morph.dll` | Windows reports a missing module at launch. Morph cannot say anything at that point, because nothing of Morph is running, so the build has to place both files together — which is the bundler's one job on Windows. |
| The sandbox cannot be set up | The same promise as the Mac: the sub-process stops rather than running a page unconfined, and `--no-sandbox` remains the one logged, warned-about escape. Whether Windows allows that shape at all is W0's question. |
| The named pipe's name is taken | The same squatter check the socket has today (read: `cdp_socket.rs:781`): if the pipe exists and cannot be served by us, Morph refuses to start rather than sharing a name. |
| The profile directory lets someone else in | Refused, with the Windows equivalent of the `chmod 700` line in the message. |
| `%LOCALAPPDATA%` is not set | Fall back to `%USERPROFILE%`, and if that is missing too, refuse with the same wording the Mac uses when `HOME` is unset (read: `profile.rs::kept`). |
| A `windows-latest` job runs out of time | It is a build job, not a gate, until W8 says otherwise. The number goes in this document either way. |

## Red team
- **A named pipe is a network object.** `\\.\pipe\` has a remote form, and a pipe created with a
  default descriptor is reachable by more accounts than the design intends. So the descriptor is
  explicit, the test asserts what it grants, and W4 does not pass on "it works from my own account".
- **The folder beside `morph.exe` is now part of the trust boundary,** because the bootstrap loads
  `morph.dll` from it and Chromium loads its own DLLs from it. On the Mac a signature covers that; here
  nothing does, so the answer is where the folder is, and the doc says it (decision 12).
- **A page draws a picture of one of Morph's questions.** Same answer as the Mac and the phone: ours are
  real windows a page cannot reach, they name the site, and only a click in them counts. That is only
  true if the questions stay Win32 windows, which is why decision 6 refuses the in-page option.
- **The sandbox test could pass without a sandbox.** A test that has never been seen to fail is not
  evidence. W3 is not done until the same test fails under `--no-sandbox`, and the doc records what the
  failure looked like.
- **Turning on the `sandbox` cargo feature touches the Mac.** It flips `USE_SANDBOX` for the wrapper on
  both systems. W0 re-runs the full Mac suite and says whether anything moved.
- **Two systems, two code paths, one of them untested on most days.** Whoever changes `cdp_socket.rs`
  or `platform/` will be on a Mac. The `windows-latest` job is the only thing that will notice, so it
  has to be in the merge gate from W1 and not "added later".
- **A CEF upgrade is now twice the work.** `traps.md` already calls CEF upgrades urgent. After this,
  an upgrade also has to re-check the bootstrap entry point and the sandbox compat hash. That goes in
  `traps.md` in W2.
- **Licences.** Nothing in this design adds a dependency that is not AGPL-compatible (decision 3). If
  the sandbox ever has to be linked directly — option 1(b) — that is still CEF's own BSD-licensed
  static library, so it stays compatible; the problem there is toolchains, not licences.

## Tests
- **The sandbox (W3):** a small test binary reports each `--type=renderer` process's integrity level
  and whether its token is restricted; the test requires the confined answer for every renderer, and is
  **seen to fail** with `--no-sandbox`. Exactly what Windows reports for a confined Chromium renderer is
  unknown; W0 writes it down so W3 can require it.
- **The private channel (W4):** the four hostile clients the Mac suite already has — no token, wrong
  token, slow-drip bytes, a squatter — against the pipe, plus a client whose pid is not Morph's, plus
  an assertion about the pipe's security descriptor.
- **The lifeline (W5):** the controller is killed outright and Morph exits; no orphan outlives it;
  `--idle-exit` fires off-screen. The Mac's own scenario tests (10, 11, 40) carried over.
- **The questions (W6):** the approval prompt appears for a program that did not launch Morph and
  refuses after its timeout; a page cannot answer it; "Keep me signed in" cannot be answered by a page;
  the "Remixed" mark shows and a page cannot cover it.
- **The profile (W7):** a directory another account can open is refused; a kept profile survives quit
  and relaunch; an off-screen run still gets and removes a temporary one.
- **Import (W7):** the existing generated fixture profiles, plus one per Windows browser variant. Never
  a real profile.
- **Blocking and remixes:** the Mac's tests unchanged. They are the point of the port: if `crates/lens`
  and the filter pipeline need Windows code, something is wrong with the claim that they are portable.
- **Twice in a row** before every PR, as `METHOD.md` requires, on both systems.

## Bites (each at most half a day, one PR, own test)

0. **W0, a lab spike on a Windows machine** — `lab/windows/FINDING.md`, never merged. In order: is
   `bootstrap.exe` in CEF 158's Windows *minimal* archive; what entry point does it expect in the DLL
   (name, signature, how the API version is passed), read from the Windows distribution's headers; does
   `cargo build --target x86_64-pc-windows-msvc` with the `sandbox` feature on download CEF and compile
   `libcef_dll_wrapper`, and how long does it take; does a `bootstrap.exe` + `morph.dll` pair start
   Chromium with `no_sandbox: false`; what does Windows report about a confined renderer; and what
   happens with `--no-sandbox`. Plus, on the Mac: the full suite with the `sandbox` feature on.
   **Done when** the finding answers all of those with commands and output, and gives a verdict
   (adopt 1(c), fall back to 1(b), or needs research).
1. **W1, it compiles and the portable crates pass.** Everything Mac-shaped behind `cfg`, a
   `platform/win.rs` with the same fail-closed shape as `other.rs`, the `sandbox` feature on, and a
   `windows-latest` job running `cargo check --workspace` plus `cargo test -p morph-lens -p morph-sync
   -p morph-phone`. **Done when** that job is green on GitHub's Windows and its measured cold and warm
   times are written into this document. No window, no sandbox, no browser yet.
2. **W2, a page in a window.** The bootstrap layout from `build_util::win`, `morph` as a cdylib,
   `morph-bundle`'s Windows arm replacing its `bail!`, and a top-level Win32 window with the browser as
   its child. **Done when** a person runs `--headed --temp-profile --url=` on Windows and sees
   `example.com`, and `traps.md` has gained the CEF-upgrade note from the red team.
3. **W3, the sandbox is really on.** `no_sandbox: false` and the Windows counterpart of
   `tests/e2e/30-sandbox.test.js`. **Done when** every renderer is confined by Windows' own account of
   it, and the test has been seen to fail with `--no-sandbox`.
4. **W4, the private channel.** One transport trait, a named-pipe implementation on both sides, the
   discovery file under `%LOCALAPPDATA%\Morph\run`, the same token, the peer check.
   **Done when** tests 09, 12, 13, 14 pass on Windows with every hostile client, and there is still no
   TCP port. **First useful point: an agent can drive Morph on Windows.**
5. **W5, lifelines and exits.** The Windows equivalent of the inherited-fd lifeline and of the signal
   shutdown, plus `--idle-exit`. **Done when** 06, 10, 11 and 40 pass, including the controller being
   killed outright, and nothing is left running.
6. **W6, the questions only a person can answer.** Approval, "Keep me signed in", the app-link question
   and the "Remixed" mark, as Win32 windows. **Done when** 15 and 22 pass and a page provably cannot
   answer any of them.
7. **W7, a daily driver.** The `%LOCALAPPDATA%` profile with its ACL check, session restore, downloads,
   and import with a fixture per Windows browser variant. **Done when** 30-kept-profile, 33-session, 34
   and 35-import pass. **Second useful point: a person could use it.**
8. **W8, the whole suite.** Every e2e test either runs on `windows-latest` or is skipped with its reason
   named here, and the job joins the merge gate. **Done when** the skip list is in this document and
   the job is green.
9. **W9, saved cookies and passwords.** Chromium's Windows store, and `SECURITY.md` plus the tracking
   matrix made platform-specific. **Done when** a cookie on a kept site survives quit and relaunch on
   Windows and the documents say what each system actually promises.
10. **W10, signing (needs Gabe).** Money, so his call.

**The riskiest bite is W0, and it is riskiest because of one line.** cef-rs 158's entire support for the
Windows bootstrap is a single `fs::copy` of `bootstrap.exe` inside
`src/build_util/win/mod.rs` — no example, no test, no binding, no documentation, and no mention of the
entry point the bootstrap calls. Everything from W2 onwards assumes that a Rust `cdylib` can be the
thing that bootstrap loads. If it cannot, decision 1 falls back to linking `cef_sandbox.lib` directly,
which drags in `/MT` for the whole binary, a toolchain that has to match CEF's, and a compat hash
checked at run time — a different project, not a later bite. W0 is also the only bite that cannot be
done from a Mac at all.

W4 is the second risk, for a different reason: it is the one bite that edits code the Mac depends on
every day, so it is the one most likely to break something that was working.

## Questions for Gabe
1. **Is there going to be a Windows machine in the loop, or is GitHub's the only Windows that ever runs
   Morph?** If your PC is in the loop it can run W0 this week and spike things quickly; if it is not,
   W0 has to wait for someone with a Windows machine. Either way the merge gate stays on GitHub's
   runners — the recommendation is to use your PC for spikes and never as a gate.
   **Recommended: spikes on your PC, gate on `windows-latest`.**
2. **A code-signing certificate — now or later?** Without one, everyone who downloads a Windows Morph
   sees "Windows protected your PC" on first launch and has to click through it. With one, they do not.
   It costs money every year; I have not priced it, so that number would need checking before you
   decide. **Recommended: later. There is nothing to download yet, and W10 is the last bite for a
   reason.**
3. **Arm Windows (Snapdragon laptops) — in or out?** CEF publishes builds and the tooling supports the
   target, but there is no machine here and no hosted runner, so it would be untested code.
   **Recommended: out, until someone asks for it.**
4. **Where does this sit against sync B4 and the rest of the Mac's tracking work?** W0 and W1 are cheap
   and they retire the biggest unknown in the whole track. **Recommended: do W0 and W1 now, then let
   sync B4 land before W2, because W2 onwards is weeks of work and sync is closer to being useful.**

## Still unknown (needs a Windows machine, or a person)
Listed plainly, because `METHOD.md` would rather have this than a guess.

- Whether `bootstrap.exe` is in the *minimal* CEF archive, which is the only one that gets downloaded.
- The bootstrap's DLL entry point: its name, its signature, and how the API version reaches it.
- Whether a Rust `cdylib` can serve as that DLL, and what happens when its entry point is missing.
- What Windows does with an all-zero `WindowInfo` and `windowless_rendering_enabled = 0`.
- Whether `libcef_dll_wrapper` builds inside a `windows-latest` job's time and cache budget, and what
  the cold and warm numbers are.
- What Windows reports about a confined Chromium renderer that a test can require, and what the same
  test reports with `--no-sandbox`.
- Whether `GetNamedPipeClientProcessId` is enough for the owner check, or a SID comparison is needed
  alongside it.
- What replaces the inherited-fd lifeline and `getppid` on Windows.
- Whether Chromium's Windows storage key needs anything from the embedder, or works untouched.
- How to tell that a Chromium browser is open on a profile folder on Windows, since there is no
  `SingletonLock` symlink.
- The set of profile-path variants across Chrome, Edge and Brave on Windows.
