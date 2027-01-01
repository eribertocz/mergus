# The texts of `mergus-cli` (MG-REQ-1318).
cli-warning = warning
cli-error = error
cli-why = why: { $why }
cli-fix = fix: { $fix }
cli-more = more: { $command }
cli-standard-output = standard output
cli-standard-error = standard error
cli-stage = stage { $number }: { $milliseconds } ms
cli-output-not-written = the output cannot be written: { $error }
cli-row = { $parts }
cli-none = none
cli-never = never
cli-copy-whole = The copy in { $directory } is complete and can be read.
cli-ran = run: { $computed } computed, { $skipped } skipped; nothing was published, the results are kept for the next run
cli-ran-unchanged = run: 0 computed, { $skipped } skipped; nothing changed, nothing was written
cli-ran-published = run: { $computed } computed, { $skipped } skipped; published the manifest { $manifest }
cli-loaded = load: loaded { $tables }
cli-would-load = load: would load { $tables }; nothing was changed
cli-loaded-none = load: the project has no table to load
cli-promoted = promote: the `{ $environment }` manifest { $source } is now the `prod` manifest { $manifest }, pointing to { $tables } tables
cli-would-promote = promote: `prod` would point to the { $tables } tables of the `{ $environment }` manifest { $source }; nothing was changed
cli-audit-entries = audit: { $count ->
        [one] 1 entry
       *[other] { $count } entries
    }
cli-audit-manifests = manifests { $environment }: { $count ->
        [one] 1 manifest
       *[other] { $count } manifests
    }
cli-schedule-paused = the schedule of `{ $environment }` is paused
cli-schedule-resumed = the schedule of `{ $environment }` is resumed
cli-setting = { $name }: { $value } ({ $origin })
cli-secret = { $name }: { $origin ->
        [environment] environment { $key }
        [keychain] keychain { $key }
        [file] file { $key }
        [missing] missing
       *[other] { $origin }
    }
cli-python-removed = { $count ->
        [one] 1 model has a Polars step: the environment is downloaded again when it runs
       *[other] { $count } models have a Polars step: the environment is downloaded again when one of them runs
    }
