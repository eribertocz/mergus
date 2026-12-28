# The texts of `mergus-load` (MG-REQ-1318).

load-changed = file `{ $file }` of table `{ $table }` changed while it was read; nothing of it was loaded, and the next run reads it again
load-incompatible = column `{ $column }` of file `{ $file }` is { $file_type }, which raw column `{ $column }` of type { $raw_type } cannot take without loss
load-no-pii-key = a `[pii]` decision pseudonymizes, and the secret `{ "{" } secret = "pii_key" { "}" }` was not resolved; run `mergus secret set pii_key`
load-missing-pii-column = `[pii]` key `{ $table }.{ $column }` of source `{ $source_name }` names column `{ $column }`, which file `{ $file }` of table `{ $table }` does not have
load-not-files = table `{ $table }` of source `{ $source_name }` is not a table of a files source
load-cancelled = the load was cancelled
load-required-column = table { $source_name }.{ $table }: column { $column } looks personal ({ $kind }), but it is the table's { $role } and cannot be held; add one of these lines under [pii] in sources/{ $source_name }.toml:
    "{ $table }.{ $column }" = { "{" } allow = true, reason = "<why>" { "}" }
    "{ $table }.{ $column }" = { "{" } none = true, reason = "<why>" { "}" }
load-no-zone = the plan reads raw tables or seeds, and `project.toml` declares no `[{ $detail }]`
load-no-store = model `{ $detail }` has `materialize = true`, which stores it in raw, and `project.toml` declares no `[raw]`
load-load-cancelled = the load was cancelled
load-load-no-pii-key = a `[pii]` decision pseudonymizes, and the secret `{ "{" } secret = "pii_key" { "}" }` was not resolved; run `mergus secret set pii_key`
load-load-missing-pii-column = `[pii]` key `{ $table }.{ $column }` of source `{ $source_name }` names column `{ $column }`, which table `{ $table }` does not have in the source
load-catalog-inside-project = the { $zone } catalog `{ $path }` lies inside the project folder; it holds the encryption keys of { $zone }, so place it in a directory outside the project, such as `{ $suggestion }`
load-unencrypted-catalog = the { $zone } catalog `{ $catalog }` is not encrypted; Mergus never writes { $zone } unencrypted
load-repeated-key = table `{ $table }` of source `{ $source_name }` returned the key `{ $key }` twice; nothing was written to raw
load-missing-connection = the { $zone } catalog `{ $secret }` was opened without the value of its secret
load-unverified-tls = the { $zone } catalog `{ $secret }` cannot be attached: { $error }
load-rows = the rows of table `{ $table }` cannot be written to raw: { $error }
load-storage = raw storage failed: { $error }
load-registry = the load registry `ops.loads` failed: { $error }
load-unclassified-pii = internal error: { $invariant } does not hold: table { $source_name }.{ $table }: column { $column } looks personal or was not checked, has no `[pii]` decision, and was about to be written to raw; it was not written
load-no-duckdb-text = DuckDB returned no text for `{ $column }`
load-no-duckdb-schema = DuckDB gave no schema
load-not-a-type = `{ $data_type }` is not a DuckDB type
load-rounded = column `{ $raw }` holds whole numbers of more than 15 digits, which Excel had already rounded: { $cells }
load-became-text = column `{ $raw }` is VARCHAR, because these cells are not { $kind } as the others: { $odd }
load-held-column = table { $source_name }.{ $table }: column { $column } looks personal ({ $kind }) and was not loaded; add one of these lines under [pii] in sources/{ $source_name }.toml:
    "{ $table }.{ $column }" = "block"
    "{ $table }.{ $column }" = "pseudonymize"
    "{ $table }.{ $column }" = {"{"} allow = true, reason = "<why>" {"}"}
    "{ $table }.{ $column }" = {"{"} none = true, reason = "<why>" {"}"}
load-passed-column = table { $source_name }.{ $table }: new column { $column } passed the PII detector
load-role-key = key
load-role-incremental = incremental column
load-role-deletes = deletes column
load-source-not-attached = internal error: source `{ $source_name }` is not attached
load-stores-released = internal error: the stores of the run are released
load-raw-not-attached = the raw catalog `{ $catalog }` cannot be attached read-only: { $kind }
load-raw-not-read = the raw catalog `{ $catalog }` cannot be read: { $kind }
load-attach-not-found = it was not found
load-attach-no-extension = its DuckDB extension is unavailable
load-attach-not-encrypted = it is not encrypted
load-attach-no-connection = the connection failed
load-seed-line = seed `{ $name }` ({ $path }), line { $line }: { $reason }
load-seed = seed `{ $name }` ({ $path }): { $reason }
load-not-utf8 = the file is not UTF-8 text
load-record-width = the record has { $values } values, and the seed declares { $width } columns
load-no-seed-batch = DuckDB returned no batch for the seed
load-quote-open = a quoted value is never closed
load-lacks-columns = { $file }: has no column `{ $columns }`; its rows hold NULL there
load-unread-sheet = { $file }: sheet `{ $sheet }` holds a table that nothing reads; to add it to `{ $table }`, set `sheet = { $line }`
load-ops-table = ops table `{ $table }`
load-source-undeclared = source `{ $name }` is not declared
load-no-ops-zone = the project has no ops zone
