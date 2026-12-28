# Contributing

Thanks for looking. Morph is young and changes fast, so **open an issue before a big change.** Small
fixes can go straight to a pull request. Security problems go through [SECURITY.md](SECURITY.md), not here.

## Test it

```sh
./scripts/test.sh
```

This builds everything and runs all the tests, in about 10 minutes on a recent Mac. If you changed something
the iPhone app uses, it tests that too, which needs Xcode with an iPhone 17 simulator and `brew install xcodegen`. "Changed" means compared with `origin/main`; without one, it always tests it. Tests use pages served
from your own machine, and never your browser profile or Keychain. Their windows are invisible and never
take the focus; `MORPH_TEST_SHOW=1` shows them. One file at a time is quicker:

```sh
cd tests && npm ci && node --test e2e/36-windows.test.js
```

Rebuild with `cargo run -p morph-bundle` after changing Rust code; the tests run the bundled app.

## Send it

- **One change per pull request, with a test** that fails without it.
- **Say what a person would notice,** then how you checked it. Say what you didn't check, too.
- **Bigger features start as a short design** in `docs/design/`: the options, the choice and why, and how it
  could be abused.
- **Never commit** passwords, tokens, real browsing data, or copies of other people's pages. Make up a
  fixture instead.
- **New dependencies** need a license that works with AGPL-3.0.
- **AI-written changes are welcome** (most of Morph is). You're still the one vouching for them.

Your contribution is licensed under [AGPL-3.0-only](LICENSE), like the rest.

## What runs on a pull request

GitHub's own Macs run the whole suite on a pull request from a fork. GitHub may ask a maintainer to
approve the first run. A maintainer's own branch is tested on a Mac of ours instead (`scripts/ci-mini.sh`),
because GitHub's can take hours to become free. That script refuses commits that aren't on a branch of this
repository, so **a fork's code never runs on our machines**, and there are no self-hosted runners.

**For maintainers:** a pull request brings its own copy of the checks. Read any change to `.github/`,
`scripts/` or `tests/` before trusting its green.
