# mergus-engine-polars architecture

## Main types

| Item | Role |
|---|---|
| `Model`, `Step`, `Parameter`, `Source` | A model: its file, the project's `lib`, and its steps, each with what its parameters read, another step or an input |
| `plan_model`, `Planned` | Calls the steps with empty LazyFrames; the schema of the result and the columns read of each input (MG-REQ-0679.2) |
| `execute_model` | Streams the inputs to the child and its result back (MG-REQ-0679.3) |
| `Input`, `Rows` | An input: its schema, and its rows from the first one each time it is read |
| `Output` | Where the result goes: its schema, then its batches |
| `model_dir` | The working directory of a model under the run's work directory |
| `child_environment` | The allowlisted environment of the Python child (MG-REQ-0006) |
| `PolarsError`, `StepFailure` | `StepFailed` (`MG-0627`), `LoadFailed` (`MG-0628`), `PolarsMissing` (`MG-0629`), `Child`, `InvalidName`, `Cancelled` or a `PortError` |

| File | Role |
|---|---|
| `src/model.rs` | The model, its directory and the copies in it |
| `src/child.rs` | The child of a model, and what its report becomes |
| `src/exchange.rs` | What Mergus and the child say to each other |
| `src/frames.rs` | The frames of the pipes, and the Arrow streams in them |
| `src/child.py` | The program of the child |

## Data flow

```
plan_model / execute_model
  ─► model_dir: created fresh, with model.py and lib/   (MG-REQ-0679.4)
  ─► Python::converse(src/child.py, model_dir): a confined child   (MG-REQ-0688)
       Mergus ─► J job: mode, names of the files, steps    ─► I schema of each input
       child: import polars ─► import model.py ─► step(**frames), each step once
              ─► R schema of the result
              ─► plan:    the columns of each input in the optimized plan
              ─► execute: N next rows of a reading ─► Mergus: B batch, or E at the end
                          C ends a reading early
                          R a part of the result ─► Output::write
              ─► S report: ok, exception, not_lazy_frame, load_failed or no_polars
  ─► model_dir deleted
  ─► S ─► PolarsError, or Planned
```

A frame is one byte that names it, eight that give its length, and its body; `child.py` says
what each body is. The child asks, and Mergus only answers, so neither waits for the other with a
full pipe. An input is a Python source of Polars (`register_io_source`): Polars calls it with the
columns its optimizer kept, from its own threads, so a question and its answer are under one
lock. Its predicate is applied in the child.

The columns of a plan come from the Python sources of the optimized plan, and from what a step
computed itself with `collect`. In a run, the child asks for the columns of the plan of that run.

The child keeps its two pipes for itself: what the user's code prints goes to standard error, and
its standard input is empty. A child that stops without a report is `PolarsError::Child`, with its
exit code and standard error; so is one that says something else than above. What it says is data
of the user's code: a length is never trusted with memory, and a damaged Arrow stream is an error
(MG-REQ-0158).

The result has no dictionary: each batch of a categorical column has its own, and an Arrow file
holds one per column, so `frames.rs` replaces it with its values, in the plan too.

The model is registered in `sys.modules` under `__mergus_model__`, a key no import can name,
so a model file named like a module of the standard library or of `lib` never shadows it.
Its code is compiled with the name of the project's file, so tracebacks name that one. Every
exception, `BaseException` included (`SystemExit`, `KeyboardInterrupt`), becomes a report.

`model_dir` accepts a model name only when it is exactly one plain path component, so only a
directory under the run's work directory is removed.

## Limits and caller duties

- The port that opens the interpreter carries the child's environment. The caller builds one per
  run, with `child_environment`.
- Nothing bounds the time or the memory of the child here; the caller's cancel token kills it.

## Dependencies

- `mergus-ports`: the `Python` and `FileSystem` ports.
- `mergus-security`: `python_command`, the allowlisted environment of the child.
- `arrow` (feature `ipc`): writes and reads the Arrow streams of the pipes.
- `serde`, `serde_json`: the job, the questions and the report of the child.
- `thiserror`: derives `PolarsError` and `StepFailure`.
- Tests: the real ports (`real`), `mergus-sim`'s `SimEnvironment`, `SimFileSystem` and
  `SimPython`; most need a Python with `polars`, and the contract tests use a simulated child.
