# The texts of `mergus-runtime` (MG-REQ-1318).

runtime-invalid-name = { $kind } name `{ $name }` is not a lowercase identifier; use `{ $suggestion }`
runtime-name-taken = model name `{ $name }` is taken by `{ $path }`
runtime-file-exists = `{ $path }` already exists
runtime-unwritable = `{ $path }` cannot be written: { $message }
runtime-project-not-found = no `project.toml` in `{ $start }` or in any directory above it
runtime-not-a-project-file = `{ $given }` of `--project-file` is not an existing file named `project.toml`
runtime-unknown-code = error code `{ $given }` does not exist{ $closest }
runtime-invalid-setting = { $origin } sets `max_parallel` to `{ $given }`, which is not an integer from 1
runtime-invalid-user-config = `{ $path }` is not valid: { $message }
runtime-idempotency-conflict = idempotency key `{ $key }` was used with other arguments
runtime-idempotency-claimed = idempotency key `{ $key }` is claimed by a call still running
runtime-port-in-use = another program uses the port { $port }
runtime-no-pieces = this program holds no pieces of the interface, so `ui --manifest` has none to print
runtime-invalid-date = `{ $option }` is `{ $given }`, which is not a date `YYYY-MM-DD`
runtime-inverted-backfill = the backfill ends at `{ $to }`, before it starts at `{ $from }`
runtime-unreadable = the project cannot be read: { $detail }
runtime-internal = internal error: { $detail }
runtime-not-created = the Python environment of the Polars steps could not be created in the cache directory `{ $cache }`: { $error }
runtime-no-cache = the Python environment of the Polars steps could not be created: there is no user cache directory; set `[cache] location` in `project.toml`
runtime-not-installed = the Python environment at `{ $detail }` is not created yet; run `mergus python install`
runtime-mismatch = `[python] interpreter` `{ $interpreter }` has polars { $found }, and Mergus { $version } needs polars { $recorded }; install polars { $recorded } in it, or remove `[python] interpreter` to use the environment Mergus manages
runtime-unusable = `[python] interpreter` `{ $interpreter }` cannot run the Polars steps ({ $detail }); set one with polars { $recorded }, or remove `[python] interpreter` to use the environment Mergus manages
runtime-in-use = another program uses the port
runtime-failed = { $detail }
