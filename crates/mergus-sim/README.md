# mergus-sim

Deterministic simulator.

## What it does

- Gives every port of `mergus-ports` a simulated implementation (MG-REQ-0131): `SimClock`,
  `SimFileSystem`, `SimObjectStore`, `SimNetwork`, `SimSourceConnector`, `SimRandom`,
  `SimProcess`, `SimEnvironment`, `SimKeychain`, `SimPython`, which replays Python trees
  recorded with the real `Python` port and runs nothing (MG-REQ-0611), and `SimDatabase`, which
  answers from results recorded with the real `Database`, macro runs included, and logs the
  statements run (MG-REQ-0194, MG-REQ-0196, MG-REQ-0641).
- Gives `SimFileSystem` exclusive locks, as the operating system's: a lock is held until it
  is dropped, which a process that dies does, so concurrent writers meet the lock of a
  pointer as they do on a real disk.
- Makes each one deterministic: created with the same seed and called the same way, it
  returns the same results.
- Injects the faults of MG-REQ-0161 that belong to a port, at a `Rate` per call:
  - object store: errors, latency, partial responses and lost writes;
  - clock: jumps and skew;
  - sources: changes, failures and partial data mid-extraction;
  - network: errors, latency and partial responses;
  - database: errors;
  - DuckLake: catalog errors, on attach and on statements once a catalog is attached
    (`SimDuckLake`).
- Injects the other faults of MG-REQ-0161, each drawn from a seed:
  - a process crash at any chosen step, including between two writes (`SimCrash`, with
    `CrashingObjectStore` and `CrashingFileSystem`);
  - concurrent writers and readers, interleaved in a seeded order (`SimScheduler`);
  - simultaneous triggers, due at the same simulated instant (`SimTriggers`).
- Runs a `Scenario` given by the caller from a seed with `Simulator`: the seed draws the steps
  and seeds the world, so a seed replays a failure exactly, step by step (MG-REQ-0162).
- Shrinks a failing run to a minimal case that still fails on the same seed (MG-REQ-0162).
- Advances simulated time without waiting, so hours of schedules and retries run in
  milliseconds (MG-REQ-0163).
- Checks the differential pairs of MG-REQ-0164 in its tests (`tests/differential/`), on real
  DuckDB, DuckLake and Polars, with inputs drawn from each seed by `SimRandom`: incremental
  loads by periods against a full rebuild, a step in DuckDB against the same step in Polars,
  fused segments with pruned columns against steps run one by one, and a pinned read against
  a direct read of the snapshot. This is the pull-request sample of four seeds.
- Never retries a failing run: a failure is reported with its seed and its steps, so it can
  be replayed and quarantined (MG-REQ-0160).

## What it does not

- It does not touch the outside world: time is virtual and sleeping returns at once.
- It holds no scenario: the caller gives it. The scenario of INV-04 (MG-REQ-0143) is a test
  of `mergus-runtime`, in `crates/mergus-runtime/tests/incremental/simulation.rs`, that runs
  the real runtime on these ports. `cargo xtask simulation` runs it over 1,000 seeds on every
  pull request and in the release campaign (MG-REQ-0198); a `mergus-sim` command comes with
  later phases.
- Its faults are not yet used by an invariant scenario: those come in later issues. The
  INV-04 scenario still crashes a load itself, through the crashing stores of the runtime's
  tests.
- It is never a normal dependency of a product crate (MG-REQ-0126.8).
