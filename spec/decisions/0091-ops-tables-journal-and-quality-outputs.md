# 0091 · Ops tables, journal, retention and quality outputs

- Status: accepted
- Date: 2026-12-10
- Context for: phase 0.7 (`contracts/ops-tables.md`, `observability/journal.md`,
  `quality/evaluation.md`), #579, #581, #597, #598

## Context
The ops contract pointed to `schemas/ops-tables.schema.json`, which never existed, and no rule
said where the ops tables live, what the journal holds, how retention is configured, what a
log line is, or how a failed ops write is reported. The quality outputs of phase 0.7 (metrics
when blocked, failing-row samples, monitors, profiles) needed those tables and gave no
algorithm for the monitors. Both implementers stopped (#597, #598).

## Decision
1. **Columns in the specification.** The ops tables are SQL tables, not JSON documents, so
   their columns are listed in `contracts/ops-tables.md` section 2 instead of a JSON Schema.
   The contract is `mergus_ops` 1.0.0, recorded in the table `ops.contract`.
2. **One local DuckDB file.** The ops tables are the schema `ops` of `ops.duckdb` in the ops
   directory, written only by `mergus-ops`. A remote ops store waits for phase 0.11 with the
   cloud credential chain. The file is not storage under MG-REQ-0122.
3. **Journal of records.** One JSON Lines file per run; each line is an event of the
   `mergus_events` contract or one ops row, so profiles and samples survive a crash like
   events. The finalizer loads it in one transaction and deletes it; a load is idempotent
   per `run_id`.
4. **Failed ops writes.** The journal is kept and a warning `MG-1101` is emitted; the next run
   loads it and records the incident. The run's outcome never changes.
5. **Typed logs.** The log API takes names, counts, durations and codes only, so a row value
   cannot be logged as free text.
6. **Retention keys in `[ops]`.** `detail_days`, `summary_months` and `failing_rows_sample`.
   The finalizer summarizes then expires.
7. **Simple monitors.** The median of the last 10 measurements, a factor of two, and at least
   3 values of history. They warn only, and do not yet change manifest counts.

## Consequences
- #579 creates `mergus-ops` with all tables, the journal, logs and retention; it adds the
  `[ops]` keys `detail_days` and `summary_months` to the project schema.
- #581 depends on #579; it adds `failing_rows_sample` and writes its rows through journal
  lines of `mergus-ops`.
- Tables filled later (`lineage`, `alerts`, `loads`) exist empty until their issue.
