# 0156 · A test that cannot be computed is an error of the project

- Status: accepted
- Date: 2026-12-22
- Amends: 0151

## Context

Issue #872 found that a check whose expression fails on a value, such as a cast of a text that
is not a number, ends with `MG-0902`: the gold storage cannot be used, exit code 3, retryable.
The storage is fine, and every new try fails the same way.

## Decision

- The code is `MG-0808`, exit code 1, not retryable, with the model and DuckDB's message.
- It stops the publication for `warnings` too: Mergus does not know whether the test holds, and
  a warning says that it does not.
- This changes a released code, against the first point of decision 0151. A script that
  retries on exit code 3 retried a failure that could not pass.

## Rejected

- Keep `MG-0902`: it sends the user to look at the disk instead of at the check.
- Count it as a failed test: the count of failing rows it would report does not exist.
