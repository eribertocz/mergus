# 0166 · Two hours for a cold cache on macOS and Windows

- Status: accepted
- Date: 2026-12-23
- Context for: MG-REQ-0166, decisions 0030, 0069 and 0085

## Context
Issue #897 adds DuckDB's time zones, so bundled DuckDB is built again. On Windows that takes 28
minutes, and `clippy` and `missing-docs` each built it: the job was cancelled at sixty minutes
before its first test. #905 makes `missing-docs` use the build of `clippy`. On `main` the job
also runs the simulation and took 33 to 56 minutes on a warm cache in the last day, so with a
cold one it can still pass sixty. The build cache is saved only by a job of `main` that
finishes: one that is cancelled leaves every later run cold too, as in decision 0069.

## Decision
The jobs of macOS and Windows may take up to one hundred and twenty minutes on a cold cache.
Linux keeps sixty: it runs the same steps as parallel parts. The targets on a warm cache do not
change.

## Consequences
- `.github/workflows/ci.yml` is an owner file (MG-REQ-1723): its `timeout-minutes` changes in an
  `impl` issue that the owner labels `owner-authorized`.
- Approved by the maintainer on 2026-12-23.
