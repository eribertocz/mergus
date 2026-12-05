# 0072 · Stage-6 failures are typed

- Status: accepted
- Date: 2026-12-05
- Context for: phase 0.5 (`publish/sequence.md` MG-REQ-0905), audit of stage 6 before 0.5.0

## Context
An audit of stage 6 before release found several problems:
- Ordinary failures (a locked or full gold store, an extension that cannot load, an
  unreadable Menura output) reach the user as MG-1304, an internal error, because no rule
  gave them a code.
- Ctrl-C during the tests did not stop the gold commit.
- A candidate the tests accepted could be refused at the commit, because three type maps
  disagree.
- The previous manifest was read up to three times in one publication.

## Decision
- Every stage-6 failure has a code and an exit code from the table.
- Gold storage failures are transient (exit 3, retryable).
- Menura failures use MG-0207.
- Types are checked against the gold adapter before step 1.
- Cancellation is checked before every step and interrupts every connection.
- The manifest is read once.

## Consequences
- The internal range means a defect of Mergus again, so a report is worth an issue.
- The implementation keeps one type mapping, owned by the gold adapter, and stage 6 keeps one
  gold session per publication. Those are design choices inside the crates, not rules.
- 0.5.0 waits for this rule to be implemented.
