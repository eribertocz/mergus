# mergus-engine-polars

Execute Polars steps.

## What it does

- Runs every Polars model at the `subprocess` level, the only one in this build
  (MG-REQ-0635.3): one Python child per model and per call, started with `Python::converse`,
  which confines it before it runs any code (MG-REQ-0688).
- Creates the Python environment of a version of Mergus once, checks it and removes it, with
  `Managed` (MG-REQ-0681, MG-REQ-0683.3).
- Runs the child in the model's own directory, `<work dir>/polars/<model>` (`model_dir`),
  which it creates fresh with a copy of the model file and of the project's `lib`, and deletes
  when the child ends, however it ends (MG-REQ-0679.4). A model name that is not one plain path
  component is refused, so nothing outside the work directory is ever removed. A link of `lib`
  that leads out of it is not copied: the child may not read what it names.
- Gives the caller the child's whole environment (`child_environment`): the allowlisted one
  of `mergus_security::python_command`, with no secret value (MG-REQ-0006). The caller
  passes it to the port that opens the interpreter.
- Imports the copy of the model file, with that of `lib` first on `sys.path`, and calls each
  step once, with one keyword argument per parameter: the LazyFrame of an earlier step, or one
  that reads an input from the pipe (MG-REQ-0679.1). Errors and tracebacks name the files of the
  project.
- Plans a model (`plan_model`): calls its steps with empty LazyFrames of the input schemas and
  returns the schema of the result and the columns of each input the optimized plan reads
  (MG-REQ-0679.2).
- Executes a model (`execute_model`): sends the rows of each `Input` as the child asks for them,
  only the columns its plan reads, and gives the result to the `Output` as it comes. Neither
  process holds an input or the result, and no row is written to a file (MG-REQ-0679.3). An input
  that the plan reads more than once is opened again.
- Fails with `MG-0627` when a step raises an exception, in the call or while the result is
  computed, or does not return a LazyFrame, naming the model, the step, and the exception's
  type and message or the returned type; with `MG-0628` when the model file raises when
  imported or has no function named after a step, naming the model, the file, and the
  exception's type and message (MG-REQ-0679.5); with `MG-0629` when the child
  cannot import `polars`, with the fix `mergus python install`, or to install `polars` in the
  interpreter of `[python] interpreter`; and with `MG-0649` when the machine cannot confine the
  child (MG-REQ-0688.5).
- Registers the model under `__mergus_model__`, so a model file named like another module
  never shadows it, and adds nothing to the model's module: a step stays a plain function that a
  Python test calls with a LazyFrame built by hand, without Mergus (MG-REQ-0619.1).

## What it does not

- It has no `native` or `in_process` level, and no server mode: those come in later phases.
- It does not read or validate the model file, find its steps or their parameters, or plan
  segments: `mergus-project` and `mergus-plan` do.
- It does not confine the child itself: the real `Python` port does, with
  `mergus-confinement`.
- It does not choose the interpreter, create its environment or enable the real ports:
  `mergus-cli` does, with the `PythonInstaller` port and `child_environment`.
- It sets no time limit on a model.
- It prints nothing and keeps no state between calls.
