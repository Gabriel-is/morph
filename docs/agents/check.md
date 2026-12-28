# Check loop

After each small change, run the fastest check for that part, then the narrowest test.

| Part | First | Then |
|---|---|---|
| Shell | `cargo check -q -p morph` | `cargo test -q -p morph <name>`, then its end-to-end test |
| Bridge | `cargo check -q -p morph-bridge` | `cargo test -q -p morph-bridge <name>`, then its end-to-end test |
| Bundler | `cargo check -q -p morph-bundle` | `cargo test -q -p morph-bundle <name>`, then its end-to-end test |
| Remixes | `cargo check -q -p morph-lens` | `cargo test -q -p morph-lens <name>`, then its end-to-end test |
| Sync | `cargo check -q -p morph-sync` | `cargo test -q -p morph-sync <name>` |
| iPhone, Rust part | `cargo check -q -p morph-phone` | `cargo test -q -p morph-phone <name>` |
| iPhone, Swift part | `ios/test.sh`: nothing quicker compiles the Swift | |
| JS in `tests/` | `node --check <file>` | `node --test tests/e2e/<file>` |
| JS, HTML, texts and pictures in `crates/` | `node --check <file>`, for JS | rebuild as below, then `node --test tests/e2e/<file>` |
| Shell scripts | `bash -n <file>` | run it, except the three below |

An end-to-end test uses the bundled app. **After any change in `crates/`, rebuild before you run one.** The JS and texts in there are compiled in, so without a rebuild you test the old ones, and nothing says so:

```sh
cargo run -q -p morph-bundle
cargo build -q -p morph-bridge   # if crates/bridge or crates/lens changed
```

**"0 passed" isn't a pass.** Many files in the shell and the bridge have no unit tests, and `cargo test` is content with a name that matches nothing. Their tests are the end-to-end ones: `scripts/guide features` says which.

**Never run these to check an edit:** `scripts/install.sh` replaces the Morph a person uses (`scripts/install.sh <scratch folder>` is safe), `ios/install.sh` puts a build on a connected iPhone, and `scripts/ci-mini.sh` posts a result on GitHub.

Before a pull request, once: `./scripts/test.sh`. It tests the iPhone app too when something that app uses differs from `origin/main`, or when there's no `origin/main` to compare with. That needs Xcode, an iPhone 17 simulator and `xcodegen`.
