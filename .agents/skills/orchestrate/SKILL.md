---
name: orchestrate
description: "Only when the user asks for it by name: Run the PAVE orchestrator loop from PAVE_HOME to claim issues, launch worktree workers, watch PRs, clean up merged worktrees, and refresh adapters."
metadata:
  invocation: user
---

# Orchestrate PAVE work

Run from `PAVE_HOME`. Keep `main\` checkouts clean at all times. Enforce limits: one agent per worktree, and at most 3 agents compiling concurrently.

## Loop

1. **Select work.** List open `ready-for-agent` issues (`gh issue list --repo <github> --label ready-for-agent`). For cross-repo work, create one worktree per repo with the same slug and merge `pave-core` first.
   - **Done when:** a target repo and issue (or doc/lane task) are chosen.

2. **Claim and create the worktree.**
   ```text
   pave-ws wt-new <repo> <issue|-> <slug> [type]
   ```
   - **Done when:** `wt-new` exits `0` and `.pave/task.md` shows `ready`.

3. **Run a headless worker.** Launch the chosen tool's headless worker command (documented in `skills/main/adapters/<tool>/ADAPTER.md`) in the worktree with the prompt:
   `Do the task in .pave/task.md.`
   - **Done when:** the worker finishes and either opens/updates the PR or leaves clean commits ready to land.

4. **Land and watch CI.** If the worker's sandbox could not push, run the `land` skill on the worktree from `PAVE_HOME`. Watch CI (`gh pr checks --watch`) and squash-merge when green and clear of the hold list.
   - **Done when:** the PR state is `MERGED`.

5. **Clean up and refresh.** From `PAVE_HOME`:
   ```text
   pave-ws wt-done <repo> <name>
   ```
   If `pave-skills` merged, run every adapter's refresh step:
   ```text
   pave-ws adapt all --refresh
   ```
   - **Done when:** `pave-ws wt-list` no longer shows the worktree, `<repo>\main\` holds the merged commit, and adapter refresh exits `0`.
