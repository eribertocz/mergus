---
name: close-phase
description: Leave the specifier's hand-off when a roadmap phase is released, so a new specifier session can start without context. Use when the phase's release tag is pushed or asked to close a phase.
---

# Close a phase

A specifier session's chat is lost when the phase ends. The next specifier session, the same
one after a clear or a new one, knows only what the repository says. Write it down.

1. Check that the phase's release tag exists. If it does not, stop.
2. Delete every scheduled task and wake-up this session created. Archive its implementer
   sessions.
3. On `spec/handoff-release-<version in words>` (for example `spec/handoff-release-seven`;
   the `scope` guard refuses dots in a branch name), rewrite `.claude/handoff.md`
   completely, with these sections and nothing else:
   - `## Released`: the version, its tag and the date.
   - `## Next phase`: its number and the first steps already decided (spec changes, pins,
     issues to file), each with the rule IDs or issues it concerns.
   - `## Open items`: every open issue labelled `spec-defect` or `needs-owner`, and every open
     pull request, each with its number and one line on what it waits for.
   - `## Decisions pending`: what the owner has been asked and not yet answered.
   - `## Lessons`: CI or process problems found in this phase that the next one must avoid,
     each in one line.
4. On the same branch, retire every rule whose `- Until:` names the released phase: keep its
   heading, replace its body with `- Status: retired` and a one-line reason naming its
   replacement, and drop the `Until` line (decision 0113).
5. From 0.9 on, file the `impl` issue that adds the state fixture of the released version
   (MG-REQ-1548) and list it under `## Next phase`.
6. Update `.claude/specifier.md` with every rule the owner gave in the chat that it lacks.
7. Open the specification pull request. The owner merges it before starting the next session.
8. Stop.
