---
name: implement-issue
description: Implement one Mergus issue labelled impl, from reading it to opening its pull request. Use when asked to implement or work on an issue.
---

# Implement an issue

**Mandatory, from the first turn: write nothing in the chat** (AGENTS.md §5). No narration, plan
or summary; a turn that must end with text ends with one line of at most ten words.

GitHub: `gh api` REST only (`repos/eribertocz/mergus/...`). GraphQL, `gh pr`, `gh issue` and the
GitHub MCP tools do not work here.
If `just` is not installed, run `python3 -I scripts/spec_tool.py context <n>` for step 4 and,
for step 8, the commands of the `check` recipe in `justfile` one by one.

**Signal the specifier at once.** GitHub does not tell the specifier when a pull request opens or
an issue gets a comment. Every time you end a turn waiting on someone (pull request opened, a
question asked, blocked for any reason), send the specifier session one `send_message` with the
link to what you posted and nothing else. The specifier session is this session's
`parent_session_id` (`get_session` with no argument).

1. Confirm this session has authored no pull request. If it has, stop: one session, one pull request (MG-REQ-1702).
2. Read the issue (`gh api repos/eribertocz/mergus/issues/<n>`). Check it has every section of MG-REQ-1704. If one is missing, open a `spec-defect` issue and stop.
3. Check every issue under "Depends on" is closed, and every open implementation pull request
   (`gh api 'repos/eribertocz/mergus/pulls?state=open'`) belongs to an issue listed under "Parallel with" (MG-REQ-1714). If not, stop and name it.
4. Read `spec/kernel.md`, then run `just spec-context <n>` and read its output. Read nothing else under `spec/`.
5. `git switch -c issue-<n>-<short-name>` from an up-to-date `main`.
6. For each behavior rule, write the test `mg_req_<id>_<what>` first, run it, see it fail.
7. Write the smallest code that makes the tests pass, inside the issue's crate only.
8. Run `just check`. Fix everything; never weaken a check.
9. Review your diff: scope, no `unwrap`, no commented-out code, public items documented.
10. Commit (Conventional Commits, issue number, trailers `Co-Authored-By` and `Claude-Session`). Push once per round of work or of review, after `cargo xtask ci` passes locally, never once per commit: every push starts CI on runners every module shares (MG-REQ-0136.4).
11. Open the pull request (`gh api repos/eribertocz/mergus/pulls --input <json>`) with the
    template filled, then add the label `impl` (`gh api repos/eribertocz/mergus/issues/<pr>/labels`).
12. Send the specifier the pull request's link (see above), then stop. Do not review, merge or tag.

Write everything on GitHub, nothing in the chat. The pull request description is the report of
finished work. Questions go in a comment on the pull request, or on the issue before the pull
request exists. When you stop for any other reason (a `spec-defect`, a denied command, a missing
dependency), post one short comment on the issue saying what blocks you and what you need,
send the specifier its link, then stop. Your chat messages are one line at most: the link to what you posted. Spend no tokens
on chat summaries.
