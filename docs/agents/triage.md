# Triage and issue workflow

Use GitHub issues to track features, fixes, and repo-specific skills. Documentation and lane tweaks do not require an issue.

## Issue requirements

Every `ready-for-agent` issue includes:

1. **Goal:** one concise statement of the desired outcome.
2. **Done when:** one or more checkable commands, tests, or file states.
3. **Hold-list check:** note if any step touches the hold list.

## Labels

| Label | Meaning |
| --- | --- |
| `ready-for-agent` | Scoped with a checkable done-when and unclaimed. |
| `in-progress` | Claimed by an active worktree (`pave-ws wt-new` adds this). |
| `blocked` | Waiting on another repo's PR or external prerequisite. |
| `needs-human` | Requires user approval on the hold list or a missing product decision. |

## Lifecycle

1. Pick an unclaimed `ready-for-agent` issue.
2. Claim it with `pave-ws wt-new <repo> <issue> <slug> [type]`.
3. Open a draft PR on the first commit referencing `Closes #<issue>`.
4. Once CI is green and nothing is on the hold list, squash-merge the PR (closing the issue) and run `pave-ws wt-done` from `PAVE_HOME`.
