# Handoff protocol

Any agent must be able to continue another agent's work from the handoff record alone.

## Single handoff record

- **Before the first commit / draft PR:** record progress in `.pave/task.md` inside the worktree.
- **Once the draft PR exists:** replace the progress notes in `.pave/task.md` with the PR URL and maintain progress exclusively in the PR description under:
  - **What is done**
  - **What is half done**
  - **What comes next**
  - **Evidence** (commands run and outputs for the done-when)

## Taking over a worktree

1. From `PAVE_HOME`, run `pave-ws wt-new <repo> <issue|-> <slug> --handoff --claimant <your-id>`.
2. Read `.pave/task.md` and the linked draft PR (`gh pr view <url>`).
3. Continue from **What comes next** without redoing verified steps.

## Pausing cleanly

Before stopping mid-task:

1. Commit or cleanly stash/discard half-baked scratch files so working tree state is clear.
2. Update the handoff record (`.pave/task.md` or the PR description).
3. Report what is done, what is half done, and what comes next.
