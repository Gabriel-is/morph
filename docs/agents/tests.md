# Tests

- **Unit tests** sit at the bottom of the Rust file they test, or in `tests.rs`. Many shell and bridge files have none; those are tested end to end.
- **End-to-end tests** are `tests/e2e/NN-topic.test.js`. They start the bundled app, so after any change in `crates/`, JS included, run `cargo run -q -p morph-bundle` first (and `cargo build -q -p morph-bridge` if `crates/bridge` or `crates/lens` changed). An old bundle tests old code without saying so.
- **Set up once:** `cd tests && npm ci`.
- **One file:** `node --test tests/e2e/24-tracker-floor.test.js`
- **One test:** `node --test --test-name-pattern="part of its name" tests/e2e/30-kept-profile.test.js`
- **The Keychain:** two tests in `31-keychain.test.js` are skipped unless `MORPH_TEST_KEYCHAIN=1` is set. They use a throwaway Keychain, never yours.
- **Everything:** `./scripts/test.sh`
- **iPhone:** `ios/test.sh`, in a simulator it makes and deletes.

Writing one:

- `tests/lib/harness.js` has `launchMorph`, `serveFixtures` (pages in `tests/fixtures`) and the MCP client. `tests/lib/client.js` speaks DevTools directly.
- Never use the real internet or a person's profile. Point made-up domains at the local server with `--host-resolver-rules`.
- **No test may show a window or take the focus.** The harness hides them all, also with `--headed`. `MORPH_TEST_SHOW=1` shows them; use it only when the person at the computer asked to watch.
- Write it first, and see it fail for the right reason.
- When checking that something is absent, also check that the test would have seen it.
- A failure that doesn't repeat is still a failure: run that test in a loop until you know why.

Before a merge, `./scripts/ci-mini.sh` runs everything on the pushed commit and reports `e2e-mini` to GitHub, which the pull request's `e2e` check waits for.
