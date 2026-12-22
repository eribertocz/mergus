# mergus-confinement

Start a child process confined by the operating system.

## What it does

- `spawn` starts a `Command` whose child opens no network connection, starts no other process,
  writes only in its working directory, and reads only that directory, the paths it is given and
  what the system gives every program to start (MG-REQ-0688). It needs no administrator.
- `check` says whether this machine can do that, without starting a child (MG-REQ-0688.5).
- Uses one mechanism per system: Landlock and seccomp on Linux, `sandbox-exec` on macOS, an
  AppContainer on Windows (decision 0153).
- Removes what confining a child left in the system when the child ends, and what a crash left
  the next time a child starts (MG-REQ-0688.8).

## What it does not

- It never starts a child it could not confine: every failure comes before the program runs.
- It knows nothing of Python or of Polars: `mergus-ports` does, the only crate that may depend on
  this one (MG-REQ-0126.2).
- It does not create or delete the working directory of the child.
- It does not change the permissions of a path it is not told Mergus created (MG-REQ-0688.7).
- It does not limit memory, processor time or disk.
- It hides contents, not names: on Linux and macOS a child can ask whether a path exists, its size
  and its times.
