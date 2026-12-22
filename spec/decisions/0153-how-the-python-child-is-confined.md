# 0153 · How the Python child is confined on each system

- Status: accepted
- Date: 2026-12-22
- Amends: 0128

## Context

Decision 0128 left the mechanism of each platform to the implementation. Issue #800 found that
the one of Windows needs `unsafe` calls, and that letting the child read the project's files
there means changing their permissions.

## Decision

- Linux: Landlock for files, seccomp for the network and new processes. macOS: `sandbox-exec`.
  Windows: an AppContainer with no capability, so with no network, and the process policy that
  forbids children.
- One new crate, `mergus-confinement`, holds the calls to the operating system behind a safe
  function, each `unsafe` block with its reason and test (MG-REQ-0170). It may use `landlock`,
  `windows-sys` and `libc`; the seccomp filter is short and written in the crate.
- The model file and `lib` are copied into the child's working directory on every system. The
  child then never sees the project, no permission of a user's file changes, and every system
  behaves alike.

## Rejected

- No Polars on Windows in 0.9, which MG-REQ-0688.5 would allow: a user of 0.8 would lose models.
- Third-party AppContainer crates, in the place where a defect costs most: Mergus would answer
  for code it has not reviewed. None was read.
- `seccompiler`: no release since March 2025 (MG-REQ-0185).
- Granting the child access to the project's files: a changed permission outlives a crash.

## Consequences

- Checked on 2026-12-22 against the documentation of Microsoft and of Linux, not by running it.
  That a standard user may create the AppContainer, and that `127.0.0.1` is closed to it, are
  not stated there. The issue proves on each system that a denied read, connection (`127.0.0.1`
  included) and process fail without an administrator; one that does not is a `spec-defect`.
