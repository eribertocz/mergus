# The texts of `mergus-ops` (MG-REQ-1318).

ops-file = `{ $path }` cannot be used: { $source }
ops-database = the ops database `{ $path }` cannot be written: { $source }
ops-older = the ops database `{ $path }` is of the state version { $found }, older than the state version { $binary } of this binary: this version does not read it; move `{ $path }` away to begin again. No table of the store is touched
ops-newer = the ops database `{ $path }` is of the state version { $found }, newer than the state version { $binary } of this binary; use a newer binary, or move `{ $path }` away to begin again. No table of the store is touched
ops-journal = line { $line } of the journal `{ $path }` is invalid: { $reason }
ops-log-value = the log { $what } `{ $value }` does not match its form

ops-the-audit-log = the audit log `{ $path }`
ops-too-large = it is too large
ops-entry-not-an-object = a manifest entry is not an object
ops-the-journal = the journal `{ $path }`
ops-unknown-kind = its `kind` is not a known kind
ops-data-not-an-object = its `data` is not an object
ops-no-run-id = its `data` has no `run_id`
ops-other-run = its `run_id` is not the run of the journal
ops-no-run = the journal names no run
ops-no-run-started = the journal has no `run_started` event
ops-row-of-other-run = a row of `ops.{ $table }` names another run
ops-row-not-valid = a row of `ops.{ $table }` has no valid `{ $column }`
ops-no-run-finished = the journal has no `run_finished` event
ops-no-actor = its `run_started` names no actor (MG-REQ-1108)
ops-no-cause = the run published nothing and names no cause
ops-no-current-database = no current database
ops-alert-not-sent-to = an alert could not be sent to `{ $host }`: { $reason }
ops-alert-not-sent = an alert could not be sent: { $reason }

ops-inputs-last-checked = inputs last checked { $checked_at }, older than { $fresh }
ops-tests-warned = { $warned } tests warned
ops-last-run-failed = last run { $run_id } failed
ops-last-run-failed-with = last run { $run_id } failed: { $code }
ops-no-polars-columns = column lineage not available for Polars steps
