---
name: land
description: Use when a worktree change is ready to commit, boundary-check, push, open or update a PR, wait for green CI, and squash-merge.
---

# Land a worktree change

Use this skill inside a task worktree (or from `PAVE_HOME` targeting a worktree whose worker could not push). Stop and ask the user if any part of the change touches the hold list. Never remove the worktree here; cleanup belongs to the orchestrator (`pave-ws wt-done`).

## Steps

1. **Verify changes and checks.** Run the repo's tests, lints, `pave-ws neutral-check --repo .`, `pave-ws sync-rules --check --repo .`, and `pave-ws adapt --check --repo .` as applicable.
   - **Done when:** all local checks exit `0`.

2. **Commit under the user's git identity.** Stage intended files and commit in Conventional Commits form (`<type>(<scope>): <summary>`). Include no agent co-author or "generated with" lines.
   - **Done when:** `git status -sb` is clean on the task branch.

3. **Run `boundary-check` on clean-side repos.** Scan outgoing commits (`pave-ws boundary-scan --commits origin/main..HEAD` and `--tree .`) and scan the planned PR title and body via `pave-ws boundary-scan --text`.
   - **Done when:** `boundary-scan` exits `0` with zero hits.

4. **Push and open or update the PR.** Push the branch (`git push -u origin <branch>`). On the first commit, open a draft PR (`gh pr create --draft`) with sections **What**, **Why**, **Evidence**, and (while in progress) **What is done / What is half done / What comes next**. Update `.pave/task.md` so progress points to the PR URL. Once ready to land, mark the PR ready (`gh pr ready`).
   - **Done when:** `gh pr view` shows the PR open on the task branch with current body and evidence.

5. **Wait for green CI and squash-merge.** Watch checks (`gh pr checks --watch`). Once green and confirmed clear of the hold list, squash-merge using the PR title as the commit message and delete the remote branch:
   ```text
   gh pr merge <pr-number> --squash --delete-branch --subject "<pr-title>"
   ```
   - **Done when:** `gh pr view --json state` reports `MERGED`.
