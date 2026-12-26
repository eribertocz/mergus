---
id: architecture-testing
title: Test levels, simulator, differential tests and traceability
crate: mergus-sim
phase: "0.1"
status: draft
depends_on: [architecture-invariants]
---

# Testing

## 1. Levels

| Level | Covers | Tool | Runs |
|---|---|---|---|
| Unit and property | Planner, fingerprints, tokens, hashes, parsers | proptest | Every PR |
| Snapshot | Plans, errors, catalog, manifests, CLI output and events | insta | Every PR |
| SQL logic | Transformations end to end through the public interface | sqllogictest-rs | Every PR |
| Contract | Every emitted JSON against its schema and against Menura | Menura CLI | Every PR |
| Differential | The pairs of section 3 | proptest + testkit | PR sample, nightly full |
| Mutation | That tests really check | cargo-mutants | PR on diff, nightly full |
| Simulation | Invariants under faults | mergus-sim | PR 1,000 seeds, continuous |
| End to end | Real binary, PostgreSQL, S3-compatible storage, DuckLake catalogs | nextest + containers | Nightly, release |
| Python | `mergus` package and Polars steps | pytest | Every PR |
| Fuzzing | TOML files, selectors, JSON input | cargo-fuzz | Nightly |
| Performance | Benchmarks and the targets of `cli/performance.md` | divan + CodSpeed | Every PR |

Runner: `cargo nextest`. From phase 0.9 each level is a rule with a check
(`architecture/test-levels.md`).

### MG-REQ-0160 · Flaky tests are quarantined

A test that fails intermittently MUST be quarantined the same day with an issue. Silent
retries MUST NOT be used.

- Kind: process
- Verify: review `flaky-quarantine`

## 2. Simulator

`mergus-sim` runs the real runtime with simulated ports, in one process, driven by a seed.

### MG-REQ-0161 · Faults the simulator injects

The simulator MUST be able to inject: process crash at any step, including between two
writes; object-store errors, latency, partial responses and lost writes; DuckLake catalog
errors; sources that change, fail or return partial data mid-extraction; clock jumps and
skew; concurrent writers and readers; simultaneous triggers.

- Kind: behavior
- Verify: test `mg_req_0161_simulator_injects_every_fault`
- Phase: 0.5

### MG-REQ-0162 · Exact replay and shrinking

`mergus-sim --seed <n> --commit <sha>` MUST replay a failure step by step, and the simulator
MUST shrink a failing case to a minimal one that still fails.

- Kind: behavior
- Verify: test `mg_req_0162_seed_replays_and_shrinks`

### MG-REQ-0163 · Accelerated time

Simulated time MUST advance without waiting, so that hours of schedules, retries and
retention run in seconds.

- Kind: behavior
- Verify: test `mg_req_0163_simulated_time_is_accelerated`

### MG-REQ-0198 · Invariants run under the simulator

Every invariant due by the current phase MUST be checked under `mergus-sim`:

1. MG-REQ-0198.1: on every pull request, over 1,000 seeds, each seed choosing where the crash
   faults the invariant needs fall (MG-REQ-0161), with simulated time (MG-REQ-0163), inside
   the ten minutes of MG-REQ-0166;
2. MG-REQ-0198.2: before every release, in a campaign of 24 hours of simulation with new
   seeds on the head of the release branch `release/<version>`, the commit the tag will name,
   run by a workflow started by hand that chains jobs of at most six hours; the workflow
   refuses any other branch, its successful run on that commit is the evidence of the
   Invariants gate, and a later push to the branch needs a new campaign;
3. MG-REQ-0198.3: a failing seed fails the run and is reported with the command that replays
   it (MG-REQ-0162).

- Kind: process
- Verify: check `simulation`
- Phase: 0.3
- Decision: 0050, 0077

### MG-REQ-0118 · Simulated storage is volatile until synced

The simulated file system and object store MUST model durability, not only failure:

1. MG-REQ-0118.1: written bytes stay volatile until a sync of the file, or a completed put;
   a rename or a new file stays volatile until a sync of its directory;
2. MG-REQ-0118.2: a crash drops volatile state, and may keep any prefix of the last write to
   a file (a torn write);
