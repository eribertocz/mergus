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

Tried the same day on real workbooks: `calamine` 0.40 gives each cell with its own type, the
sheets, the merged ranges and the errors. DuckDB took "Generado: 1 abr" for the only column of a
sheet with a title above its table, and dropped the data.

```toml
[tables.ventas]
path = "ventas/*.xlsx"                    # a folder: every file, one table
format = "excel"
sheet = "*"                               # a name, a glob or a list; the only sheet when not set
key = "id"
required = "id"                           # a row without it, such as TOTAL, is left out and counted
dates = "%d/%m/%Y"                        # how a date written as text is read
decimal = ","                             # how a number written as text is read
```

| What the person has | What Mergus does |
|---|---|
| Many files, same columns | One table, matched by name (MG-REQ-0455) |
| The same columns in another order | The same: order never counts |
| A column that only some files have | One table; `NULL` where it is missing, and the report says it (MG-REQ-0456.4) |
| `Monto` in one file, `MONTO ` in another | Proposed as one column; the person confirms, `rename` records it (MG-REQ-0464) |
| Files about other things in the same folder | Another table, proposed by their columns (MG-REQ-0464) |
| One sheet per month | One table, with the sheet in `_source_sheet` (MG-REQ-0462) |
| A title above the table, a total below | The header is found; the total is left out only when the person says so (MG-REQ-0463) |
| A date or number written as text | Read with `dates` or `decimal`; the exact cell is shown when it does not fit (MG-REQ-0461) |
| A new sheet that nothing reads | The load says so and how to read it (MG-REQ-0462.5) |
| A file corrected and saved again | Its rows replace those it gave (MG-REQ-0457.3) |
| A new file next month | Only that file is read (MG-REQ-0453) |

### MG-REQ-0461 · A workbook is read cell by cell, and nothing is lost in silence

With `kind = "files"`, a table MUST accept `format = "excel"`, read with the crate `calamine`
inside `mergus-source`, with no extension and no download. The rules of `extract/files.md` apply;
besides:

1. MG-REQ-0461.1: `.xlsx`, `.xlsm`, `.xlsb` and `.xls` are read, told apart by their content and
   not by their name. A macro is never run. A file with a password, and one that is not a
   workbook, fail with a message that says which it is and what to do.
2. MG-REQ-0461.2: a file whose name starts with `~$`, which Excel leaves beside an open workbook,
   is ignored.
3. MG-REQ-0461.3: the type of a column is decided from all its cells in all the files of the first
   load (MG-REQ-0456): `BIGINT` when every number is whole, else `DOUBLE`; `BOOLEAN`; `DATE` when
   no time of day is set, else `TIMESTAMP`; `TIME`; else `VARCHAR`. Text with leading zeros stays
   text. A whole number of more than 15 digits is reported: Excel itself had already rounded it.
4. MG-REQ-0461.4: with `dates` or `decimal`, a cell of text in a column of dates or numbers is read
   with that form. Both keys are accepted with `csv` too. A text that does not fit is never
   `NULL`: on the first load the column is `VARCHAR`, and later the table fails. Either way the
   report names up to 20 cells as Excel does: `mar.xlsx, Hoja1, B2: "03/03/2026"`.
5. MG-REQ-0461.5: an empty cell is `NULL` and an empty row is skipped. A cell with an error
   (`#N/A`, `#REF!`) fails the table and names the cell, unless `errors = "null"` is set, and then
   the report counts them.
6. MG-REQ-0461.6: a formula gives the value stored in the file; Mergus computes none. A formula
   with no stored value is an error as in .5, whose fix is to open the file and save it.
7. MG-REQ-0461.7: number formats change nothing: `1.234,50 €` is read as `1234.5`. Dates follow
   the workbook's own system (1900 or 1904). Hidden rows and columns, and rows hidden by a filter,
   are read, and the report says that there are some.
8. MG-REQ-0461.8: a merged range of text gives its value to each of its cells. A merged number or
   date gives it to the first cell only, since repeating it would change a sum, and is reported.
9. MG-REQ-0461.9: a sheet with the 1,048,576 rows Excel allows is read with less than 1 GB of memory:
   cells are streamed, and the workbook is never held whole.
10. MG-REQ-0461.10: a workbook cannot exhaust the machine. One whose parts expand to more than 1 GB and to more than 200
   times their size in the file is refused while it is read, whatever sizes it declares, with a message that says so.
   A merged range gives its value only to the cells inside the rows and columns that hold data.

