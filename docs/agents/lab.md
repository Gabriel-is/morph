# Lab

Experiments live on branches called `lab/<topic>` that are never merged. Each has a time limit and ends in a `FINDING.md` on its branch: numbers, and a verdict (adopt, drop, or needs research). What's adopted is then built properly, starting from a design note in `docs/design/`.

```sh
git branch -r --list 'origin/lab/*'                                 # which there are
git ls-tree -r --name-only origin/lab/sync | grep FINDING           # where one's finding is
git show origin/lab/sync:lab/sync/FINDING.md                        # read it without switching
```

Look there before trying something: it may have been measured already. Measure fairly: at least 5 runs, taking turns between what you compare. The whole method is in `docs/METHOD.md`.
