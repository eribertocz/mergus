# 0067 · One pending record per run, locked while the run is alive

- Status: accepted
- Date: 2026-12-03
- Context for: phase 0.5 (`publish/sequence.md` MG-REQ-0902.2 and .3), #431, #432

## Context
Decision 0066 left four questions open (#432): which name the record holds, whether summary
tables are listed, how to restore a table no manifest names, and what two concurrent runs do
with one shared record. With one record, the winner of a race deleted the loser's entries,
so the loser's committed rows were restored by nobody.

## Decision
- Each run writes its own record, `pending/<run_id>.json`, and holds an operating-system lock
  on `pending/<run_id>.lock` while it lives, as the pointer does (MG-REQ-0248.2).
- A run restores only records whose lock it can take, that is, records of runs that ended
  without publishing. It skips a live run's record: INV-08 lets one of the two runs publish,
  and the other's record stays for the next run.
- The record lists physical names, the names `replace` and `read_at` work with.
- It lists every table the run commits through the adapter. Summary tables join it when a run
  commits them; in 0.5 none does.
- A table no manifest names is not restored. Instead, a run writes with `replace` every table
  its current manifest does not name, so nothing a failed run left in it survives.

## Consequences
- No new adapter operation and no empty-schema write.
- The `pending` path becomes a directory. A failed run's lock file may stay, as for the pointer.
- Rejected: one record with entries per run, because two runs rewrite it concurrently;
  deleting a record only when it holds the mover's `run_id`, because the loser's tables are
  still lost when the winner overwrote the record; a zero-row `replace` with the candidate's
  schema, because a restoring run has no candidate for a model it no longer builds.
