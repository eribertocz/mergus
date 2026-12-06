# 0075 · Camel-case names are split; other matches are pointed at

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`extract/files.md`, MG-REQ-0455.1, MG-REQ-0456.5)

## Context
MG-REQ-0455.1 lowercased a file's column name before it looked for word breaks, so
`nombreCliente` gave `nombrecliente` while `nombre_cliente` gave `nombre_cliente`. Files of
one table that spell a column in camel case and in snake case, a common mix between exports
of different systems, landed as two columns, each NULL for the other files. The usual
normalizers of loading tools split camel case first.

## Decision
- Before lowercasing, a word break goes between a lowercase letter or a digit and the
  uppercase letter that follows it (`nombreCliente`, `cliente2Nombre`), and between two
  uppercase letters when the second is followed by a lowercase letter (`HTTPCode` gives
  `http_code`, `IDCliente` gives `id_cliente`).
- No break goes between a letter and a digit, so `address2` and `q1` stay whole.
- The rule is deterministic and needs no word list. A name it splits badly, such as
  `iPhone` giving `i_phone`, is fixed with `rename`; the original name stays in the column
  comment (MG-REQ-0455.3).
- Two names of one file that now give the same raw name, such as `nombreCliente` and
  `nombre_cliente`, fail the table as before (MG-REQ-0455.2).
- Abbreviations and synonyms (`nc`, `nomCli` for `nombre_cliente`) are a matter of meaning,
  which no rule decides safely: guessing could join columns that differ, silently. Mergus
  never matches them by itself. When a file both lacks raw columns and brings new ones, the
  report names both sets and the `rename` line that would map them, so the user decides once.

## Consequences
- Phase 0.6 is not released, so no project has raw columns named by the old rule.
- `raw_name` in `mergus-source` changes; issue to follow.
