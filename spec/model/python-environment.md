---
id: model-python-environment
title: The Python that runs the models
crate: mergus-engine-polars
phase: "0.9"
status: draft
depends_on: [model-steps]
---

# The Python of the models

From phase 0.11 Python belongs to the person, as in Power BI: Mergus asks for it the first time a Python model needs it, and
who writes only SQL never hears of it (MG-REQ-0627). What follows until then is the environment of 0.9 and 0.10.

A user who writes Polars models installs nothing. Mergus brings its own Python and its own
Polars, the same on every machine, and never uses the Python of the machine.

| Situation | What Mergus does |
|---|---|
| First Polars step on a machine | Downloads Python and Polars once, into the user cache |
| Later uses, any project | Uses that environment, with no network |
| The project has no `.py` model any more | Nothing: the environment stays unused until removed |
| New Mergus version | Creates the environment of that version and removes the older ones |
| The environment is deleted | Creates it again the next time a Polars step needs it |

### MG-REQ-0681 · Polars steps run in an environment Mergus creates

The child process of MG-REQ-0679 MUST run in a virtual environment that Mergus creates and
owns. Mergus MUST NOT use a Python found on the search path, or the project's `.venv`:

1. MG-REQ-0681.1: the environment is `mergus/python/<mergus version>/` under the user cache
   directory, shared by every project of the user. Mergus creates it the first time a Polars
   step is planned, run or previewed, and not before.
2. MG-REQ-0681.2: Mergus creates it with `uv`, at the version and SHA-256 recorded in the
   binary for the platform, downloaded from the `uv` release into `mergus/uv/` under the user
   cache directory. A `uv` found on the search path is not used.
3. MG-REQ-0681.3: `uv` installs the Python version and the exact `polars` version recorded
   in the binary, with the hashes recorded for the platform, and nothing else. The machine
   needs no Python. The recorded `polars` is 2.2.0 or later, the first line tested to
   compute by batches and to spill sorts and joins to disk (decision 0128).
4. MG-REQ-0681.4: after it is created, the environment is used with no network. Before each
   use Mergus checks that it reports the recorded Python and `polars` versions; an
   environment that is missing, incomplete or different is created again.
5. MG-REQ-0681.5: when it cannot be created, the step fails with a typed error with the next
   free `MG-06xx` code and exit code 1 that names the host that could not be reached, or the
   file that could not be written, and the cache directory.
6. MG-REQ-0681.6: creating the environment of a version removes the environments of older
   Mergus versions.
7. MG-REQ-0681.7: a project with no Polars step never starts Python, and never creates or
   checks the environment.

- Kind: behavior
- Verify: test `mg_req_0681_polars_runs_in_managed_environment`
- Until: 0.11 (replaced by MG-REQ-0627, decision 0187)
- Decision: 0106
- Depends: MG-REQ-0679

### MG-REQ-0682 · A configured interpreter must match

When `project.toml` sets `[python] interpreter`, Mergus MUST use that interpreter instead
of the managed environment, and MUST refuse it unless its `polars` version equals the
recorded one. The error has the next free `MG-06xx` code and exit code 1, names both
versions, and gives two fixes: install that `polars` version, or remove the key to use the
managed environment.

- Kind: behavior
- Verify: test `mg_req_0682_configured_interpreter_must_match`
- Until: 0.11 (replaced by MG-REQ-0627, decision 0187)
- Decision: 0106

### MG-REQ-0683 · python

`mergus python status`, `mergus python install` and `mergus python remove` MUST show,
create and delete the managed environment:

1. MG-REQ-0683.1: `status` shows whether the environment exists, its path, its Python and
   `polars` versions, its size on disk, and the number of models of the project that have a
   Polars step.
2. MG-REQ-0683.2: `install` creates the environment when it is missing or different
   (MG-REQ-0681.4), so that later work needs no network. It is idempotent.
3. MG-REQ-0683.3: `remove` deletes the environment and the downloaded `uv`. It changes no
   project and no data. When the project has models with a Polars step, it names their
   number and says that the environment is downloaded again when one of them runs. It is
   idempotent.
4. MG-REQ-0683.4: with `--json` each command emits the same content in its
   `run_finished` (MG-REQ-0265).
5. MG-REQ-0683.5: the three commands work without a project too: they use the user cache
   directory, and count 0 models. In a project, `[cache] location` sets the place
   (MG-REQ-1550.2).

- Kind: behavior
- Verify: test `mg_req_0683_python_status_install_remove`
- Until: 0.11 (replaced by MG-REQ-0627, decision 0187)
- Decision: 0106

### MG-REQ-0627 · Python belongs to the person

From phase 0.11 a `.py` model MUST run in the Python that the person chose on that computer. Mergus installs no Python and no
library, and sets no version of a library:

1. MG-REQ-0627.1: nothing is asked when Mergus is installed, nor in a project with no `.py` model. When the first one
   is planned, run or made, Mergus lists the Pythons and the virtual environments it finds (the project's `.venv`, the
   active one, those of the system and of `uv` and conda), each with its version and whether it serves, and takes a path as well. On
   a terminal it asks; without one, and with no choice made, the model fails with the next free `MG-06xx` code and exit code 1,
   which names the command that chooses.
2. MG-REQ-0627.2: the choice is kept on the computer, in the configuration folder of the user, for all the projects or for one,
   and never in a file of the project: a project cannot choose a program (MG-REQ-1068). `MERGUS_PYTHON` goes before
   it, for a server and for CI. The key `[python] interpreter` is an error whose fix is to remove it.
3. MG-REQ-0627.3: a Python serves when its version is in the range that the release declares and is tested with, and a short test, confined
   as MG-REQ-0688 says, passes: `duckdb` and `pyarrow` are there and a small table goes in and comes out equal. What is missing is
   told with the command that installs it in that Python. These two are the only libraries that Mergus itself needs, and
   the list of MG-REQ-0627.1, Settings and the help of the editor say so before anything fails, with the range of versions of Python.
4. MG-REQ-0627.4: the test is done when it is chosen and when its files change, not on each run.
5. MG-REQ-0627.5: each run records the versions of Python and of the libraries the model imported, and its page shows them. They
   are not in the fingerprint: a new version computes nothing again, and `plan` says once that it changed.
6. MG-REQ-0627.6: `mergus python status` gives the one in use, where it was chosen, its version and the models that need
   it, `mergus python list` those found, and `mergus python use <path> [--project]` chooses. Settings has the same under "Python",
   shown only when the project has a `.py` model or one was chosen. `python install` and `python remove` go, and the
   environments that 0.9 and 0.10 made are deleted.

- Kind: behavior
- Verify: test `mg_req_0627_python_of_the_person_runs_the_models`
- Phase: 0.11
- Depends: MG-REQ-0688, MG-REQ-1068
- Decision: 0187
