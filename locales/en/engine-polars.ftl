# The texts of `mergus-engine-polars` (MG-REQ-1318).

engine-polars-step-failed = model `{ $model }`, step `{ $step }`: { $failure }
engine-polars-load-failed = model `{ $model }`, file `{ $file }` did not load: { $kind }: { $message }; fix the file
engine-polars-polars-missing = model `{ $model }`, step `{ $step }`: the Python of the Polars steps cannot import `polars` ({ $kind }: { $message }); run `mergus python install`, or install polars in the interpreter of `[python] interpreter` when it is set
engine-polars-invalid-name = `{ $name }` cannot name a directory inside the run's work directory
engine-polars-child = model `{ $model }`: the Python child failed: { $reason }
engine-polars-cancelled = the model was cancelled
engine-polars-exception = { $kind }: { $message }
engine-polars-not-lazy-frame = it returned a `{ $returned }`, not a LazyFrame

engine-polars-no-schema = it gave no schema
engine-polars-exchange-stopped = the exchange stopped
engine-polars-exit-code = exit code { $code }
engine-polars-stopped = it stopped with { $code }: { $code2 }
engine-polars-pipe = the pipe of the Python child: { $error }
engine-polars-unknown-frame = it sent an unknown frame
engine-polars-no-input = no input `{ $name }`
engine-polars-schema-changed = its result changed its schema
engine-polars-exchange-failed = its exchange failed: { $reason }
engine-polars-nanoseconds = a time of the result has nanoseconds, which no run carries: use `dt.truncate("1us")` or `cast(pl.String)`
engine-polars-a-signal = a signal
engine-polars-not-created = the Python environment of the Polars steps could not be created in the cache directory `{ $cache }`: { $error }
engine-polars-no-cache = the Python environment of the Polars steps could not be created: there is no user cache directory; set `[cache] location` in `code/project.toml`
engine-polars-not-installed = the Python environment at `{ $detail }` is not created yet; run `mergus python install`
engine-polars-mismatch = `[python] interpreter` `{ $interpreter }` has polars { $found }, and Mergus { $version } needs polars { $recorded }; install polars { $recorded } in it, or remove `[python] interpreter` to use the environment Mergus manages
engine-polars-unusable = `[python] interpreter` `{ $interpreter }` cannot run the Polars steps ({ $detail }); set one with polars { $recorded }, or remove `[python] interpreter` to use the environment Mergus manages
engine-polars-new-environment = the new environment does not work: { $error }
engine-polars-new-versions = the new environment has Python { $python } with polars { $polars }, not the recorded { $recorded_python } and { $recorded_polars }
engine-polars-cancelled-waiting = cancelled while another command used the environment
