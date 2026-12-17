# How Morph is built (copy this for other projects)

One page. The process came from Gabe on 2026-12-13 (my2b `process/PROCESS.md`); this is how Morph actually runs it.

## The loop
1. **Two tracks.** **Lab** covers experiments and toys: a time-boxed branch `lab/<topic>`, **never merged**, ending in `lab/<topic>/FINDING.md` with numbers and a verdict (adopt / drop / needs research). **Ship** covers stable features.
2. **Design before code (Ship).** A short `docs/design/<topic>.md` gives at least two options per decision, the choice and why, the interfaces, failure cases, a test plan and a **red team** section. Gabe answers the open questions, written in plain words with a recommendation. His answers go into a decision log (`browser/DECISIONS.md`) and the doc. A port of already-proven work (e.g. Grab's ad blocking) gets a short design note instead.
3. **Bites.** The design ends with an ordered list of bites, each **≤ half a day, one PR, with its own test**. They're built strictly in order.
4. **Test first.** Write the e2e or unit test, run it, and **watch it fail for the right reason**, then write the code. Fixtures are local and offline (`--host-resolver-rules` maps fake domains to the fixture server; "blocked" means the request never arrived).
5. **Prove it twice.** The full suite (`scripts/test.sh`: everything, then the agent suites again over the private socket) runs **twice in a row** before a PR. A failure that doesn't reproduce is hunted, not ignored: a loop saves full logs until it is caught.
6. **Review gate.** A fresh-eyes review agent gets the diff, *not* my conclusions, and scores each finding 0–100. **≥80 blocks the merge** and is fixed inside the PR with a regression test. Below 80 becomes a TTT follow-up. Every finding is reproduced before it's fixed.
7. **Merge.** With stacked PRs, **retarget each PR to main before merging it**, then confirm `git diff origin/main <tested branch>` is empty. CI runs only for main and for PRs into main.
8. **Record.** Every bite gets a TTT task in the right section (Lab · Research · Design · Build · Shipped), a `log_activity`, and an update to the digest and decision log in my2b.

## Tests that earned their keep
- **Real browser, real process:** e2e via the official MCP client and `playwright-core` against the bundled app, on the Mini and in CI.
- **The bug's own scenario:** e.g. "the controller is SIGKILLed, so Morph must exit" (this found that `eprintln!` panics on a broken pipe and left an orphan holding 3.7 GB).
- **Hostile clients:** a no-token client, a wrong token, slow-drip bytes, a squatter socket, the second user.
- **Measure, then claim.** Benchmarks (tokens, load time, memory) live in Lab until the method holds up to a red team: n ≥ 5, interleaved runs, a fair control.

## Security, as bites (docs/design/security.md)
Lifecycle hard-exit and sweeper → lifeline + idle exit → private socket + discovery file + token → bridge discovery / `--launch` / squatter check → no TCP port, with an authenticated loopback opt-in → sandbox, isolated worlds, snapshot fencing, hit-testing, Keychain.

## Rules that never bend
- **AGPL-3.0** for everything; dependencies must be AGPL-compatible.
- **The noreply git identity** in every public repo, set at creation.
- **No secrets in snapshots, logs, argv or env.**
- **Ask for approval of irreversible things** unless standing approval exists.
- **Clean up your own build leftovers.** Log blocked deletes in my2b `ops/delete-log.md`.
