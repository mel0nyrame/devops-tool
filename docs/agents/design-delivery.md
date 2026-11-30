# Design and delivery checkpoints

## Design interview

- For a design interview that records terms and decisions, read the `grilling` and `domain-modeling` skill files directly when available.
- For a source-layout decision, show two shallow trees. Ask about package boundaries separately from folder placement.
- Look up bounded facts directly. Give a delegate only an independent evidence question; the agent writing the decision owns its citations. Put small, decision-bound research in the owning ADR when authorized.
- Before implementation, state the agreed design, what will change, and what is excluded. Wait for explicit permission to implement. Approval to record a decision or term is not approval to change source.

## Feature worktree baseline

1. Identify the target branch on `origin`. Fetch it before creating the feature worktree with `git fetch origin <target-branch>`.
2. Compare the intended starting revision with the fetched tip: `git log --left-right --oneline <start-revision>...FETCH_HEAD`. If the remote has new commits, check their changes to the affected paths before choosing the base. Start from the fetched tip unless the task requires another base. This does not require switching or updating the local default branch.
3. If the fetch fails, report that the baseline is unverified. Do not treat a cached ref as current.

## Push a PR branch or first push to a new remote

1. Stage explicit paths. Inspect the complete staged diff in a separate step before committing. Run `git diff --cached --check`. If you scan for secrets, accept only the scanner's clean result, not an execution error.
2. If pushing a PR branch, fetch its target again. If the target advanced, check for changes to the PR's affected paths before pushing. Confirm the branch and outgoing commits. Compare `git remote get-url --push origin` with the approved destination. For a private GitHub repository, inspect `gh repo view OWNER/REPO --json nameWithOwner,visibility` for that exact destination before pushing.
3. After pushing, identify CI by the pushed commit SHA. If no matching run appears after a bounded wait, report that the push succeeded and CI is not yet observed.
