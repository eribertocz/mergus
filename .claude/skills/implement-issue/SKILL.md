---
name: implement-issue
description: Implement one Mergus issue labelled impl, from reading it to opening its pull request. Use when asked to implement or work on an issue.
---

# Implement an issue

**Mandatory, from the first turn: write nothing in the chat** (AGENTS.md §5). No narration, plan
or summary; a turn that must end with text ends with one line of at most ten words. Do not
message the specifier session except to give it your pull request's number, or when
blocked: later pushes and comments reach it through GitHub.

Use the GitHub MCP tools (`mcp__github__*`) for issues, pull requests and comments; load them with
ToolSearch if they are not listed. `gh` is only for search (`gh api -X GET search/...`).

In this environment GitHub is reachable only through `gh api` (REST), never with the word
"merge" in a command or body, and `just` is not installed: use
`python3 -I scripts/spec_tool.py issue <n>` and the cargo commands of AGENTS.md §4. Never
force-push or rebase; bring `main` in with a merge. On Windows, a DuckDB or DuckLake
connection left open locks its file: drop it before another step attaches the same file.

1. Confirm this session has authored no pull request. If it has, stop: one session, one pull request (MG-REQ-1702).
2. Read the issue with `mcp__github__issue_read`. Check it has every section of MG-REQ-1704. If one is missing, open a `spec-defect` issue and stop.
3. Check every issue under "Depends on" is closed, and every open implementation pull request
   (`mcp__github__list_pull_requests`) belongs to an issue listed under "Parallel with" (MG-REQ-1714). If not, stop and name it.
4. Read `spec/kernel.md`, then run `just spec-context <n>` and read its output. Read nothing else under `spec/`.
5. `git switch -c issue-<n>-<short-name>` from an up-to-date `main`.
   Within your first 15 minutes, push a first commit (the failing tests) and open the pull
   request as a draft, so that every later push, question and CI result reaches the
   specifier at once. Right after opening it, send the specifier session one line with its
   number: GitHub does not tell the specifier that a new pull request exists. Mark it ready
   for review when step 11 is done.
6. For each behavior rule, write the test `mg_req_<id>_<what>` first, run it, see it fail.
7. Write the smallest code that makes the tests pass, inside the issue's crate only.
8. Run the fast local checks of AGENTS.md §4 on the crates you changed, not the whole
   workspace. Push, and let CI run the full `just check`. Fix every failure, local or in CI,
   with a new commit; never weaken a check.
9. Review your diff: scope, no `unwrap`, no commented-out code, public items documented.
10. Commit (Conventional Commits, issue number, trailers `Co-Authored-By` and `Claude-Session`). Push.
11. Open the pull request with `mcp__github__create_pull_request` and the template filled, then
    add label `impl` with `mcp__github__issue_write`.
12. Stop. Do not review, merge or tag.

Write everything on GitHub, nothing in the chat. The pull request description is the report of
finished work. Questions go in a comment on the pull request, never on the issue: only the pull request
wakes the specifier. When you stop for any other reason (a `spec-defect`, a denied command, a missing
dependency), post one short comment on the issue saying what blocks you and what you need,
then stop. Your chat messages are one line at most: the link to what you posted. Spend no tokens
on chat summaries.
