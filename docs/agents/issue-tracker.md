# Issue tracker: GitHub

Specs and tickets live in GitHub Issues for the repository configured as `origin`.
Before writing, verify the target with `gh repo view --json nameWithOwner`.

Use `gh issue create` to publish, `gh issue view` to read, and
`gh issue list` to find tickets. Use native GitHub sub-issues and blocking
dependencies when available. Otherwise, record `Part of #<number>` or
`Blocked by: #<number>` in the issue body.

Use the [triage label mapping](triage-labels.md) when changing labels.

**PRs as a request surface: no.** When asked to read a specific PR conversation comment, filter by author and return only its text and URL. For example, set `pr_number` and `login`, then run:

```sh
gh api "repos/{owner}/{repo}/issues/$pr_number/comments" --paginate \
  --jq ".[] | select(.user.login == \"$login\") | {html_url, body}"
```

Use the exact REST API login, including `[bot]` for bot accounts when present. This endpoint lists conversation comments, not inline review comments.
