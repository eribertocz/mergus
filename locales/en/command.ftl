# The texts of `mergus-command`: why a command line is refused (MG-REQ-1318).

command-unknown-command = unknown command `{ $given }`; did you mean `{ $closest }`?
command-unknown-option = unknown option `{ $given }`; did you mean `{ $closest }`?
command-unexpected-argument = unexpected argument `{ $given }`: `{ $command }` takes no more arguments
command-conflicting-options = `{ $first }` and `{ $second }` cannot be used together
command-missing-command = no command given; did you mean `{ $closest }`?
command-missing-value = option `{ $option }` needs a value
command-repeated-option = option `{ $option }` is given more than once
command-invalid-value = `{ $given }` is not a value of `{ $argument }`
command-invalid-limit = `{ $given }` is not a value of `{ $option }`
command-secret-argument = `secret set` takes only the name of the secret; the value is read from standard input
command-not-a-secret-name = `{ $argument }` takes the name of a secret, not the connection that it keeps
command-invalid-reason = the reason of `--reason` must hold text of at most { $limit } characters
command-missing-argument = `{ $command }` needs the argument `{ $argument }`

command-hint-use = Use `{ $closest }`.
command-hint-write-value = Write the value after `{ $option }`.
command-hint-give-once = Give `{ $option }` once.
command-hint-reason = Give `--reason` a text of 1 to { $limit } characters that is not only white space.
command-hint-remove = Remove `{ $given }`.
command-hint-remove-one = Remove `{ $first }` or `{ $second }`.
command-hint-secret = Give only the name, and write the value on standard input.
command-hint-secret-name = Store the connection with `mergus secret set <name>`, which reads it from standard input, and give that name.
command-hint-schema = Name a command, or give `--all`.
command-hint-lineage = Give `--upstream` or `--downstream`.
command-hint-give = Give `{ $argument }`.
command-hint-from-zero = Give an integer from 0, such as `3`.
command-hint-duration = Give a positive integer and `s`, `m` or `h`, such as `30m`.
command-hint-version = Give the number of a version, such as `41`, a date, such as `2026-11-22`, or an RFC 3339 time with an offset, such as `2026-11-22T10:00:00Z`. `mergus versions` lists them.
command-hint-time = Give an RFC 3339 time with an offset, such as `2026-11-22T10:00:00Z`.
command-hint-port = Give a port from 1 to 65535, such as `4173`.
command-hint-base = Give an `https` address, such as `https://mergus.example.com`.
command-hint-positive = Give a positive integer, such as `1000`.
command-summary-add-source = Create a source file that references its connection as a secret.
command-summary-audit = Show the manifest, version, quality and source loads a table had at a time.
command-summary-audit-verify = Verify the hash chains of the audit log and of the manifests of an environment.
command-summary-backfill = Recompute the periods of a model in a date range.
command-summary-backup-verify = Check a copy of the project and its stores made while nothing was running.
command-summary-dev = Watch the project: after each save, check it and show the rows of the saved models; publish nothing.
command-summary-declare = Draft the declaration of a model or a loaded table, or show what one that exists lacks.
command-summary-diff = Compare the current manifests of two environments: models, schema, schema gate, rows, tests and cost.
command-summary-doctor = Show the origin of each setting and where each secret reference resolves, never its value; with `--source`, check the indexes of that source.
command-summary-explain = Explain an error code, or a model and its effective options.
command-summary-fmt = Write every SQL model of the project in its one canonical form.
command-summary-init = Create a project in the current folder.
command-summary-lineage = Show the lineage of a model or a column, with the version each node came from.
command-summary-load = Load the tables of the sources, or those named, without computing any model.
command-summary-ls = List the selected models and why each one is selected.
command-summary-new-model = Create a model file with a minimal example.
command-summary-plan = Write the plan of the selected models; execute nothing.
command-summary-preview = Show the rows of a step of a model, computed in work on all the rows of its inputs; publish nothing.
command-summary-promote = Point `prod` to the current manifest of an environment that writes to the `prod` store.
command-summary-python-install = Create the managed Python environment of the Polars steps, so that later work needs no network.
command-summary-python-remove = Delete the managed Python environment and the downloaded `uv`.
command-summary-python-status = Show the managed Python environment: its path, its versions, its size and the models that need it.
command-summary-rollback = Move an environment back to its previous manifest.
command-summary-run = Compute the selected models, test them and publish their gold tables.
command-summary-run-status = Show how a run goes, or wait for its end.
command-summary-schedule = Run the schedule of an environment: start its runs when data must be fresh or a trigger fires.
command-summary-schedule-pause = Stop starting scheduled runs until `schedule resume`.
command-summary-schedule-resume = Start scheduled runs again after a pause or the emergency brake.
command-summary-schedule-status = Show what the schedule will do next and why.
command-summary-schema = Print the description of a command, or of every command, in JSON.
command-summary-secret-set = Store a secret read from standard input in the keychain.
command-summary-status = Show each table of the current manifest as healthy, warning or failing, with why.
command-summary-test = Try the examples of the selected models on the rows they give; read no table and publish nothing.
command-summary-ui = Serve the interface of the project in a browser until Ctrl-C; whoever opens its address can see and do everything, as you.
command-summary-validate = Check the layout and the configuration of the project.
command-summary-versions = List the versions of the store: when each was written, what for and by whom.
command-summary-why = Explain the last decision about a model: ran, skipped, failed or waiting, and why.
command-purpose-target-env = The environment promoted to.
command-purpose-add-source-name = The name of the source.
command-purpose-new-model-name = The name of the model.
command-purpose-secret-set-name = The name of the secret.
command-purpose-promote-source-env = The environment whose manifest `prod` gets.
command-purpose-rollback-source-env = The environment to move back.
command-purpose-preview-limit = The most rows to show.
command-purpose-ui-env = The environment to show first.
command-purpose-ui-json = Print the address in JSON.
command-purpose-port = The port to listen on, on this computer only; a free one by default.
command-purpose-no-open = Open no browser.
command-purpose-ui-lang = The language to show first.
command-purpose-lang = The language of the text for a person.
command-purpose-manifest = Print the pieces of the interface, for a host; needs `--base`.
command-purpose-base = The `https` address where the host reaches the API.
command-purpose-all = Print every command.
command-purpose-gold = The gold schema to publish the model in.
command-purpose-data = The folder of the data files.
command-purpose-name = The name of the project; the folder's by default.
command-purpose-catalog-secret = The secret with the connection to PostgreSQL, for the catalog; SQLite without it.
command-purpose-files = The folder of what is no table.
command-purpose-encrypted = Whether the data files are encrypted.
command-purpose-py = Write a Polars model.
command-purpose-sql = Write a SQL model, as without it.
command-purpose-argument = An error code, or the name of a model.
command-purpose-command = The name of a command.
command-purpose-check = Fail when a file would change; write nothing.
command-purpose-directory = The folder of the copy.
command-purpose-dry-run = Show what would change; write nothing.
command-purpose-env = The environment to work on.
command-purpose-exclude = The models to leave out of the selection.
command-purpose-force-schema = Publish despite the schema gate; needs `--reason`.
command-purpose-from = The first date to compute, `YYYY-MM-DD`.
command-purpose-from-env = The environment to compare from.
command-purpose-idempotency-key = Run at most once for this key and these arguments.
command-purpose-json = Print events in JSON.
command-purpose-max-parallel = The most steps to run at the same time.
command-purpose-model = The name of the model.
command-purpose-offset = The rows to skip before the first one shown.
command-purpose-project = The folder of the project, instead of the one found from here.
command-purpose-quiet = Show only errors.
command-purpose-reason = Why the schema gate is forced, or why the run goes on without a table.
command-purpose-retries-left = The retries that follow this run.
command-purpose-run-id = The run to show.
command-purpose-selection = The models to select: names, `tag:<tag>`, `path:<path>`; all by default.
command-purpose-source = The source whose indexes to check.
command-purpose-step = The step to show; the last one by default.
command-purpose-timeout = How long to wait, such as `30s`, `10m` or `2h`.
command-purpose-to = The last date to compute, `YYYY-MM-DD`.
command-purpose-to-env = The environment to compare to.
command-purpose-verbose = Add a line per stage.
command-purpose-wait = Wait for the end of the run.
command-purpose-yes = Do not ask for confirmation.
command-purpose-at = The time to audit, with its offset, such as `2026-01-31T23:59:59Z`.
command-purpose-version-at = The version of the store to read, by its number, a date such as `2026-01-31` or a time such as `2026-01-31T10:00:00Z`.
command-purpose-versions-limit = The most versions to list.
command-purpose-versions-table = The table whose versions are listed; without one, those of the whole store.
command-purpose-loaded = A table, such as `raw.orders`, or a connection to load; without one, all of them.
command-purpose-without = A table to go on without in this run: its rows of before are used.
command-purpose-declared = The table, such as `gold.sales`, or the file with its code.
command-purpose-accept = A table whose change, which breaks who reads it, is accepted in this run.
command-purpose-table = The published table, `gold.<schema>.<table>`.
command-purpose-demo = Add a small source and models that run.
command-purpose-downstream = Show what is computed from it.
command-purpose-target = A model, or `<model>.<column>`.
command-purpose-upstream = Show what it is computed from.
command-purpose-max-wall-time = Stop the run after this time, such as `30m` or `2h`.
command-purpose-max-rows-written = Stop the run when it writes more rows.
command-purpose-max-bytes-scanned = Stop the run when it scans more bytes of raw.
command-help-all =
    Usage: { $product } <command> [<arguments>]
    
    Commands:
    { $commands }
    
    Run `{ $product } <command> --help` for the arguments of one, or `{ $product } { $version }` for the version.
