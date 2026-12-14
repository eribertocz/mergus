# 0109 · No syntax of Mergus's own; partitions and order of published files

- Status: accepted
- Date: 2026-12-13
- Context for: `model/layout.md`, `model/refresh.md`, `project/project-toml.md`,
  `project/folder-config.md`, roadmap phases 0.9 and 0.11

## Context
The owner asked whether gold tables are partitioned for file and row pruning, whether the user
chooses the columns, and why `partition_by` is written `"date:month"`. Mergus writes it with a
colon of its own: no engine uses that notation. The owner asked that Mergus invent no syntax.
DuckLake 1.0 on DuckDB 2.0.1 accepts in `SET PARTITIONED BY` only a column, `year`, `month`,
`day`, `hour`, the four `epoch_*` functions and `bucket(n, col)`; `lower()`, `date_trunc`,
`quarter`, `week` and modulo were refused when tested. On 2 million rows partitioned by year
and month, a query for one month read 1 of 24 files.

## Decision
- A value that expresses an operation on data uses the engine's own syntax; everything else is
  plain TOML (MG-REQ-0383, phase 0.9). The review checks it.
- `partition_by` accepts `date_trunc('<grain>', <column>)` from phase 0.9 (MG-REQ-0658). The
  colon form is deprecated, keeps working with a warning and is rewritten by
  `mergus migrate --project` (MG-REQ-1546): no breaking change before a major version.
- The physical layout is a separate choice of the user, phase 0.11, with the hardening of
  performance: `partitioned_by` takes exactly DuckLake's partition entries (MG-REQ-0684),
  `order_by` sorts rows inside files for row-group pruning (MG-REQ-0685), and layouts that
  make many small files are warned (MG-REQ-0686). Compaction stays with maintenance.

## Consequences
- Defaults derive from `partition_by`, so a model that declares a period gets file pruning
  without a new option.
- The other notations listed by the owner's review (check mini-language, `secret:` prefix)
  are not changed by this decision.
