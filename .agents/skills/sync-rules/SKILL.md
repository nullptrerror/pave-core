---
name: sync-rules
description: "Only when the user asks for it by name: Regenerate shared rules blocks, tools/pave/ scanner copies, and adapter outputs across every PAVE repo via one PR per repo."
metadata:
  invocation: user
---

# Sync rules and adapters across repos

Batch rule and skill changes first, then run this procedure once per batch from `PAVE_HOME` after the `pave-skills` PR has merged and `skills\main\` is fast-forwarded.

## Steps

1. **Fast-forward `skills\main\`.**
   ```text
   git -C skills\main pull --ff-only
   ```
   - **Done when:** `skills\main\` is clean on `origin/main`.

2. **For each other repo in `workspace.json`:**
   - Create a worktree: `pave-ws wt-new <repo> - sync-rules chore`
   - Regenerate shared rules and `tools/pave/` copies: `pave-ws sync-rules --repo <worktree>`
   - Regenerate adapter files: `pave-ws adapt all --repo <worktree>`
   - Verify with `--check`:
     ```text
     pave-ws sync-rules --check --repo <worktree>
     pave-ws adapt all --check --repo <worktree>
     pave-ws neutral-check --repo <worktree>
     ```
   - If `git -C <worktree> status --porcelain` is empty, release the worktree with `pave-ws wt-done <repo> sync-rules`. Otherwise land it through the `land` skill and release the worktree after merge.
   - **Done when:** every repo's `main\` passes `sync-rules --check`, `adapt all --check`, and `neutral-check`.

3. **Refresh installed adapters.**
   ```text
   pave-ws adapt all --refresh
   ```
   - **Done when:** refresh exits `0` for every tool.
