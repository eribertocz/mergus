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
