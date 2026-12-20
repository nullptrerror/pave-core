---
name: worktree
description: Use at the start of any task that modifies files to create, inspect, hand off, or clean up PAVE git worktrees via pave-ws.
---

# Worktree management

Use one worktree per task (`one task = one branch = one worktree = one PR`). Never edit files directly in `<repo>\main\`.

## Start or resume a task worktree

From `PAVE_HOME`:

```text
pave-ws wt-new <repo> <issue|-> <slug> [type]
```

- `<repo>`: repo folder or id (`core`, `lens`, `skills`, etc. from `workspace.json`).
- `<issue|->`: GitHub issue number for features and fixes, or `-` for docs/lane tweaks.
- `<slug>`: kebab-case slug, 30 characters or fewer.
- `[type]`: Conventional Commits type (`feat`, `fix`, `docs`, `chore`, `refactor`, `test`, `ci`), default `feat`.

Re-running `wt-new` as the same claimant returns the existing worktree and resumes any unfinished setup stages. Pass `--handoff` to transfer an existing claim to a new claimant.

**Done when:** `pave-ws wt-new` exits `0`, prints the worktree path, and `.pave/task.md` inside it shows stage `ready`.

## List active worktrees

```text
pave-ws wt-list
```

**Done when:** every active worktree reports its branch, clean/dirty state, claim, setup stage, and PR state.

## Release a worktree after merge

Run from `PAVE_HOME` (never from inside the target worktree):

```text
pave-ws wt-done <repo> <name>
```

`wt-done` refuses if the current directory is inside the worktree, or if there are uncommitted changes or unpushed/unmerged commits. Running it a second time is a no-op and exits `0`.

**Done when:** `pave-ws wt-done` exits `0`, `pave-ws wt-list` no longer lists the worktree, and `<repo>\main\` is clean on `main`.