command-help-required = { $purpose } Required.
command-help-default = { $purpose } Default: `{ $default }`.
command-value-number = number
command-value-selection = selection
command-value-text = value
command-help-one =
    Usage: { $usage } [<options>]
    
    { $summary }
    
    Options:
    { $options }
command-help-with-arguments =
    Usage: { $usage } [<options>]
    
    { $summary }
    
    Arguments:
    { $arguments }
    
    Options:
    { $options }
command-help-optional = [{ $argument }]
command-help-option = { $name } <{ $value }>
command-summary-catalog-move = Move the catalog and the history of Mergus between SQLite and PostgreSQL; the data stays where it is.
command-summary-catalog-open = Write the lines that open the store in DuckDB and in Python.
command-purpose-catalog-to = The kind of catalog to move to.
command-summary-mv = Give a table another name, in every file that says it and in the store.
command-purpose-mv-table = The table, `<schema>.<table>`.
command-purpose-new-name = The name it takes, `<schema>.<table>`.
command-the-flag = the flag `{ $flag }`
command-the-variable = the variable `{ $name }`
command-file = `{ $file }`
command-the-default = the default
command-not-utf8 = it is not UTF-8
command-problems = { $problems }
command-not-a-table = it is not a table
command-unknown-key = unknown key `{ $key }`; the only key is `{ $only }`
