# 0078 · The UI is part of the MVP, and the user writes only transformations

- Status: accepted
- Date: 2026-12-06
- Context for: `roadmap.md`, `ui/`, `project/tools.md`

## Context
The UI was planned for 1.1, after the MVP, to observe and operate only: "it never edits code".
The owner ruled that users will write transformations in the UI, not on the command line, and
that the UI must ship with 1.0. In the UI the user writes only the transformation of each
step, never a function, a variable or a file; Mergus writes and maintains the code.

## Decision
- The model file format of phase 0.4 does not change. A Python model stays one function per
  step: it is real, valid Python that an editor accepts as is, that Mergus can write and read
  back exactly, and that a test can call. The owner rejected every format with invented syntax.
- Mergus writes those files for the user. Phase 0.8 adds the runtime operations that add,
  edit, reorder and delete steps (MG-REQ-0377), used by the UI and the MCP adapter.
- Phase 0.9 brings the host, `mergus ui`, the step editor (MG-REQ-1408) and runs; phase 0.10
  the rest of the UI experience; phase 0.11 is the former 0.9, Harden and ship, now covering
  the UI too. 1.0 adds no rules and keeps its gates, with "phase ≤ 0.11".
- 1.1 keeps the server-mode sandbox and `forget`.

## Consequences
- 1.0 comes two phases later. In exchange, it ships as a complete product.
- The host and distribution specifications that `ui/integration.md` needs are due by 0.9,
  and Menura's model-dependencies contract by 0.10.
- Rejected: a cell or chain format with invented calls such as `duckdb(...)` (not real code);
  one file per step (does not scale to many alternating steps); naming every step with a
  variable (the user writes no variables); keeping the UI after 1.0 (owner's ruling).
