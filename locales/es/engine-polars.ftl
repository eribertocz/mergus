# The texts of `mergus-engine-polars` (MG-REQ-1318).

engine-polars-step-failed = model `{ $model }`, step `{ $step }`: { $failure }
engine-polars-load-failed = model `{ $model }`, file `{ $file }` did not load: { $kind }: { $message }; fix the file
engine-polars-polars-missing = model `{ $model }`, step `{ $step }`: the Python of the Polars steps cannot import `polars` ({ $kind }: { $message }); run `mergus python install`, or install polars in the interpreter of `[python] interpreter` when it is set
engine-polars-invalid-name = `{ $name }` cannot name a directory inside the run's work directory
engine-polars-child = model `{ $model }`: the Python child failed: { $reason }
engine-polars-cancelled = the model was cancelled
engine-polars-exception = { $kind }: { $message }
engine-polars-not-lazy-frame = it returned a `{ $returned }`, not a LazyFrame
