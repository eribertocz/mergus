---
id: extract-excel
title: Excel files as a source
crate: mergus-source
phase: "0.10"
status: draft
depends_on: [extract-files]
---

# Excel files

DuckDB's own `read_xlsx` is not used. Tried on 2026-12-22 with DuckDB 2.0.1: it takes a column's
type from its first row, stops at a later cell of another type or, when told to go on, turns that
cell into `NULL` without saying so, reads a date in a text column as its serial number, and gives
`NULL` for a formula with no stored value. A value lost in silence is what Mergus never allows.

```toml
[tables.budget]
path = "budgets/*.xlsx"
format = "xlsx"
sheet = "2026"                            # the first sheet when not set
range = "B4:H"                            # the used cells of the sheet when not set
key = "account"
```

### MG-REQ-0461 · A sheet is a table

With `kind = "files"`, a table MUST accept `format = "xlsx"`, read with the crate `calamine`
inside `mergus-source`, with no extension and no download. The rules of `extract/files.md`
apply; besides:

1. MG-REQ-0461.1: the keys `sheet` (a name) and `range` (cells in A1 notation, whose last row MAY
   be open, as in `B4:H`) are accepted with this format only, `header` and `names` as with CSV,
   and `delimiter`, `quote`, `escape`, `null` and `encoding` are validation errors.
2. MG-REQ-0461.2: a sheet that does not exist fails the table and names the sheets the file has.
   Without `sheet`, a file with more than one sheet uses the first, and the report names the
   others.
3. MG-REQ-0461.3: each column is read in the type of all its cells: number, boolean, date, time,
   timestamp or text. A column whose cells have more than one type is `VARCHAR`, with the value
   of the cell written in full, and the report says so; no cell becomes `NULL` because it did not
   fit.
4. MG-REQ-0461.4: an empty cell is `NULL`; an empty row ends nothing and is skipped; a cell with
   an Excel error (`#N/A`, `#REF!`) fails the table and names the sheet and the cell, unless
   `errors = "null"` is set, and then the report counts them.
5. MG-REQ-0461.5: a formula gives the value stored in the file; Mergus computes none. A formula
   with no stored value is an error as in .4.
6. MG-REQ-0461.6: a file `.xls`, one with a password and one that is not a workbook fail with a
   message that says which it is and what to do: save it as `.xlsx`, or without a password.
7. MG-REQ-0461.7: number formats of the sheet change nothing: `1,234.50 €` is read as `1234.5`,
   and dates follow the workbook's own system (1900 or 1904).

- Kind: behavior
- Verify: test `mg_req_0461_excel_sheet_is_a_table`
- Depends: MG-REQ-0451, MG-REQ-0456, MG-REQ-0185
- Decision: 0144
