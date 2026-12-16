# 0128 · One language per model; Polars models as functions fed by streams; stored intermediates; quick actions, preset macros and secrets in the UI

- Status: accepted
- Date: 2026-12-16
- Context for: `model/steps.md`, `model/python.md`, `model/engines.md`, `model/reuse.md`,
  `storage/zones.md`, `ui/integration.md`, `ui/quick-actions.md`, MG-REQ-0377, MG-REQ-0656,
  MG-REQ-1009, roadmap phases 0.9 and 0.10, #733. Supersedes part of decision 0106.

## Context
Decision 0106 let one model interleave DuckDB and Polars steps and limited a Polars step to
one expression: no function, variable, class or import. Before the issues of phase 0.9 were
filed, the owner reviewed it again with the specifier and set these requirements:

- a user who knows Polars knows how to program, and must be able to write functions,
  variables and shared code; one expression per step takes away what makes Polars worth
  choosing;
- a user who does not program transforms in the UI, where the common transformations are
  one click and write DuckDB SQL; the rest is written as code;
- handing data to Polars must not leave files the user could take for tables or have to
  delete;
- a function that DuckDB lacks, such as title case, is a macro the user can see, edit and
  restore, never something hidden in Mergus;
- a secret is typed in the UI by a user who never opens a terminal, and is never written to
  a file.

## Decision
- One language per model. A `.sql` model is DuckDB steps that Mergus writes (MG-REQ-0671 to
  MG-REQ-0678). A `.py` model is Polars only, written by the user as Python functions: the
  function form of phase 0.4 is kept (MG-REQ-0611, 0612, 0614 to 0616, 0618, 0619), without
  its SQL steps (MG-REQ-0687). Helpers, variables, classes and `lib/` are allowed; imports
  are `polars`, the standard library and `lib`. Models of either language read each other.
- MG-REQ-0673 and MG-REQ-0675 are retired before any release: no `.py` form of DuckDB
  steps, no conversion between forms, no allowlist of expressions.
- DuckDB alone reads and writes the stores. A Polars model runs in one child process; its
  inputs and its result are Arrow batches over pipes, with only the columns its plan reads.
  Files appear only when Polars spills or re-reads an input, inside the model's work
  directory, which Mergus deletes (MG-REQ-0679). The transport of the plan is always `arrow`
  (MG-REQ-0633 is retired at 0.9), so the plan contract does not change.
- The child is confined by the operating system in every mode: no network, no file outside
  its directory, no other process (MG-REQ-0688). Where that cannot be applied the model does
  not run. This replaces the syntax-tree allowlist as the bound on what user Python can do.
- Polars methods that run a Python function on rows are allowed and warned (MG-REQ-0689).
- A materialized intermediate is stored in the raw store, schema `intermediate`, named by
  definition hash, reused by fingerprint, and dropped after 30 days unused (MG-REQ-0526).
  Mergus keeps three stores.
- The step editor offers a closed list of quick actions in five groups; each writes one
  ordinary DuckDB step (MG-REQ-1428). A `.py` model is edited as code (MG-REQ-1408.4).
- Preset functions are copied into the project when first used and are then the project's;
  `title_case` is the first (MG-REQ-0690; decision 0129 completes the set).
- The runtime offers `secret set` to its clients, so the UI stores a value in the keychain
  (MG-REQ-1009).

## Alternatives rejected
- DuckDB as the only engine: the simplest, but it turns away users who write Polars.
- Keeping interleaved steps: a handoff at every change of engine, two file forms kept in
  step, and Polars reduced to one expression.
- Polars reading DuckLake itself (`polars-ducklake`): it would need the catalog credentials
  and the per-file keys of encrypted raw in Python, against MG-REQ-0006, and it is a
  third-party reader at version 0.1.
- Handoff files, as MG-REQ-0679 had: disk used for every model, and files a user may take
  for tables.
- A fourth store for intermediates: in `cloud` it needs one more catalog and credential.
  Gold: consumers hold its credentials and would read unmasked rows.
- Macros built into Mergus, overridden by a project file: a hidden definition, results that
  change with the Mergus version, and SQL that does not run outside Mergus. Community
  DuckDB extensions for text: third-party code running with DuckDB's rights.
- A `title_case` expression written into each step: unreadable SQL repeated in every model.
- Third-party Python packages in models: every machine must compute the same, and the
  managed environment holds only Polars.

## Consequences
- The issues of phase 0.9 implement these rules, not those of decision 0106 alone. The
  function form already shipped in 0.4; what changes for a project is that a `.py` model
  with a SQL step must move that step to a `.sql` model. The release notes of 0.9.0 say so.
- `lib/*.py` stays, and is where shared Polars code lives.
- A model written in Polars is not edited by quick actions.
- Tested on 2026-12-16 with DuckDB 2.0.1 and Polars 2.2.0, outside the repository: 30
  million rows streamed from DuckDB to a Polars child over a pipe and back in about 5
  seconds, with 200 to 300 MB in the child for a filter, a map and an aggregation; a full
  sort held the table in memory unless a memory budget was set, and then spilled; sorts and
  joins spilled to disk under a budget, a group-by did not in that test. The memory bound
  under spill was not measured for lack of disk; the issue of MG-REQ-0679 must measure it.
- Row order differs between runs for group-by, join and sort with ties, in Polars, as
  MG-REQ-0638 already assumes. Sums of floating-point columns differ in their last digits
  between runs in Polars and in DuckDB alike. No rule of this decision depends on it; it is
  a finding against MG-REQ-0149 for a table with such a column, to be raised on its own.
- The confinement mechanism of each platform is chosen by the implementation. Whether every
  supported platform has one without administrator rights is not verified here; where one
  does not, MG-REQ-0688.5 applies and Polars models do not run there.
- The fixed 30 days of MG-REQ-0526.5 has no configuration key.
