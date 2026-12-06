# 0075 · File columns are joined only by exact name or by `rename`

- Status: accepted
- Date: 2026-12-06
- Context for: phase 0.6 (`extract/files.md`, MG-REQ-0455)

## Context
MG-REQ-0455 matched the columns of different files by their normalized name, so
`Nombre Cliente` in one file and `nombre_cliente` in another were joined into one column
without anyone deciding it. Normalization also lowercased a name before looking for word
breaks, so `nombreCliente` gave `nombrecliente`. The owner asked that Mergus name columns for
the lakehouse but never join two different names by itself: joining is a decision about
meaning, which only the user can take.

## Decision
- Two things are kept apart. Naming: each name in a file gets a valid raw name by
  normalization (MG-REQ-0305). Joining: columns of different files are one column only when
  their names are exactly equal, or when `rename` gives them the same raw name.
- Two different names that normalize to the same raw name, in one file or across the files
  of a table, fail the table with a typed error naming both, whose fix is a `rename`. No
  column is joined, split or dropped silently.
- Normalization splits camel case before lowercasing: a break between a lowercase letter or
  a digit and an uppercase letter, and between two uppercase letters when the second starts a
  lowercase word (`nombreCliente` gives `nombre_cliente`, `HTTPCode` gives `http_code`); never
  between a letter and a digit (`address2`). Mergus never guesses abbreviations or synonyms.
- The original name stays in the column comment.

## Consequences
- Phase 0.6 is not released, so no project has raw columns named or joined by the old rule.
- `mergus-source` changes its naming and adds the check across files; issue to follow.
