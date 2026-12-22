# 0149 · The Python child knows the processor on Windows

- Status: accepted
- Date: 2026-12-22
- Answers: the failure on Windows of `mg_req_0681_polars_runs_in_managed_environment` in #867

## Context

`polars` 2.2.0 checks the processor when it is imported, and asks Python's `platform.machine()`
for its kind. On Windows, Python 3.13 asks the system through WMI and, when that query fails, reads
`PROCESSOR_ARCHITEW6432` and `PROCESSOR_ARCHITECTURE`. The allowlist of MG-REQ-1003.1 had neither,
so the answer was empty and the import stopped with "unknown feature flag: 'sse3'". In #867 the
same interpreter was imported once and failed a second later, which agrees with a query that
fails only sometimes. The cause was read in the source of both programs, not reproduced here.

## Decision

Both variables join the allowlist. They hold the kind of the processor, such as `AMD64`, and no
secret. Rejected: `POLARS_SKIP_CPU_CHECK`, because it also hides the warning of a processor that
`polars` does not support.
