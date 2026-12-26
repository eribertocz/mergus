---
id: architecture-crates
title: Workspace layout and crate responsibilities
crate: none
phase: "0.1"
status: draft
depends_on: [architecture-overview]
---

# Crates

## 1. Repository layout

```
mergus/
  Cargo.toml            workspace, members = ["crates/*"]
  rust-toolchain.toml   pinned toolchain, edition 2024
  crates/               one directory per crate, flat (no nesting)
  schemas/              public JSON Schemas of every contract
  python/               the thin `mergus` Python package
  tests/                end-to-end, sqllogictest (.slt), differential suites
  bench/                benchmarks
  docs/                 user documentation
  spec/                 this specification
  xtask/                repository automation (boundaries, traceability, ci)
  ui/                   web UI (phase 0.10)
```

## 2. Crates

`Core` crates are pure: no I/O, clock, network, randomness, processes or environment
(MG-REQ-0004). Layer numbers define the dependency direction of `architecture/boundaries.md`.

| Crate | Layer | Core | Responsibility (one) |
|---|---|---|---|
| `mergus-contracts` | 0 | yes | Rust types generated from `schemas/` |
| `mergus-ports` | 0 | no | I/O traits and their real implementations |
| `mergus-confinement` | 0 | no | Start a child process confined by the operating system |
| `mergus-project` | 1 | yes | Read and validate the project: files, `project.toml`, folder `mergus.toml` |
| `mergus-plan` | 2 | yes | Resolve, order and fingerprint the work; produce the plan |
| `mergus-engine-duckdb` | 3 | no | Execute DuckDB steps |
| `mergus-engine-polars` | 3 | no | Execute Polars steps |
| `mergus-source` | 3 | no | Extract from databases (ADBC) and files |
| `mergus-source-rest` | 3 | no | Extract from REST APIs declared in TOML |
| `mergus-adapter` | 3 | no | Storage adapter contract (public API for third parties) |
| `mergus-adapter-ducklake` | 3 | no | DuckLake storage adapter |
| `mergus-catalog` | 3 | no | Catalog documents, manifests, pointer compare-and-swap |
| `mergus-quality` | 3 | no | Tests, contracts, monitors, gate decisions |
| `mergus-ops` | 3 | no | Journal, ops tables, logs, OpenTelemetry, OpenLineage |
| `mergus-security` | 3 | no | Secret resolution, PII handling, hash chains |
| `mergus-menura` | 3 | no | Bridge to Menura contracts |
| `mergus-fetch` | 3 | no | Download, verify and cache versions and adapters |
| `mergus-load` | 4 | no | Load extracted rows into raw: chunks, files, resume and PII at load |
| `mergus-publish` | 4 | no | Stage 6: judge the candidates and publish gold, catalog and manifest |
| `mergus-command` | 5 | no | The table of every command: its options, its help and how a request is read |
| `mergus-explore` | 5 | no | Read what a project stores for a page: tree, rows, lineage and downloads |
| `mergus-intake` | 5 | no | Propose the source and the table of a file or a database |
| `mergus-cycle` | 5 | no | Run one cycle: plan, compute and preview the models |
| `mergus-schedule` | 5 | no | Decide when the models run, and keep the state of the schedule |
| `mergus-upkeep` | 5 | no | Back up, verify, roll back and migrate the state of a project |
| `mergus-runtime` | 6 | no | The command API: one typed function for every command |
| `mergus-cli` | 7 | no | The `mergus` binary; translates arguments and output only |
| `mergus-py` | 7 | no | Python bindings (maturin) |
| `mergus-mcp` | 7 | no | MCP server: maps MCP tools onto `mergus` commands (MG-REQ-0290) |
| `mergus-http` | 7 | no | The Mergus HTTP API and UI files; maps requests onto the command API (phase 0.10) |
| `mergus-certify` | 3 | no | Conformance kit every storage adapter must pass |
| `mergus-repo` | test | no | Read this repository, its files, crates and tests, for the checks of `xtask` |
| `mergus-sim` | test | no | Deterministic simulator |
| `mergus-testkit` | test | no | Fixtures, generators, golden datasets |

### MG-REQ-0110 · Flat workspace

