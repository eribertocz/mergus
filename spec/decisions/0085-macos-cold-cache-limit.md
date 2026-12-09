# 0085 · Sixty minutes for a cold cache on macOS

- Status: accepted
- Date: 2026-12-08
- Context for: MG-REQ-0166, decisions 0029, 0030 and 0069

## Context
On 2026-12-08 the macOS job of `ci` was cancelled at thirty minutes twice on pull request
#544, which changes `Cargo.lock` (a `serde` upgrade that every crate uses). On a cold cache
the job built for 22 minutes, ran the tests, and was stopped while it built the next check.
The build cache is saved only by a job that finishes, so the cache never warms: decision 0069
met the same trap on Linux. Once #544 merges, the macOS job of `main` and of every later pull
request starts cold too and times out the same way.

## Decision
A cold cache may take up to sixty minutes on macOS, as on Linux and Windows. The warm-cache
target of ten minutes does not change.

## Consequences
- The first run after a cache loss finishes and saves the cache. The runs after it are warm
  again.
- `ci-duration` still measures the ten minutes on a warm cache. This limit only stops a job
  that hangs.
- `.github/workflows/ci.yml` is an owner file (MG-REQ-1723): its `timeout-minutes` changes
  in an `impl` issue labelled `owner-authorized`.
- macOS minutes cost more than Linux minutes; the longer limit is spent only on a cold cache.
