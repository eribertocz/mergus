# 0130 · The rollback command's document, code and options

- Status: accepted
- Date: 2026-12-16
- Context for: MG-REQ-1226, #737, #659. Completes decision 0104.

## Context
MG-REQ-1226 gave `mergus rollback` a `--json` object with no contract, a lost compare-and-swap
with an exit code but no `MG-####` code (MG-REQ-0008), and did not state its options, journal
or summary. MG-REQ-0261.1 already lists `rollback` among the commands that print one document.

## Decision
- With `--json` it prints a versioned contract, `mergus_rollback` 1.0.0, alone, as `status`,
  `diff` and `audit --at` do. A boolean `dry_run` tells a preview from a done rollback.
- A pointer moved during the rollback is `MG-1213`, exit code 4, retryable: rollback's own code,
  as `MG-1210` is promotion's.
- It behaves as `promote` does: confirmation and `--dry-run` (MG-REQ-1307), an idempotency key
  (MG-REQ-1313), a journal, a report and a row in `ops.runs` (MG-REQ-1102.1).

## Alternatives rejected
- The object without a contract: every other `--json` document is versioned.
- A `rolled_back` event in `mergus_events`: it changes a contract every command shares, and
  MG-REQ-0261.1 already names rollback a document command.
- Reusing `MG-0201`: it describes a lost publication, and its fix is to run again, not to roll
  back again.

## Consequences
- The implementation of #659 writes `schemas/mergus_rollback/v1/` and `MG-1213`.
