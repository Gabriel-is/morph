#!/usr/bin/env bash
# Test a pushed commit, merged with main, on this Mac and report the result to GitHub as the
# commit status "e2e-mini", which the pre-merge check waits for (ci.yml).
#
#   ./scripts/ci-mini.sh            the current branch's pushed commit
#   ./scripts/ci-mini.sh <commit>   any commit on a branch of this repo
#
# Only commits on this repo's own branches: a pull request from a fork is a
# stranger's code and never runs here. It builds in a new folder and always
# deletes it. Builds and CEF come from this checkout as copy-on-write clones,
# so it's quick and takes almost no disk.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"
repo="$(gh repo view --json nameWithOwner -q .nameWithOwner)"
git fetch -q origin
sha="$(git rev-parse --verify "${1:-@{upstream}}^{commit}")"
if [ -z "$(git branch -r --contains "$sha" --list 'origin/*')" ]; then
  echo "ci-mini: $sha isn't on a branch of $repo; refusing to run it" >&2
  exit 2
fi

status() { # state, description
  gh api -X POST "repos/$repo/statuses/$sha" -f state="$1" -f context=e2e-mini -f description="$2" >/dev/null
}
work="$(mktemp -d "${TMPDIR:-/tmp}/morph-ci-XXXXXX")"
log="${CI_MINI_LOG:-$work.log}"
reported=0
finish() {
  code=$?
  git worktree remove --force "$work/morph" 2>/dev/null || true
  rm -rf "$work"
  git worktree prune
  # Interrupted or failed before a verdict: never leave the check waiting.
  [ $reported = 1 ] || status error "stopped before the tests finished" || true
  exit $code
}
trap finish EXIT
trap 'exit 130' INT TERM HUP

status pending "testing on $(hostname -s)"
git worktree add -q --detach "$work/morph" "$sha"
# What main would become: the branch with today's main merged in.
if ! git -C "$work/morph" -c user.name=ci-mini -c user.email=ci-mini@localhost merge -q --no-edit origin/main; then
  status failure "conflicts with main" && reported=1
  exit 1
fi
for d in .cef target; do [ -d "$here/$d" ] && /bin/cp -Rc "$here/$d" "$work/morph/$d"; done
rm -rf "$work/morph/target/bundle" # must come from this commit
echo "ci-mini: testing ${sha:0:12} (log: $log)"
started=$SECONDS
if (cd "$work/morph" && ./scripts/test.sh) >"$log" 2>&1; then
  result=success
else
  result=failure
fi
pass="$(sed -n 's/^ℹ pass //p' "$log" | tail -1)"
fail="$(sed -n 's/^ℹ fail //p' "$log" | tail -1)"
# test.sh passing without a test count would mean nothing ran.
[ -n "$pass" ] && [ "$pass" -gt 0 ] || result=failure
status "$result" "${pass:-0} passed, ${fail:-?} failed, $(((SECONDS - started) / 60)) min on $(hostname -s)"
reported=1
echo "ci-mini: $result: ${pass:-0} passed, ${fail:-?} failed in $((SECONDS - started)) s"
[ "$result" = success ] || { sed -n '/failing tests:/,$p' "$log" | head -60; [ -n "$fail" ] || tail -30 "$log"; exit 1; }
[ -n "${CI_MINI_LOG:-}" ] || rm -f "$log"
