# 0110 · Checks, secrets, durations, windows and delete columns in standard syntax

- Status: accepted
- Date: 2026-12-14
- Context for: MG-REQ-0383, `quality/tests.md`, `security/secrets.md`,
  `project/project-toml.md`, roadmap phase 0.9

## Context
After decision 0109 the owner reviewed the configuration a user writes and asked that
nothing be of Mergus's own: only standard TOML, and SQL exactly as DuckDB writes it. Five
notations were Mergus's own: the check mini-language (`warn range(amount, min=0)`), the
`secret:<name>` prefix, durations such as `"6h"`, source windows `"22:00-06:00"` and
`deletes = "column:<name>"`. The owner also rejected forms most users do not read: arrays of
tables (`[[...]]`) and the `%` wildcard of `LIKE`.

The owner asked why TOML and not YAML. YAML guesses types (`NO` is false, `3.10` is 3.1),
makes indentation meaningful without an error, and is hard to edit without losing comments;
Mergus edits project files (`mergus config`, `mergus suggest --apply`, the UI). TOML is what
Cargo, `pyproject.toml` and `uv` use. Menura reads YAML only because Apache Ossie defines its
documents in YAML, and it reads them with explicit safeguards (Menura E0A-2.2, E0A-2.8, DEV-1).

## Decision
- Tests are two TOML tables, `checks` (block) and `warnings` (warn), keyed by test, with column
  lists, DuckDB `GLOB` patterns for `not_null` (DuckDB's `SELECT * GLOB`), and `expect` holding
  DuckDB boolean expressions that replace `range` and `expr` (MG-REQ-0806).
- A secret reference is `{ secret = "<name>" }` (MG-REQ-1008).
- Durations are DuckDB interval texts (`"6 hours"`), windows TOML local times, delete columns
  `{ column = "<name>" }` (MG-REQ-0384). Command-line flags keep their own forms.
- Every old form is deprecated, keeps working with a warning and is rewritten by
  `mergus migrate --project` (MG-REQ-1546): no breaking change before a major version.
- Command-line selectors (`+model+`, `tag:x`) are dbt's convention, are not written in project
  files and stay.

## Consequences
- All of it lands in phase 0.9 with `partition_by` (decision 0109), one theme: write models.
- Rules already implemented keep their text; the new rules say which form wins from 0.9.
