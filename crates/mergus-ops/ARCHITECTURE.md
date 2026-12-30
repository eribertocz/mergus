# mergus-ops architecture

## Main types

| Type | Role |
|---|---|
| `OpsPlace`, `OpsSettings` | Where operations is, the work folder, and the retention of a project (MG-REQ-0536.1, MG-REQ-1104.1) |
| `Journal`, `LineKind` | The journal of a run and the kinds of its lines (MG-REQ-1102.2) |
| `JournalLines` | A journal read back: its run, its lines, its row of `runs` |
| `OpsStore` | A connection to operations, with its state version checked and its tables made (MG-REQ-0536) |
| `tables` | The tables of the contract `mergus_operations` 1.0.0: columns, types, nullability |
| `prepare`, `Prepared` | The finalizer's load and retention, in a transaction the caller commits |
| `recover`, `Recovery` | Loads the journals other runs left (MG-REQ-1102.4) |
| `clean` | Deletes a loaded journal and the log files of expired runs |
| `Log`, `log_line`, `Name`, `Code`, `Field`, `Level` | The typed logging API (MG-REQ-1103, MG-REQ-1128) |
| `Follower`, `Followed`, `Watched`, `incident_states` | What the runs write while they run, and the state of the incidents, for a process that watches (MG-REQ-1432) |
| `run_report`, `write_report`, `Planned` | The run report and what it takes from the plan (MG-REQ-1106) |
| `load_incident` | The row of `incidents` of a journal not loaded (MG-REQ-0277.2) |
| `lineage`, `Traced`, `Direction` | The lineage of a model or a column with the version of each node (MG-REQ-1122) |
| `append_audit`, `AuditEntry` | Appends one hash-chained entry to the table `audit_log` (MG-REQ-1054, MG-REQ-1055) |
| `alerts::check`, `alerts::Check`, `alerts::Findings` | One check of alerts: incidents opened and resolved, events sent (MG-REQ-1124.5) |
| `alerts::run_findings`, `alerts::RunFacts` | What the end of a run opens and resolves, from its journal and model graph (MG-REQ-1124.2, MG-REQ-1125.1) |
| `alerts::Incident`, `alerts::Resolved` | An incident found and a key resolved (MG-REQ-1125.2, MG-REQ-1125.3) |
| `alerts::Webhook`, `alerts::AlertWarning` | The webhook of `[alerts]`, resolved by the caller, and the warning `MG-1104` |
| `OpsError` | File, database, journal, secret leak and log value failures |

## Data flow

1. At the start of a command, the caller builds `OpsSettings` from the place of operations,
   the work folder and `project.toml`, calls `recover`, then creates its `Journal` and its `Log`.
2. Every event and ops row is appended to the journal, then printed or acted on.
3. At the end, the caller calls `prepare` with the `run_finished` event it is about to emit:
   the journal and that event are loaded and retention applied, uncommitted.
4. On success, the caller appends `run_finished`, commits, closes the journal and calls
   `clean`. On failure, it keeps the journal, appends the row of `load_incident` and reports
   `MG-1101` (MG-REQ-0277).

5. As a `run` or `backfill` ends, before `run_finished`, the caller appends its entry to the
   audit log with `append_audit`: one transaction reads the last line and appends the canonical
   JSON of the entry with the next `sequence` and `previous`, so that two commands that end at once
   both keep theirs. The audit log never expires.

6. `mergus lineage` reads, for each model, the rows of `lineage` of the newest run of the
   environment that published, recorded its lineage and did not start after the run of the
   current manifest, walks them from the root, and gives each raw table the newest succeeded
   row of `loads` that finished before the run that reads it started. Without operations,
   nothing is created and the root has no edge.

7. As a `run` or `backfill` ends, before `run_finished`, the caller calls `alerts::check`
   with the `run_findings` of its journal. One transaction opens the incidents whose key
   (environment, kind, model, code) is not open and resolves those the run resolves; then,
   with a webhook, the events not yet sent and less than 24 hours old are posted, oldest
   first, as canonical `mergus_alert` documents through the `Network` port, and each one sent
   gets `recipients` `["webhook"]`. The first step is tried again for 10 seconds while
   operations fails. Loading a journal replaces only the rows of `alerts` and `incidents`
   of its own lines.

8. `mergus ui` follows the runs of a project without a lock. A `Follower` opens each journal it
   sees and reads its new lines at each look; a journal stays open after its finalizer deletes it,
   so its last lines are read. A run that started and ended between two looks left only its entry
   in the audit log: `Followed::missed` says so. `Watched` opens operations only
   to read, when its file changed, and closes it at once; a run that ends meanwhile writes it all
   the same.

Rows are inserted with bound parameters, each cast to its column type (`ColumnKind`);
each statement is a `SqlText` whose identifiers `quote_identifier` quoted (MG-REQ-0151).

## Dependencies

- `mergus-ports`: the `Database`, `FileSystem`, `Clock`, `Network` and `Random` ports.
- `mergus-contracts`: the `mergus_run_report` and `mergus_alert` types, its validation and canonical JSON, and the
  canonical JSON of each audit line (MG-REQ-0208).
- `mergus-security`: the `Witness` the journal checks each line with (MG-REQ-0145), and the
  hash chain of the audit log (`next_link`), and the signature of an alert (`sign`).
- `arrow`: the run ids retention reads back.
- `serde_json`, `thiserror`.