Every crate MUST live in `crates/<crate-name>/` and be a member of the root workspace. Crates
MUST NOT be nested.

- Kind: process
- Verify: check `boundaries`

### MG-REQ-0111 · One responsibility per crate

Each crate MUST have the single responsibility stated in this table, written as the first
line of its `lib.rs` documentation and in its `README.md`. A new crate needs a specification
change adding it here.

- Kind: process
- Verify: check `crate-docs`

### MG-REQ-0112 · Crate documentation

Each crate MUST contain `README.md` (what it does, what it does not) and `ARCHITECTURE.md`
(main types, data flow, dependencies), each under 150 lines.

- Kind: process
- Verify: check `crate-docs`

### MG-REQ-0115 · Crate documentation check

The `crate-docs` check MUST verify every member under `crates/`; `xtask` is exempt. A member
missing from the table is reported by MG-REQ-0126.1, not here. For each member:

1. MG-REQ-0115.1: the first `//!` line of `src/lib.rs`, or of `src/main.rs` when there is no
   `src/lib.rs`, equals the member's Responsibility cell in the table above, written as in the
   table, with an optional final period;
2. MG-REQ-0115.2: `README.md` contains that text and the headings `## What it does` and
   `## What it does not`;
3. MG-REQ-0115.3: `ARCHITECTURE.md` contains the headings `## Main types`, `## Data flow` and
   `## Dependencies`;
4. MG-REQ-0115.4: `README.md` and `ARCHITECTURE.md` each have fewer than 150 lines.

- Kind: process
- Verify: check `crate-docs`
- Depends: MG-REQ-0111, MG-REQ-0112
- Decision: 0002

### MG-REQ-0113 · Pinned toolchain

The repository MUST pin the Rust toolchain in `rust-toolchain.toml`, use edition 2024, and
build reproducibly: two builds of the same commit produce identical binaries.

- Kind: process
- Verify: check `reproducible-build`

### MG-REQ-0114 · Business logic stays out of the edges

The layer-7 crates (the edges) MUST contain no business logic: they parse input, call the
command API of `mergus-runtime` (MG-REQ-0116) and render its events and result. A decision
that changes what a command does (what is run, published, refused, retried or reported)
belongs to a lower layer, never to an edge.

- Kind: process
- Verify: review `thin-edges`

### MG-REQ-0116 · One command API for every edge

From phase 0.9, `mergus-runtime` MUST expose every `mergus` command as one entry of a single
public command API, and every edge MUST reach Mergus only through it:

1. MG-REQ-0116.1: each command is a function that takes a typed request, built from the
   project root and the command's options, and returns a typed result or a typed error with
   its code (MG-REQ-0007), while it sends its events of `contracts/events.md` to a sink the
   caller gives.
2. MG-REQ-0116.2: the request, the result and the error are the same for every edge, so the
   same request gives the same events, result and exit code from the CLI, Python, MCP and the
   UI (MG-REQ-1405). Confirmation, idempotency keys and audit are done inside the API, never
   by an edge.
3. MG-REQ-0116.3: an edge MAY depend on `mergus-runtime`, `mergus-contracts` and
   `mergus-ports` only; it MUST NOT depend on any other member. The one exception is `mergus-cli`, which holds the
   binary and MAY depend on `mergus-http`, only to start the server of `mergus ui`. The boundary check enforces
   it (MG-REQ-0126.9).
4. MG-REQ-0116.4: moving existing code behind the API changes no output, exit code, event or
   file of any command; the existing tests pass unchanged.

- Kind: process
- Verify: check `boundaries`
- Phase: 0.9
- Depends: MG-REQ-0114, MG-REQ-0126, MG-REQ-1405
- Decision: 0111, 0162, 0186

### MG-REQ-0117 · A crate stays small enough to own

From phase 0.9, no crate MUST hold more than 10,000 lines of Rust under `src/`, counted
without blank lines, comment lines, files under a `tests` directory and `#[cfg(test)]`
modules. The `crate-size` check fails above it and names the crate, its count and the limit.
A crate that needs more is split, by a specification change that adds the new crate here,
with a decision; the limit is never raised for one crate.

- Kind: process
- Verify: check `crate-size`
- Phase: 0.9
- Depends: MG-REQ-0111
- Decision: 0111, 0162
