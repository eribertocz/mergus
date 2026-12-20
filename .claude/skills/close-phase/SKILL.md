---
name: close-phase
description: Hand the version over when a roadmap phase is released (MG-REQ-1755), so a new specifier session can start without context. Use when the phase's release tag is pushed or asked to close a phase.
---

# Close a phase (the version hand-over, MG-REQ-1755)

A specifier session's chat is lost when the phase ends. The next specifier knows only
`AGENTS.md`, `.claude/handoff.md` and `.claude/lessons.md`. Write it down.

1. Check that the phase's release tag exists. If it does not, stop.
2. Leave the next version ready: its rules written, its issues filed by area, medium or large,
   every file checked (MG-REQ-1705, `create-issues`). From 0.9 on, include the `impl` issue
   that adds the state fixture of the released version (MG-REQ-1548).
3. On `spec/handoff-release-<version in words>` (for example `spec/handoff-release-eight`; the
   `scope` guard refuses dots in a branch name), rewrite `.claude/handoff.md` completely, in at
   most one page, with these sections:
   - `## Released`: the version, its tag and the date.
   - `## Next version`: its dates of implementation, freeze and tag, and its issues in order.
   - `## Neighbors`: each neighbor's last release, read that day, and the link of the board,
     https://github.com/eribertocz/ornis/issues/28.
   - `## Open items`: every open `spec-defect` or `needs-owner` issue and every open pull
     request, each with one line on what it waits for.
   - `## Requests`: requests to other modules and their answers.
   - `## Owner decisions`: the owner's and the maintainer's decisions since the last hand-over.
   - `## Decisions pending`: what the owner was asked and has not answered.
   - `## To verify`: points the next specifier checks first.
4. Add to `.claude/lessons.md`, one rule per lesson, without rewriting what is there: what made
   the work faster, every mistake with how to avoid it, how to work with implementer sessions
   and the owner, the economy of tokens, and every rule the owner gave in the chat.
5. On the same branch, retire every rule whose `- Until:` names the released phase: keep its
   heading, replace its body with `- Status: retired` and a one-line reason naming its
   replacement, and drop the `Until` line (decision 0113).
6. Open the specification pull request. The owner merges it.
7. Close everything: archive every implementer session, delete every scheduled task and
   wake-up this session created, and leave no pull request open without a written reason.
8. Stop.
