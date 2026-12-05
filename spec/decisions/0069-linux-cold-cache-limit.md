# 0069 · Sixty minutes for a cold cache on Linux

- Status: accepted
- Date: 2026-12-04
- Context for: MG-REQ-0166, decisions 0029 and 0030

## Context
On 2026-12-03 and 04 the Linux job of `ci` timed out at thirty minutes on `main` and on every
pull request while it compiled bundled DuckDB on a cold cache. The build cache is saved only
by a job that finishes, so the cache never warmed and every later run timed out again.

## Decision
A cold cache may take up to sixty minutes on Linux, as on Windows. macOS keeps thirty. The
warm-cache target of ten minutes does not change.

## Consequences
- The first run after a cache loss finishes and saves the cache. The runs after it are warm
  again.
- `ci-duration` still measures the ten minutes on a warm cache. This limit only stops a job
  that hangs.
- `.github/workflows/ci.yml` is an owner file (MG-REQ-1723): its `timeout-minutes` changes
  in an `impl` issue labelled `owner-authorized`.
- Approved by the maintainer on 2026-12-04.
