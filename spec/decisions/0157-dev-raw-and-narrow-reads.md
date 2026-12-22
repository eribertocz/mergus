# 0157 · Dev raw needs no configuration; loads read only the rows they need

- Status: accepted
- Date: 2026-12-22
- Amends: 0093
- Context for: MG-REQ-1205, MG-REQ-1203, MG-REQ-1033, MG-REQ-1308, MG-REQ-0460, MG-REQ-0285, #889

## Context
Issue #804 found that no rule said where the raw of a `dev-*` environment lives, which key it
uses, what "masked" does to each type, on which environment `mergus dev` works, or how a load asks
the storage for some rows. As the code is, `mergus run --env dev-ana` writes prod's raw.

## Decision
- **Place.** Raw and ops of `dev-*` are local, under the user cache, by project and environment.
  Dev raw is rebuilt from the sources, so it is a cache; it cannot be in the project folder
  (MG-REQ-0515.2) nor beside dev gold (MG-REQ-0501).
- **Key.** Its own secret, `pii_key_dev`: a missing key fails by name, and the key of prod never
  reaches a developer's machine by habit.
- **Mask.** By type, so that models still compile and run: a text and an integer keep their
  equality, so joins and `unique` hold; a date keeps its year; the rest is NULL. Integers become
  `BIGINT` below 10^15, so that two sizes of integer still join and a multiplication by up to
  9,000 does not overflow; among 10 million different values, two are equal in about 5 % of keys.
- **Key columns.** With `allow` on a key, incremental or delete column, the table loads whole in
  dev: a masked value could not resume a read.
- **Reuse.** Dev computes every model that reads personal data. With prod's result, a join between
  the two would find no row, with no error.
- **`mergus dev`.** Any environment, `prod` by default, as `preview`. It loads nothing, and Ctrl-C
  exits with 0.
- **Narrow forms.** Default methods of the trait: no adapter breaks, and the six operations stay.
- **Compare.** The keys go to work and DuckDB compares them: a table of 100 million keys must not
  need them all in memory.

## Alternatives rejected
- `raw` and `ops` keys in `[environments.dev-*]`: every developer would write a path that Mergus
  can choose. They can be added later without breaking a project.
- The name `pii_key` with another value: nothing would tell a prod key from a dev one.
- NULL for every `allow` value: joins on a document number would be empty and `not_null` would
  fail in dev only.
- The pseudonym as text for every type: a model that adds or compares would stop compiling.
- Refusing `allow` on a key in dev: the project would run in prod and not in dev.

## Consequences
- #804 also changes `mergus-project`, `mergus-source` and the reuse of `mergus-cli`.
- The first run of a `dev-*` environment loads its raw. Loads that an earlier version made with
  `--env dev-*` went into prod's raw with prod's key, as prod's own loads: nothing is repaired.
