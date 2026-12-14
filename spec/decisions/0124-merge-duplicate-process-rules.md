# 0124 · Duplicate process rules merged into the rule that is checked

- Status: accepted
- Date: 2026-12-14
- Context for: MG-REQ-1707, MG-REQ-1711, MG-REQ-1712, MG-REQ-1720, MG-REQ-1742 (retired);
  MG-REQ-1715, MG-REQ-1731, MG-REQ-1738, MG-REQ-1739, MG-REQ-1748, MG-REQ-0014, the
  `review-pr` and `prepare-release` skills

## Context
The audit of 2026-12-14 (decision 0112, issue #686) found pairs of process rules on one
subject: a short rule stating the intent and a later rule defining the check. Readers and the
traceability report count both, the short rule's verification points at the long rule's
check or test, and the two drift. MG-REQ-0014 is verified by the `scope` check, which cannot
see a refactor mixed with a behavior change in one commit.

## Decision
- The intent of each short rule moves into the opening sentence of the rule that is checked,
  and the short rule is retired with a pointer: MG-REQ-1711 into MG-REQ-1739, MG-REQ-1712
  into MG-REQ-1715, MG-REQ-1707 into MG-REQ-1731.1, MG-REQ-1720 into MG-REQ-1738,
  MG-REQ-1742 into MG-REQ-1748.
- Kernel rules stay as they are, because every session reads the kernel; MG-REQ-1723 stays,
  because it defines the specification scope that AGENTS.md and other rules cite; MG-REQ-1727
  stays, because it defines the required checks that MG-REQ-1713 and the guards read.
  MG-REQ-1603 stays: it is the distribution promise, not the trigger check.
- The part of MG-REQ-0014 the `scope` check cannot see becomes the `refactor-separate` item of
  the `review-pr` skill.

## Consequences
Five fewer live rules, no change of behavior or of any check. Comments in `xtask` that cite a
retired rule still name the rule that replaced it in the same line or the retirement note;
they are updated when that code next changes.
