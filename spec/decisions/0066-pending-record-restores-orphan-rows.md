# 0066 · A pending record lets the next run remove a failed run's rows

- Status: accepted
- Date: 2026-12-03
- Context for: phase 0.5 (`publish/sequence.md` MG-REQ-0902), #384, #428

## Context
Stage 6 commits gold in step 2 and moves the pointer in step 8. A run that fails in between
leaves its rows committed, "garbage for maintenance" (MG-REQ-0902). The next run commits on the
newest version, which holds those rows. A table the next run keeps is then pinned at a version
holding the failed run's rows, under its old token. A table it appends to builds on them. A
failed run became visible, against MG-REQ-0706 and INV-03 (equal tokens mean equal data). The
simulator of #384 found it (#428).

## Decision
Before step 2, stage 6 writes a pending record beside the pointer, listing every table it will
commit. The pointer move deletes it. A run that finds a record first restores each listed
table to its current manifest's pin (`read_at`, then `replace`), inside its own commit, and its
own record carries those tables forward (MG-REQ-0902.1 to .4).

## Consequences
- No new adapter operation. The six operations stay (MG-REQ-0285).
- A failed run costs the next run one read and one rewrite per table the failed run listed.
  A clean history costs one small document per run.
- Restored tables get new tokens, which MG-REQ-0142.1 allows.
- Rejected: pinning kept tables at their previous version, because written tables in append,
  period or merge mode still build on the failed rows; restoring every table whose newest
  version differs from its pin, because it needs a seventh adapter operation; and counting the
  rows as a change, because it publishes a failed run.
- Levels B, C and C+ get the same rule with their adapters (MG-REQ-0913.1).
