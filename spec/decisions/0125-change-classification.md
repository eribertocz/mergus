# 0125 · Change classification: form only by the SQL tree, compatible or breaking by schema

- Status: accepted
- Date: 2026-12-14
- Context for: MG-REQ-1204, MG-REQ-0743, MG-REQ-0678, MG-REQ-1221, issue #714

## Context
MG-REQ-1204 named three classes (form only, compatible, breaking) without defining any of
them, the baseline of the comparison, or their effect. It also promised that a compatible
change rebuilds only its model. That promise cannot hold: a dependent's data depends on its
upstream's data, its fingerprint takes the upstream fingerprint, and its definition hash
takes the upstream definition hash, so an environment other than `prod` could not recompute
the dependent without writing a physical table that `prod` names (MG-REQ-1202.1).

## Decision
- Form only is decided by the hashes themselves: a `.sql` model's `code` is the DuckDB tree
  from the `SqlParser` port without source positions. A change of comments, whitespace or
  keyword case leaves both hashes equal, so nothing is rebuilt and nothing has to be
  reported. A DuckDB step of phase 0.9 uses the same code.
- `.py` code stays text. Building a Polars plan needs a Python process and the inputs'
  schemas (MG-REQ-0679), which planning a fingerprint must not need, so Mergus says that any
  change of a Python model's text is a change rather than claim an analysis it does not do.
- A changed definition is `compatible` or `breaking` by the `catalog_schema` of the two
  manifests: what the table's consumers see. Every changed model and its dependents are
  rebuilt under new physical tables whatever the class, and the rule says so.
- When no tree resolves, the model already fails validation (MG-REQ-0374.1), so no class is
  needed for it.

## Consequences
- The first 0.8 run of an existing project recomputes every SQL model once under new physical
  tables; the 0.8.0 release notes say so before users upgrade.
- A DuckDB version whose serialized tree differs gives SQL models new physical tables; their
  fingerprints already change with the engine versions, so no extra computation follows.
- `mergus diff` shows `compatible` or `breaking` instead of `changed`.
