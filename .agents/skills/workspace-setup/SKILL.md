---
name: workspace-setup
description: "Only when the user asks for it by name: Initialize or repair a PAVE workspace on this machine (clones, env vars, shims, hooks, workspace AGENTS.md, and adapters)."
metadata:
  invocation: user
---

# Workspace setup

Safe to run twice on a new or existing machine. Never edits product code or modifies repos outside `PAVE_HOME`.

## Prerequisites

- `git` with `core.longpaths = true`
- Node 22+
- `gh` authenticated (`gh auth status` succeeds and `gh auth setup-git` has run)

## Steps

1. **Run `pave-ws setup`.** From `PAVE_HOME` (or via `node skills/main/scripts/pave-ws.mjs setup` before shims are on `PATH`):
   ```text
   node skills/main/scripts/pave-ws.mjs setup
   ```
   This creates missing `bin\`, `.locks\`, `data\`, `<repo>\main\`, and `<repo>\wt\` directories; clones any missing repos from `workspace/repos.json` and any local sibling workspace fragments; sets `PAVE_HOME` (and `PAVE_BOUNDARY_DENYLIST` when a fragment declares a denylist); installs `pave-ws` shims in `bin\` and adds `bin\` to user `PATH`; installs pre-push boundary hooks on clean-side repos; generates `PAVE_HOME\workspace.json` and `PAVE_HOME\AGENTS.md`; and runs non-interactive adapter install steps.
   - **Done when:** `pave-ws setup` exits `0` and running it a second time produces no changes.

2. **Verify in a new shell.**
   ```text
   pave-ws wt-list
   pave-ws adapt all --check --repo skills\main
   ```
   - **Done when:** `pave-ws` resolves from `PATH` and both commands exit `0`.
