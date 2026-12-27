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
cycle-no-work = internal error: the plan computes `{ $detail }`, but no work was given for it
cycle-panicked = internal error: the step of `{ $detail }` panicked
cycle-run-id = internal error: the run id `{ $detail }` is not one plain path component
cycle-unordered = internal error: the step of `{ $detail }` reads a step that never finished
cycle-invalid = the project has errors in { $value } file(s)
cycle-invalid-selector = `{ $given }` is not a selector: { $reason }
cycle-unknown-name = { $kind ->
        [source] source
        [step] step
       *[model] model
    } `{ $given }` does not exist{ terms-did-you-mean }
cycle-no-database = no DuckDB is available: there is no user cache directory for its extensions
cycle-cycle-unreadable = the project cannot be read: { $detail }
cycle-internal = internal error: { $detail }
cycle-limit = the run stopped at its limit `{ $limit }` of { $value } { $unit ->
        [rows] rows
        [bytes] bytes
       *[ms] ms
    }: it reached { $reached } { $unit ->
        [rows] rows
        [bytes] bytes
       *[ms] ms
    }
cycle-model-time = the step of `{ $model }` stopped at its limit `wall_time` of { $value } ms: it reached { $reached } ms
cycle-tree-not-json = the SQL parser returned a tree that is not JSON: { $error }
cycle-type-not-refused = column `{ $column }` of `{ $name }` has type `{ $data_type }`, which no check refused
cycle-model = model `{ $name }`
cycle-quoted = `{ $name }`
cycle-type-not-carried = { $owner }: column `{ $column }` has type `{ $data_type }`, which a run cannot carry
cycle-type-not-held = `{ $path }`: column `{ $name }` of model `{ $model }` has type `{ $data_type }`, which the result of a model cannot have; select { $change }
cycle-no-source = no source `{ $name }`
cycle-source-no-location = source `{ $name }` has no `location`
cycle-source-no-connection = source `{ $name }` has no connection
cycle-source-refused = source `{ $name }`: { $error }
cycle-extracts = this version of Mergus extracts files, PostgreSQL and DuckDB
cycle-no-model = no model `{ $name }`
cycle-no-raw-zone = the project has no raw zone
cycle-not-a-reference = `{ $secret }` is not a secret reference
cycle-read-in-place = `{ $path }` reads `{ $input }`, which raw does not hold: its source is read in place
cycle-no-python-located = `{ $path }` is a Polars step, but no Python was located
cycle-no-raw-columns = raw has no columns of `{ $name }`, which a step reads
cycle-no-step-in = `{ $path }` has no step `{ $name }`
cycle-no-value = `{ $path }`: no value of `{ $name }`
cycle-cloud-gold = the manifests of a `cloud` gold cannot be read by this release
cycle-schema-not-json = its `catalog_schema` document is not JSON: { $error }
cycle-not-a-snapshot = the pinned snapshot `{ $snapshot }` of `{ $table }` is not a DuckLake snapshot
cycle-of = `{ $name }`: { $error }
cycle-no-count = `{ $table }` returned no count
cycle-gold-not-attached = the gold is not attached
cycle-not-stored = its result cannot be stored in `intermediate.{ $table }`: { $message }
cycle-clock = the clock is out of range
cycle-computed-too = `{ $model }` is computed too: `{ $reader }` needs it and it has no current result
cycle-not-selected = model `{ $model }` is published and not selected, and there is no result at hand with its current fingerprint; `{ $reader }` needs it: select it too, with `+{ $reader }`
cycle-result-of = the result of model `{ $model }`: { $error }
cycle-its-tree-not-json = its tree is not JSON: { $error }
cycle-no-python = no Python
cycle-model-step = model `{ $model }`, step `{ $step }`: { $message }
cycle-step-of = model `{ $model }`, step `{ $step }`
cycle-never-loaded = { $reads }: `{ $input }` was never loaded, and a preview loads nothing; run `mergus run { $model }` first
cycle-no-step = no step `{ $name }`
cycle-prod-no-gold = `prod` has no gold
cycle-mixed-run = the run reuses the `prod` entries of { $reused } and computes { $computed }; until phase 0.13 such a run publishes nothing: its results stay as candidates in work
cycle-no-entry = the manifest has no entry for `{ $model }`
cycle-no-pin = `{ $name }` has no pinned snapshot
cycle-no-result = no result for `{ $name }`
cycle-not-written = it was not written
cycle-rows-first = it has rows before its schema
cycle-model-input = model `{ $model }`, input `{ $input }`: { $message }
cycle-already-running = `the run is already running` already exists or changed since it was read
cycle-select-every = no selection: every model
cycle-select-no-model = it names no model
cycle-select-plus = `+` comes only first or last
cycle-select-no-value = the method has no value
cycle-select-methods = the methods are `tag:`, `source:` and `path:`
cycle-select-upstream = upstream of `{ $name }`
cycle-select-downstream = downstream of `{ $name }`
cycle-select-named = named
cycle-select-tag = has tag `{ $tag }`
cycle-select-source = reads source `{ $source }`
cycle-select-path = is under `{ $path }`
cycle-select-changed = changed: no result of `prod` is available
cycle-not-utf8 = it is not UTF-8
cycle-no-python-reads = no Python reads the steps of `{ $path }`
cycle-use = Use `{ $closest }`.
cycle-hint-unique = Rename one of the two files so that every model name is unique.
cycle-hint-rename = Rename it to the valid name the message suggests.
cycle-hint-secret = Store the value in a secret backend and reference it as `{"{"} secret = "<name>" {"}"}`.
cycle-hint-run = Run `{ $command }`.
cycle-bring-back = Bring the whole folder of the { $zone } store to `{ $folder }` again.
cycle-put-back = Put the data of the { $zone } store back in `{ $remembered }`.
cycle-store-refused = the { $zone } store `{ $location }` cannot be used: { $error }
