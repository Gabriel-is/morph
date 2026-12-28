# Known traps

## Disk space
- `.cef` is about 500 MB. `target` starts around 2 GB and grows. Check `df -h .` before you build.
- On our Mac: don't start a build under 40 GB free, stop a run under 35 GB, and never have two full runs at once.
- In a new worktree, copy instead of downloading: `/bin/cp -cR <main checkout>/.cef .cef` takes almost no space on macOS. GNU `cp` has no `-c`, so use `/bin/cp`.
- Delete your own `target` when you're done.

## Chromium (CEF)
- **Updating it is urgent when one is out:** Morph gets Chrome's security fixes only this way. `node scripts/cef-check.mjs` says whether a newer stable CEF exists, and whether `cef-rs` has it. To update:
  1. Change `cef` in the root `Cargo.toml` and build. That downloads the new CEF.
  2. Built-in pages and texts may have moved. The bundler stops and says which.
  3. Go over "Behind Chrome's fixes" in `docs/design/security.md`, and switch back on what's fixed.
  4. Run everything: `./scripts/test.sh`.
- CEF calls some handlers back before the call you made returns, for example cancelling a request. Never hold a lock or a borrow across a call into CEF.
- Most browser calls belong on CEF's UI thread; requests arrive on the IO thread.
- macOS limits a unix socket's path to about 100 bytes. If its usual folder is too long, Morph uses one in `/tmp`.
- A visible Morph asks before a program may control it, which looks like a hang in a script. After 60 seconds without an answer it refuses. It doesn't ask `morph-mcp --launch` for the Morph that started, or a program the person allowed before.
- Don't hide that Morph is automated, and don't try to get past a CAPTCHA.

## Signing and the Keychain
- The bundler signs last. Change anything in `morph.app` afterwards and macOS won't run it: build again.
- Development builds have no certificate, so macOS asks for the Keychain again after every build. Use `--temp-profile`, or `--insecure-mock-keychain` in tests. Don't click through someone's Keychain question.
- `MORPH_SIGN_IDENTITY` picks a certificate. `scripts/install.sh` finds one by itself.

## Public repo
- No names, machine names, signing team, real people's pages or browsing in commits, tests or pull requests.
- Filter lists are downloaded, never committed.
