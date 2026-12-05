---
name: implement-issue
description: Implement one Mergus issue labelled impl, from reading it to opening its pull request. Use when asked to implement or work on an issue.
---

# Implement an issue

**Mandatory, from the first turn: write nothing in the chat** (AGENTS.md §5). No narration, plan
or summary; a turn that must end with text ends with one line of at most ten words. Do not
message the specifier session except to give it your pull request's number, or when
blocked: later pushes and comments reach it through GitHub.

GitHub is reachable only through `gh api` (REST); never put the word "merge" in a command or
a body. If `just` is not installed, run `python3 -I scripts/spec_tool.py issue <n>` for the
context. Never force-push or rebase; bring `main` in with a merge.

1. Confirm this session has authored no pull request. If it has, stop: one session, one pull request (MG-REQ-1702).
2. Read the issue. Check it has every section of MG-REQ-1704. If one is missing, open a `spec-defect` issue and stop.
3. Check every issue under "Depends on" is closed, and every open implementation pull request
   belongs to an issue listed under "Parallel with" (MG-REQ-1714). If not, stop and name it.
4. Read `spec/kernel.md`, then run `just spec-context <n>` and read its output. Read nothing else under `spec/`.
5. `git switch -c issue-<n>-<short-name>` from an up-to-date `main`.
6. For each behavior rule, write the test `mg_req_<id>_<what>` first, run it, see it fail.
   Commit and push these tests, open the pull request as a draft with the template, add
   label `impl`, and send the specifier session one line with its number. From then on
   every push, question and CI result reaches the specifier through GitHub.
7. Write the smallest code that makes the tests pass, inside the issue's crate only.
8. Push. The `pre-push` hook runs the fast checks (AGENTS.md §4); CI runs the full suite.
   Fix every failure with a new commit; never weaken a check.
9. Review your diff: scope, no `unwrap`, no commented-out code, public items documented.
10. Commit (Conventional Commits, issue number, trailers `Co-Authored-By` and `Claude-Session`). Push.
11. Complete the pull request description and mark it ready for review.
12. Stop. Do not review, merge or tag.

Write everything on GitHub, nothing in the chat. The pull request description is the report of
finished work. Questions go in a comment on the pull request, never on the issue: only the pull request
wakes the specifier. When you stop for any other reason (a `spec-defect`, a denied command, a missing
dependency), post one short comment on the issue saying what blocks you and what you need,
then stop. Your chat messages are one line at most: the link to what you posted. Spend no tokens
on chat summaries.