- Kind: behavior
- Verify: test `mg_req_0461_excel_cells_read_without_silent_loss`
- Depends: MG-REQ-0451, MG-REQ-0456, MG-REQ-0185
- Decision: 0144, 0185

### MG-REQ-0462 · Sheets

`sheet` MUST choose which sheets of each file are read:

1. MG-REQ-0462.1: it is a name, a glob or a list of them. Without it, a file with one visible sheet
   that holds a table uses that one; with more, the table fails, names them, and shows the line of
   `sheet` that would read each.
2. MG-REQ-0462.2: the sheets read are rows of one table, matched by column name like files, in the
   order of the workbook. `_source_sheet` (`VARCHAR`) holds the sheet of each row, and
   `_source_row` the number that Excel shows for it.
3. MG-REQ-0462.3: a file that lacks a sheet named without a glob fails the table and lists the ones
   it has. A hidden sheet is read only when its exact name is given. A sheet with no table that a
   glob matches is skipped and reported.
4. MG-REQ-0462.4: the file stays the unit of change: a workbook saved again is read again whole.
5. MG-REQ-0462.5: a visible sheet that holds a table and that `sheet` leaves out is said once, by the load that
   first reads a file with it: the report names the file and the sheet, and gives the line of `sheet` that would
   read it. It is a notice: the load goes on and its exit code does not change. A sheet that another table of
   the project reads is not said.

- Kind: behavior
- Verify: test `mg_req_0462_sheets_of_a_workbook`
- Depends: MG-REQ-0461, MG-REQ-0457
- Decision: 0144, 0179

### MG-REQ-0463 · Where the table starts and ends

Mergus MUST find the header row of each sheet by one fixed rule, and never guess:

1. MG-REQ-0463.1: the header is the first of the first 50 rows whose non-empty cells are all text,
   are at least two, have no repeats and cover every column used below it. In a sheet with one
   column, it is the first non-empty row. When raw already has columns, the header is the first
   row that holds at least two of their names, or the only one.
2. MG-REQ-0463.2: when no row fits, the table fails and shows the first ten rows. `range` in A1
   notation, with an open last row (`B4:H`), or `header_row` (a number as Excel shows it) then
   decides, for every file of the table.
3. MG-REQ-0463.3: `header_rows = 2` reads a header of two rows and joins them with one space:
   `Q1` merged above `Venta` gives `Q1 Venta`. Up to three rows are accepted.
4. MG-REQ-0463.4: what is above the header is not data, and the report says how many rows it was.
5. MG-REQ-0463.5: `required`, a column or a list, leaves out each row where one of them is empty.
   The report gives their number and the first 20 as in MG-REQ-0461.4. Without `required`, no row
   with a value is left out.

- Kind: behavior
- Verify: test `mg_req_0463_header_and_totals`
- Depends: MG-REQ-0461
- Decision: 0144

### MG-REQ-0464 · A folder becomes the fewest true tables

From a folder or a set of files of any format of MG-REQ-0451, Mergus MUST propose tables from
the columns alone, the same for the same files on any machine:

1. MG-REQ-0464.1: names are compared without letter case, accents, and outer or repeated spaces,
   `_`, `-` and `.`. Each file or sheet is a set of names. The sets are taken from the largest to the
   smallest, then by path; each joins the first table with which it shares at least half of the
   names of the two together, or else starts a table.
2. MG-REQ-0464.2: a table is named after the folder when it is the only one, and otherwise after the
   longest text its file names share, or its first file.
3. MG-REQ-0464.3: the proposal is a matrix of files and columns: present, absent, or with values
   that do not fit. The person moves a file to another table, splits or joins two tables.
4. MG-REQ-0464.4: names that differ but compare equal are shown as one column, and confirming it
   writes `rename`. Similar names that do not compare equal are never joined by Mergus.
5. MG-REQ-0464.5: what is written is an ordinary source file whose `path` lists the globs or files.
   Loads never group again: a file that later matches the path follows MG-REQ-0456, and one that
   shares no column with its table fails, named, instead of adding empty rows.

- Kind: behavior
- Verify: test `mg_req_0464_folder_grouped_by_columns`
- Depends: MG-REQ-0455, MG-REQ-0463
- Decision: 0144
