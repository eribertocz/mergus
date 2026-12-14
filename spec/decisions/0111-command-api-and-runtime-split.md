# 0111 · One command API for every edge; `mergus-runtime` split; crates stay small

- Status: accepted
- Date: 2026-12-14
- Context for: `architecture/crates.md`, `architecture/boundaries.md`, `run/stages.md`,
  `publish/`, `storage/raw.md`, roadmap phase 0.9

## Context
The owner asked whether Mergus's architecture is first-rate before 1.0. Measured on main
after release 0.7: `mergus-runtime` holds 18,158 lines of `src/`, `mergus-cli` 14,817; the
next crate holds 5,544. `mergus-runtime`, stated as "run cycle and scheduling", holds three
jobs whose files already group by prefix: loading extracted rows into raw (`chunk_*`,
`file_*`, `raw_*`, PII at load: about 5,800 lines), stage 6 (`stage6/`, `publish/`: about
6,300) and the run cycle (`run/`, `inputs/`: about 3,900). Phase 0.8 adds environments,
promotion, rollback and scheduling to it.

`mergus-cli` holds decisions of the run: whether stage 6 publishes, the PII checks of stage 2,
source care, run reports. MG-REQ-0114 forbids business logic in the edges, and MG-REQ-1405
requires the UI to act through the same runtime as the CLI. With that logic in the binary, the
UI, MCP and Python would each copy it, and would drift.

## Decision
- `mergus-runtime` becomes the command API (MG-REQ-0116): every command is a typed request,
  a stream of the events of `contracts/events.md`, and a typed result or error. Every edge
  (`mergus-cli`, `mergus-py`, `mergus-mcp`, `mergus-http`) depends only on it, on
  `mergus-contracts` and on `mergus-ports`, enforced by the boundary check (MG-REQ-0126.9).
- Two crates leave `mergus-runtime`, at a new layer 4: `mergus-load` (raw loading) and
  `mergus-publish` (stage 6). The runtime moves to layer 5 and the edges to layer 6.
- `mergus-http` is named now: the UI's HTTP API of MG-REQ-1401, phase 0.10.
- A crate holds at most 10,000 lines of `src/` without tests and comments (MG-REQ-0117).
  The limit is never raised for one crate; a crate that needs more is split.
- The work is refactoring only: no output, exit code, event or file changes
  (MG-REQ-0116.4), and refactoring never shares a commit with a behavior change. It lands in
  phase 0.9, before the UI of phase 0.10 needs the API. It is invisible to users, so it does
  not add a second theme to 0.9 (MG-REQ-1789).

## Consequences
- Order of the work: the command API and the move of the CLI's logic first, then
  `mergus-load`, then `mergus-publish`, then the `crate-size` check and MG-REQ-0126.9, which
  fail until the moves are done.
- Phase 0.8 issues in `mergus-runtime` and `mergus-cli` go on as filed; their code moves with
  the refactoring.
- The crate table that `xtask` holds (`xtask/src/boundaries/crates.rs`) and the first `//!` line
  of `mergus-runtime` change in the first refactoring issue, with the layers 4 to 6.
