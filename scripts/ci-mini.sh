#!/usr/bin/env bash
# Test a pushed commit, merged with main, on this Mac and report the result to
# GitHub as the commit status "e2e-mini", which the pre-merge check waits for
# (ci.yml).
#
#   ./scripts/ci-mini.sh            the current branch's pushed commit
#   ./scripts/ci-mini.sh <commit>   any commit on a branch of this repo
#
# Only commits on this repo's own branches: a pull request from a fork is a
# stranger's code and never runs here. It builds in a new folder and always
# deletes it. Builds and CEF come from this checkout as copy-on-write clones,
# so it's quick and takes almost no disk.
set -euo pipefail
cd "$(dirname "$0")/.."
here="$PWD"
repo="$(gh repo view --json nameWithOwner -q .nameWithOwner)"
git fetch -q --prune origin
rev="${1:-}"
[ -n "$rev" ] || rev='@{upstream}'
sha="$(git rev-parse --verify "$rev^{commit}")"
if [ -z "$(git branch -r --contains "$sha" --list 'origin/*')" ]; then
  echo "ci-mini: $sha isn't on a branch of $repo; refusing to run it" >&2
  exit 2
fi

status() { # state, description
  gh api -X POST "repos/$repo/statuses/$sha" -f state="$1" -f context=e2e-mini -f description="$2" >/dev/null
}

# Left by a run that was killed outright: its process is gone.
tmp="${TMPDIR:-/tmp}"
tmp="${tmp%/}"
for old in "$tmp"/morph-ci-??????; do
  [ -f "$old/pid" ] && ! kill -0 "$(cat "$old/pid")" 2>/dev/null && rm -rf "$old"
done
git worktree prune

work="$(mktemp -d "$tmp/morph-ci-XXXXXX")"
echo $$ >"$work/pid"
log="${CI_MINI_LOG:-$work.log}"
reported=0
tests=
finish() {
  code=$?
  trap - EXIT INT TERM HUP
  # The tests run in their own process group, so this stops all of them.
  [ -z "$tests" ] || kill -TERM -- "-$tests" 2>/dev/null || true
  # Interrupted or failed before a verdict: never leave the check waiting.
  if [ $reported = 0 ]; then
    status error "stopped before the tests finished" || true
    [ -n "${CI_MINI_LOG:-}" ] || rm -f "$log"
  fi
  rm -rf "$work" || { sleep 2; rm -rf "$work"; } # a dying test may still write
  git worktree prune
  exit "$code"
}
trap finish EXIT
trap 'exit 130' INT TERM HUP

# No machine name: statuses on a public repo are public.
status pending "testing on our Mac"
git worktree add -q --detach "$work/morph" "$sha"
# What main would become: the branch with today's main merged in.
if ! git -C "$work/morph" -c user.name=ci-mini -c user.email=ci-mini@localhost -c commit.gpgsign=false \
  merge -q --no-edit origin/main; then
  if [ -n "$(git -C "$work/morph" ls-files -u)" ]; then why="conflicts with main"; else why="couldn't merge main into it"; fi
  status failure "$why" && reported=1
  echo "ci-mini: $why" >&2
  exit 1
fi
base="$(git rev-parse --short=10 origin/main)"
for d in .cef target; do
  if [ -d "$here/$d" ]; then /bin/cp -Rc "$here/$d" "$work/morph/$d"; fi
done
rm -rf "$work/morph/target/bundle" # must come from this commit
# Newer than any build we copied, so cargo rebuilds what differs.
git -C "$work/morph" ls-files -z | (cd "$work/morph" && xargs -0 touch -h)
echo "ci-mini: testing ${sha:0:12} (log: $log)"
started=$SECONDS
set -m # own process group, and `wait` lets the traps above run at once
(cd "$work/morph" && exec ./scripts/test.sh) >"$log" 2>&1 &
tests=$!
set +m
if wait "$tests"; then result=success; else result=failure; fi
tests=
pass="$(sed -n 's/^ℹ pass //p' "$log" | tail -1)"
fail="$(sed -n 's/^ℹ fail //p' "$log" | tail -1)"
# test.sh passing without a test count would mean nothing ran.
[ "${pass:-0}" -gt 0 ] || result=failure
status "$result" "${pass:-0} passed, ${fail:-?} failed, $(((SECONDS - started) / 60)) min on our Mac, with main at $base"
reported=1
echo "ci-mini: $result: ${pass:-0} passed, ${fail:-?} failed in $((SECONDS - started)) s"
if [ "$result" != success ]; then
  if [ -n "$fail" ]; then sed -n '/failing tests:/,$p' "$log" | head -60; else tail -30 "$log"; fi
  exit 1
fi
[ -n "${CI_MINI_LOG:-}" ] || rm -f "$log"
# A check that had already failed on this commit doesn't look again by itself.
for run in $(gh run list -R "$repo" --commit "$sha" --event pull_request --json databaseId,conclusion \
  -q '.[] | select(.conclusion == "failure") | .databaseId'); do
  gh run rerun "$run" -R "$repo" --failed && echo "ci-mini: re-ran the failed check"
done
