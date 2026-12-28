# Check loop

After each small change, run the fastest check for that part, then the narrowest test.

| Part | First | Then |
|---|---|---|
| Shell | `cargo check -q -p morph` | `cargo test -q -p morph <name>` |
| Bridge | `cargo check -q -p morph-bridge` | `cargo test -q -p morph-bridge <name>` |
| Bundler | `cargo check -q -p morph-bundle` | `cargo test -q -p morph-bundle <name>` |
| Remixes | `cargo check -q -p morph-lens` | `cargo test -q -p morph-lens <name>` |
| Sync | `cargo check -q -p morph-sync` | `cargo test -q -p morph-sync <name>` |
| iPhone, Rust part | `cargo check -q -p morph-phone` | `cargo test -q -p morph-phone <name>` |
| iPhone, Swift part | `ios/build.sh sim` | `ios/test.sh` |
| JS in `tests/` or `crates/` | `node --check <file>` | `node --test tests/e2e/<file>` |
| Shell scripts | `bash -n <file>` | run it |

An end-to-end test uses the bundled app. After a Rust change, rebuild before you run one:

```sh
cargo run -q -p morph-bundle
cargo build -q -p morph-bridge   # only if the bridge changed
```

Before a pull request, once: `./scripts/test.sh`. It tests the iPhone app too when something that app uses differs from `origin/main`, or when there's no `origin/main` to compare with. That needs Xcode, an iPhone 17 simulator and `xcodegen`.
