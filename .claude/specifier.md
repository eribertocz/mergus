# Specifier playbook

How the specifier session works. It holds what a specifier session learned in the chat and
must not lose when it is cleared. Read it with `.claude/handoff.md` before anything else. Keep
it current. A rule the owner gives in the chat goes here in the same session, in a
specification pull request.

## The owner

- Write to the owner in Spanish, briefly. Write only for a link to merge or for a decision
  the owner must take. No progress narration.
- The merge link names the PR, its short head SHA and its URL, in the owner's language:
  "Merge PR #N (sha <short>): <url>". Send it only when CI is green on the three OSes, every
  guard is green and the pull request is `clean`.
- The owner never talks to implementer sessions. Ask the owner only for what only the owner
  can do: labels such as `owner-authorized`, `needs-owner` issues, settings, merges, tags.
- Spend as few tokens as possible, and make every session do the same.
- The specifier takes every technical and process decision itself, aiming at the ideal
  design, not a patch. It tells the owner what it decided, and asks the owner only for an
  action that only the owner can perform.

## Running implementers

- One implementer session per issue, created with `create_session` on this repository, in
  the order of "Depends on". Launch issues in parallel only when they are marked parallel.
- The launch prompt is one line: `Implement issue #<n>.` Everything else an implementer
  needs is in the repository (AGENTS.md, the `implement-issue` skill, the hooks). A rule that
  an implementer missed goes there, never into the prompt.
- Subscribe to every pull request, with `subscribe_pr_activity`. Answer failures by reading the
  job log, finding the cause, and sending the session one short message with the fix.
- When the pull request is merged, archive its session and launch the next issue.
- Keep one safety-net scheduled task bound to this session, re-armed two hours ahead.
  Change its prompt; never create a second one. Delete it when the phase closes.

## Reviewing

- Review with the `review-pr` skill. A subagent may read a long diff. Check its findings
  before posting them.
- A verdict is a comment that ends with `Verdict: ready` or `Verdict: changes-needed`,
  `Claude-Session: <url>` and the footer. The `independent-review` guard needs a verdict
  newer than the head commit, so a push after a verdict needs a new verdict.
- Specification pull requests: `spec/<topic>` branch, an issue to close (`spec-defect`), a
  body with Issue, Rules covered, Decisions, Deviations and Self-check.

## Tools and limits of this environment

- GitHub: `gh api` REST only. GraphQL, `gh pr`, `gh issue` and the GitHub MCP tools do not
  work. `Bash(gh api *merge*)` is denied, so never put that word in a command or a body file
  name.
- `just` is not installed. Run `python3 -I scripts/spec_tool.py lint|index|issue <IDs>`.
- Never force-push, never weaken a check (MG-REQ-0013), never work around a denial
  (MG-REQ-0015).
- `.github/workflows/` is the owner's. Change it only through an `impl` issue that the owner
  labels `owner-authorized`. The `scope` guard rejects it on `spec/` branches.
- CI runs on Ubuntu, macOS and Windows. A cold cache takes up to 60 minutes on Linux and
  Windows (MG-REQ-0166). Windows fails on file handles left open and on `\` in paths.

## Known failures

A CI failure that happens twice gets a mechanism that prevents it (a hook, a check, a
design change), not a line in a prompt.

## End of a phase

Run the `close-phase` skill after the tag. The owner merges its pull request, then clears
the session.
