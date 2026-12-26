# Code Stack agent guide

Code Stack finds local coding conversations and opens them in their original app.
Read the [README](README.md) for build steps, platform limits and data boundaries.

## Routing

Review the request before editing. For investigations, report evidence and
open questions without changing files. For focused changes, keep the diff
within the requested scope, run the gate and check the relevant behavior.
Document any verification gaps.

When optional workflow skills are available, use `route` to classify work,
`orchestrate` for authorized delegation, `handover` for a requested handoff
and `research-tree` for a requested study. Use `kb-intake` or
`answer-as-owner` only with explicit authorization. Building and testing
require no external skills.

## Plans and worktrees

- Read [001](Plans/001-implementation-plan.md) for scope, [002](Plans/002-design-spike.md)
  for interactions and [003](Plans/003-phase-1-compatibility.md) for integration limits.
- Keep numbered plans in `Plans/`. Preserve original `Mocks/` HTML and PNGs.
  Put synthetic test fixtures beside the tests. Record new evidence, skipped
  checks and unresolved issues in the relevant plan or requested handover.
- Inspect `git status --short --branch` and `git worktree list`. Use a dedicated
  worktree and branch for each approved implementation plan. Keep `main` as
  the baseline. Respect other sessions' edits and check upstream divergence
  when a remote exists. See [README](README.md) for the worktree command.

## Gate

Run `python3 tool/gate.py` on macOS or `py -3 tool/gate.py` on Windows.
For application work append `--require-app`. Capture the exit code and
report the summary, full log in `.local/gate/`, and skipped checks.
Only exit zero passes for the reported scope. A repository-only pass
does not verify an app build or either native integration. Trace a failure
before proceeding. See the [gate contract](README.md#verification).
No known baseline failures are accepted.

## Platforms and data

Verify macOS and Windows independently on a host running the target OS.
Check the installed versions, selected profile, handler, exact native ID
and visible destination. Cover warm, cold, already open, duplicate titles,
worktrees, missing and archived cases. Check WKWebView on macOS and WebView2
on Windows, including keyboard focus and return position. Keep Windows and
WSL identities separate. Use disposable fixtures by default. For live
checks respect the authorized scope and leave active work undisturbed.

Provider data is read-only. Use metadata only and keep profiles separate.
Keep native IDs, paths, titles, credentials, transcripts and tool output
out of committed evidence and logs. Use synthetic data or redacted case
references. Never send prompts, start an agent turn or substitute a recent
conversation when a target is unavailable. A successful OS dispatch alone
cannot establish the destination.

## Owner decisions

Get the owner's approval before changing scope or order, accepting an
unexplained failure, spending money or substantial quota, modifying live
data or access, contacting anyone, publishing, pushing, merging or marking
a pull request ready. Keep stricter task-specific limits.
