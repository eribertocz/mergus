# The texts of `mergus-engine-duckdb` (MG-REQ-1318).

engine-duckdb-unrepresentable = table `{ $table }`, column `{ $column }`: { $reason }
engine-duckdb-sql = model `{ $model }`: DuckDB rejected its SQL: { $message }
engine-duckdb-locked = model `{ $model }`: a project text was refused by the locked run session: { $access }
engine-duckdb-boundary = the boundary `{ $path }` is not a readable Arrow IPC file: { $source }
engine-duckdb-scratch = the scratch database `{ $path }` cannot be removed: { $source }
engine-duckdb-hash = a value cannot be displayed for the table hash: { $reason }
engine-duckdb-history-rebuild = the history table `{ $table }` is not rebuilt without `--rebuild-history` and a confirmation
engine-duckdb-history-repeated-key = the input of the history table `{ $table }` has { $count } { $values } of the key `{ $column }` more than once
engine-duckdb-history-by-type = the `by` column `{ $column }` of the history table `{ $table }` is `{ $data_type }`, not DATE, TIMESTAMP or TIMESTAMPTZ
engine-duckdb-history-null-key = the input of the history table `{ $table }` has a NULL in its key column `{ $key }`
engine-duckdb-duck-db-file-not-attached = source { $name } cannot be attached read-only: { $reason }
engine-duckdb-postgres-not-attached = source { $name } cannot be attached read-only: { $reason }
engine-duckdb-catalog-not-attached = { $name } cannot be attached read-only: the database cannot attach it: { $reason }
engine-duckdb-rolled-back = { $error }; the rollback failed too: { $rollback }
engine-duckdb-cancelled = the segment was cancelled
