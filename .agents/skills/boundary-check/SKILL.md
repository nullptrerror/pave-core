---
name: boundary-check
description: Use before pushing to any clean-side repo or sending any text to GitHub (issues, comments, PR titles, PR bodies) to verify zero denylisted terms cross the wall.
---

# Boundary check

Clean-side repos must pass `boundary-scan` before every push and before every `gh` command that sends text. The scanner loads patterns from `BOUNDARY_PATTERNS` or `PAVE_BOUNDARY_DENYLIST` and fails closed if patterns are missing.

## Scan the working tree and outgoing commits

Run from the clean-side repo or worktree root:

```text
pave-ws boundary-scan --tree .
pave-ws boundary-scan --commits origin/main..HEAD
```

**Done when:** both commands exit `0`. If any hit is reported (`file:line` or `commit <sha>`), remove the violating term from files and commit history (before pushing; never rewrite already-pushed history without hold-list approval) and re-run.

## Scan GitHub text before sending

Pipe any planned issue title/body, comment, or PR title/body through `boundary-scan --text`:

```text
pave-ws boundary-scan --text < pr-body.md
```

**Done when:** the command exits `0` before you run `gh issue create`, `gh issue comment`, `gh pr create`, or `gh pr edit`.