cli-python-installed = environment: installed
cli-python-not-installed = environment: not installed
cli-python-path = path: { $path }
cli-python-version = python: { $version }
cli-polars-version = polars: { $version }
cli-python-size = size: { $bytes } bytes
cli-python-models = models with a Polars step: { $count }
cli-next-steps = Next steps:
cli-would-roll-back = rollback: `{ $environment }` would withdraw the manifest { $withdrawn } and point to the manifest { $current }, published at { $published_at }; nothing was changed
cli-rolled-back = rollback: `{ $environment }` withdrew the manifest { $withdrawn } and points to the manifest { $current }, published at { $published_at }
cli-run = Run: { $run_id }
cli-run-status = Status: { $status }
cli-run-step = Step: { $model } ({ $id })
cli-run-exit-code = Exit code: { $code }
cli-run-timed-out = Timed out
cli-at-manifest = manifest { $manifest }  published { $published_at }
cli-at-withdrawn = withdrawn later
cli-at-table = table { $table }  physical { $physical }
cli-at-freshness = freshness
cli-at-quality = quality
cli-at-health = health
cli-at-no-tests = tests: not retained
cli-at-no-loads = loads: not retained
cli-at-test = test { $test }
cli-at-load = load { $table }
cli-diff-models = Models
cli-diff-schema = Schema
cli-diff-schema-gate = Schema gate
cli-diff-rows = Rows
cli-diff-tests = Tests
cli-diff-cost = Cost
cli-diff-from = from  { $hash }
cli-diff-to = to  { $hash }
cli-diff-hashes-differ = the model hashes differ
cli-diff-hashes-equal = the model hashes are equal
cli-diff-shared = shared { $shared }, others { $others }, recomputing the others took { $duration } ms
cli-diff-row-count = { $count } rows
cli-model = model: { $model }
cli-model-identifier = identifier: { $identifier }
cli-model-file = file: { $file }
cli-model-inputs = inputs: { $inputs }
cli-model-read-by = read by: { $models }
cli-model-options = options:
cli-model-option = { $indent }{ $name } = { $value }
cli-option-list = [{ $values }]
cli-value-from = { $value } ({ $origin })
cli-origin-convention = convention
cli-origin-default = default
cli-load = load { $run_id }
cli-load-finished = load { $run_id } finished { $finished_at }
cli-load-rows = load { $run_id }, { $rows } rows
cli-load-finished-rows = load { $run_id } finished { $finished_at }, { $rows } rows
cli-note = ({ $note })
cli-selected = { $model }: { $reasons }
cli-plan = plan { $id }: { $file }
cli-plan-extracted-first = { $model }: a run extracts its sources first and may compute it
cli-plan-stale = stale upstream: { $model }; include it with `{ $include }`
cli-plan-raw-off = source { $source }: raw = false
cli-plan-raw-retention = raw retention: { $retention }
cli-preview = model `{ $model }`, step `{ $step }`: { $rows } row(s)
cli-preview-at = on version { $number } of the store, of { $at }
cli-version = { $number }  { $at }  { $reason }  by { $by }, run { $run }
cli-version-elsewhere = { $number }  { $at }  written by another program
cli-version-elsewhere-by = { $number }  { $at }  written by another program, by { $by }
cli-versions-none = No version of the store.
cli-preview-no-row = no row shown after { $offset }
cli-preview-rows = rows { $first } to { $last }
cli-schedule-trigger = trigger { $name } ({ $kind }): next { $next }, last fired { $last }
cli-schedule-table = table { $model } (fresh { $fresh }): age { $age }, due at { $due_at }
cli-scheduler-running = scheduler: running
cli-scheduler-not-running = scheduler: not running
cli-schedule-is-paused = paused: { $reason }
cli-schedule-not-paused = paused: no
cli-schedule-failed-runs = failed runs: { $count }
cli-schedule-lease = lease: `{ $command }` run { $run_id } on `{ $host }` until { $until }
cli-schedule-run = run in progress: { $run_id }
cli-schedule-pending = pending since { $since }: { $reasons }
cli-schedule-pending-loads = loads pending: { $names }
cli-schedule-retry = retry at { $at }, { $left } left
cli-health = { $state }
cli-older = `{ $table }` is of { $date }
cli-lineage-none = no lineage: { $cause }
cli-lineage-partial = partial lineage: { $cause }
cli-missing = raw is not complete: `{ $table }` { $days ->
    [0] fails since today
    [one] has failed for 1 day
   *[other] has failed for { $days } days
    }
cli-missing-code = raw is not complete: `{ $table }` { $days ->
    [0] fails since today
    [one] has failed for 1 day
   *[other] has failed for { $days } days
    } ({ $code })
cli-raw-of = the reports show the data of { $date }
cli-plan-unchanged = nothing changed: no model is to be computed
cli-why-decision = decision: { $decision }
cli-why-unchanged = nothing changed: its result is that of its inputs and its code
cli-why-run = run: { $run_id }
cli-why-reasons = reasons: { $reasons }
cli-why-changed = changed inputs: { $inputs }
cli-why-error = error: { $code }
cli-why-held = held by: { $by }
cli-why-due = due at: { $at }
cli-why-fresh = fresh: { $fresh }
cli-why-age = age: { $age }
cli-why-data = data as of: { $at }
cli-why-source = source { $source }.{ $table }: loaded at { $loaded_at }, watermark after { $watermark }
cli-catalog-stays = The catalog of this project is of that kind already.
cli-former-catalog = The former one is kept as { $place }. Mergus does not read it; delete it when you want.
cli-catalog-moved = The project uses the new catalog. Run `mergus run` to write its place in the published documents, and restart `mergus schedule` and `mergus ui` if they are open.
cli-store-of-a-server = Each reader connects with the user of its own: set PGUSER and PGPASSWORD, or use a password file.
cli-table-renamed = `{ $from }` is `{ $to }`
cli-example-met = `{ $model }`, example `{ $name }`: met
cli-example-not-met = `{ $model }`, example `{ $name }`: not met
cli-examples = { $met } of { $all } examples met
cli-declared = declare: written
cli-declared-nothing = declare: the declaration says all that is known; nothing was changed
