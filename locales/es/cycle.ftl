# The texts of `mergus-cycle` (MG-REQ-1318).

cycle-never-published = the environment `{ $environment }` never published: it has no current manifest
cycle-unreadable = the environment `{ $environment }` cannot be compared: { $reason }
cycle-shared-store = `{ $path }` line { $line }: raw and gold are behind the same { $key } `{ $value }`; raw and gold must be separate stores, each with its own credentials
cycle-not-prod-store = `{ $environment }` cannot be promoted to `prod`: promotion needs an environment that writes to the `prod` store, such as `staging`
cycle-promote-never-published = the environment `{ $environment }` never published: it has no current manifest
cycle-not-on-branch = the commit `{ $commit }` is not reachable from the branch `{ $branch }`: only a commit of `{ $branch }` is promoted to `prod`
cycle-prod-moved = `prod` moved again during the promotion: its pointer no longer names `{ $expected }`
cycle-promote-unreadable = the `prod` store cannot be used: { $detail }
cycle-shared-table = model `{ $model }` would write the physical table `{ $physical }`, which the current `prod` manifest names; only `prod` writes it
cycle-scratch = the scratch directory cannot be used at `{ $path }`: { $message }
cycle-work = a candidate cannot be used at `{ $path }`: { $message }
cycle-extraction = extraction failed: { $detail }
cycle-raw-snapshot = the snapshot of raw cannot be read: { $detail }
cycle-step = step failed: { $detail }
cycle-limit = { $detail }
cycle-model-time = { $detail }
cycle-no-work = internal error: the plan computes `{ $detail }`, but no work was given for it
cycle-panicked = internal error: the step of `{ $detail }` panicked
cycle-run-id = internal error: the run id `{ $detail }` is not one plain path component
cycle-unordered = internal error: the step of `{ $detail }` reads a step that never finished
cycle-invalid = the project has errors in { $value } file(s)
cycle-invalid-selector = `{ $given }` is not a selector: { $reason }
cycle-unknown-name = { $kind } `{ $given }` does not exist{ $closest }
cycle-no-database = no DuckDB is available: there is no user cache directory for its extensions
cycle-cycle-unreadable = the project cannot be read: { $detail }
cycle-internal = internal error: { $detail }