3. MG-REQ-0118.3: any write may fail with a full disk.

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_0118_simulated_storage_loses_unsynced_writes`
- Decision: 0123

### MG-REQ-0119 · Crash points are enumerated

Each simulated scenario MUST list its crash points: every port call that writes, that is
`write`, `rename`, `sync`, `create_dir_all`, `remove_*` and `lock` of the file system, `put`,
`put_if` and `delete` of the object store, and `execute`, `append_arrow` and `commit` of the
database. Over the
1,000 seeds of a pull request each point of each scenario is reached at least once, chosen
from that list and not from a fixed modulus, and the run reports how many points it reached.

- Kind: process
- Phase: 0.9
- Verify: check `simulation`
- Decision: 0123

### MG-REQ-0127 · Every fault class is used

Each fault class of MG-REQ-0161 MUST be injected by at least one runtime scenario, and one
scenario MUST combine crashes with concurrent writers. The fault classes are one enum of
`mergus-sim`, whose variants a test compares with the list of MG-REQ-0161. The `simulation`
check fails on a fault class no scenario injects.

- Kind: process
- Phase: 0.9
- Verify: check `simulation`
- Decision: 0123

### MG-REQ-0128 · Gold is simulated through the real adapter

Simulation scenarios MUST publish gold through the DuckLake adapter on the real database
(DuckDB with its DuckLake extension) in a scratch directory of the scenario, not through a
model of gold. DuckDB does its own file I/O, so the durability of MG-REQ-0118 covers the files
Mergus writes through its ports, and the faults of gold are injected at the `Database` port: a
connection that fails or is dropped before, during or after a statement or a commit, which
counts as a crash point of MG-REQ-0119. The scenarios are tests of `mergus-sim` (MG-REQ-0126.2).

- Kind: behavior
- Phase: 0.9
- Verify: test `mg_req_0128_simulation_uses_the_ducklake_adapter`
- Decision: 0123

### MG-REQ-0129 · Seeds, builds and measured coverage of the campaign

1. MG-REQ-0129.1: the seeds of a pull request start at the number formed by the first eight
   hexadecimal digits of its head commit, so each pull request explores new seeds and each
   stays replayable (MG-REQ-0162);
2. MG-REQ-0129.2: the release campaign of MG-REQ-0198.2 runs a release build, and reports
   simulated time and wall time apart; its 24 hours are simulated time;
3. MG-REQ-0129.3: every run reports the distinct triples of scenario, crash point and fault
   it reached. Each scenario prints, on standard output, one line
   `simulation-reached <scenario> <crash point> <fault class>` per distinct triple, one line
   `simulation-points <scenario> <listed> <reached>`, and one line
   `simulation-invariant <scenario> <invariant id>` per invariant it checks;
   `cargo xtask simulation` runs the scenarios with their output shown, reads these lines,
   and prints the totals.

- Kind: process
- Phase: 0.9
- Verify: check `simulation`
- Decision: 0123

### MG-REQ-0135 · Every due invariant is in the campaign

Each invariant of `architecture/invariants.md` due by the current phase MUST have a
simulation test that runs in the pull request seeds and in the release campaign. The
`simulation` check reads the invariants and their phases from that file, and the current
phase from the workspace version, and fails on a due invariant that no
`simulation-invariant` line names (MG-REQ-0129.3).

- Kind: process
- Phase: 0.9
- Verify: check `simulation`
- Decision: 0123

## 3. Differential tests

| Path under test | Reference |
|---|---|
| Incremental load by periods | Full rebuild |
| Step in DuckDB | Same step in Polars, when expressible in both |
| Fused segments and column pruning | Steps executed one by one |
| Pinned read | Direct read of the version |

### MG-REQ-0164 · Differential equivalence

Each pair MUST produce identical results, or equivalent under the documented rules (for
example row order without `ORDER BY`).

- Kind: behavior
- Verify: test `mg_req_0164_differential_pairs_agree`
- Phase: 0.5

## 4. Traceability

### MG-REQ-0165 · Traceability report

`cargo xtask traceability` MUST list behavior rules without a test, tests whose
`mg_req_<id>` prefix names no rule, and rules whose test fails. CI MUST block a pull request
that leaves a behavior rule of its issue without a passing test.

- Kind: process
- Verify: check `traceability`

### MG-REQ-0167 · Scope of the traceability report

For MG-REQ-0165, a rule "needs a test" when it is a behavior rule whose `Verify` is `test`; one verified by
a check or a review is not listed as missing a test, nor is a rule of a later phase. The current phase is
read from the line `Current phase: <major>.<minor>` of `spec/roadmap.md`, which the specifier advances when it
files the issues of the next phase. A test is a Rust function, or one of the check `ui` whose title is `mg_req_<id>_…`.

- Kind: process
- Verify: check `traceability`
- Depends: MG-REQ-0165

## 5. Continuous integration budget

### MG-REQ-0166 · Pull request CI under ten minutes

The blocking checks of a pull request MUST finish, when the build cache is warm, in under ten
minutes on Linux and in under forty minutes on macOS and Windows, which run them as one job
each (MG-REQ-0136.3). A run on a cold cache (after a `Cargo.lock` change that adds native code,
such as bundled DuckDB) MAY take up to 60 minutes on Linux and 120 on macOS and Windows, which
are the jobs' time limits. `cargo xtask ci` MUST run locally exactly what CI runs.

- Kind: process
- Verify: review `ci-duration`
- Phase: 0.1
- Decision: 0029, 0030, 0069, 0085, 0166

### MG-REQ-0136 · CI shares the platform's runners

Every repository of the platform draws on one pool of hosted runners, of which few run macOS.
CI MUST spend that pool sparingly:

1. MG-REQ-0136.1: a new push to a pull request cancels the CI run of its older commit, which
   is still running; runs on `main` and on tags are never cancelled;
2. MG-REQ-0136.2: on a `spec/` branch, whose changes the `scope` check holds to the
   specification scope (MG-REQ-1723), the build, test and simulation jobs report success
   without building, and the specification check and the guards run. The job decides it from
   the branch name, never through a `paths` filter, so every required check still reports;
3. MG-REQ-0136.3: on Linux the blocking checks run as parallel jobs. On macOS and Windows they
   run as one job each, because every pull request that changes code is still checked on all
   three systems (MG-REQ-0189);
4. MG-REQ-0136.4: an implementation session pushes once per round of work or of review, never
   once per commit, and every job has a time limit;
5. MG-REQ-0136.5: the specifier cancels every waiting or running run that can no longer be
   merged, such as that of a superseded commit or of a closed pull request. When Mergus has
   more than 20 runs waiting, it cleans its queue at once (Ornis DEP-4);
6. MG-REQ-0136.6: at most two implementation sessions work at a time (owner, 2026-12-19); the
   next one starts when one of them has its pull request merged or closed;
7. MG-REQ-0136.7: while the platform's queue is not empty, the CI of one pull request runs at
   a time in Mergus (owner and maintainer, 2026-12-19 and 2026-12-20). The specifier cancels
   the runs of the other pull requests and reruns them in turn, and runs on `main` are never
   cancelled. It is done by hand, not with one `concurrency` group for the repository, because
   such a group cancels the waiting runs of every other pull request, whose required checks
   then end cancelled;
8. MG-REQ-0136.8: a scheduled workflow, if Mergus adds one, starts at an hour no other module
   uses for its heaviest runs, read from the board (MG-REQ-1754), and waits while the
   repository's queue is not empty;
9. MG-REQ-0136.9: on a pull request, the simulation of MG-REQ-0198.1 runs on Linux only; on
   `main` it runs on all three systems. The tests compile the dependencies, not the
   workspace's own crates, with optimizations, and each crate has at most one integration test
   binary, so that macOS and Windows link few programs; the Menura program the contract jobs
   need is restored from a cache keyed by its pinned version, not built at every run (owner,
   2026-12-20).

- Kind: process
- Verify: review `ci-duration`
- Phase: 0.8
- Decision: 0139

### MG-REQ-0168 · External agent compatibility

1. MG-REQ-0168.1: a nightly, non-blocking job MUST drive Mergus as an external agent would,
   through the CLI with `--json` only: `describe`, a change on a branch, `validate`, `plan`,
   and a denied permission that ends with its exit code. The agent is a deterministic stub, so
   the job needs no AI provider.
2. MG-REQ-0168.2: the 1.0 release notes MUST include a compatibility table of the agents
   tested against Mergus.

- Kind: process
- Verify: check `agent-compatibility`
- Phase: 0.12
- Depends: MG-REQ-0182, MG-REQ-1312
- Decision: 0008

### MG-REQ-0169 · Agent benchmark

A fixed, versioned set of agent tasks with checkable outcomes MUST run against the agents
listed in MG-REQ-0168.2, and the 1.0 release notes MUST publish each agent's success rate. The
job never blocks a release.

- Kind: process
- Verify: check `agent-benchmark`
- Phase: 0.12
- Depends: MG-REQ-0168
- Decision: 0011
