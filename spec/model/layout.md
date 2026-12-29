---
id: model-layout
title: How a published table is laid out in files
crate: mergus-adapter-ducklake
phase: "0.13"
status: draft
depends_on: [model-refresh, project-folder-config]
---

# File layout of published tables

A published table is a set of Parquet files. Queries that filter by a column skip the files,
and the row groups inside a file, whose values cannot match. The user chooses the columns;
Mergus writes them in DuckLake's own syntax and invents none (MG-REQ-0383).

```toml
[fact_sales]                                                          # its declaration has parts: {by: sale_date, every: month}
partitioned_by = ["year(sale_date)", "month(sale_date)", "country"]   # files
order_by = ["customer_id"]                                            # rows in a file
```

| `partitioned_by` entry | Files grouped by |
|---|---|
| a column, such as `country` | each value of the column |
| `year(c)`, `month(c)`, `day(c)`, `hour(c)` | that part of a date or timestamp column |
| `epoch_year(c)`, `epoch_month(c)`, `epoch_day(c)`, `epoch_hour(c)` | years, months, days or hours since 1970 |
| `bucket(n, c)` | n groups by the hash of the column |

### MG-REQ-0684 · The user chooses the partition columns

A model MAY set `partitioned_by`, a list of strings. Mergus MUST write the model's gold table
partitioned by exactly those entries, through DuckLake's `SET PARTITIONED BY`, in the order
given:

1. MG-REQ-0684.1: each entry is a column of the model's output, or one of the partition
   functions DuckLake accepts at the pinned version, applied to such a column, written as
   DuckLake writes it. At the version pinned by phase 0.13 these are the entries of the table
   above. The date functions need a `DATE` or `TIMESTAMP` column, and `n` is a positive
   integer.
2. MG-REQ-0684.2: any other entry, a column that is not in the output, a type the function
   does not take, and a duplicate entry are each a validation error with the next free
   `MG-06xx` code and exit code 1. It names the model and the entry, and lists the accepted
   functions. It is raised by `mergus validate`, before any run.
3. MG-REQ-0684.3: without `partitioned_by`, a model with `parts` and `every` is partitioned by the
   parts of its `by` column down to that unit: `year` gives `year(c)`; `quarter` and
   `month` give `year(c), month(c)`; `week` and `day` give `year(c), month(c), day(c)`. A model
   with neither is not partitioned. `partitioned_by = []` turns partitioning off.
4. MG-REQ-0684.4: a change of `partitioned_by` applies to the files written from the next
   publication on. Files already written keep their layout until they are rewritten.
5. MG-REQ-0684.5: `partitioned_by` changes no row of the table and does not enter the
   fingerprint (MG-REQ-0711); it enters the definition hash, so that a promotion carries it.

- Kind: behavior
- Verify: test `mg_req_0684_partitioned_by_written_to_ducklake`
- Decision: 0109, 0201

### MG-REQ-0685 · Rows ordered inside the files

A model MAY set `order_by`, a non-empty list of columns of its output. Mergus MUST write the
rows of each data file of the model's gold table sorted by those columns, ascending, nulls
last, so that the minimum and maximum of each row group narrow:

1. MG-REQ-0685.1: without `order_by`, a model with `parts` is written sorted by their
   columns; a model with neither is written in no particular order.
2. MG-REQ-0685.2: a name that is not a column of the output, and a duplicate, are each a
   validation error with the next free `MG-06xx` code and exit code 1.
3. MG-REQ-0685.3: `order_by` is a property of the files, never of the rows a query returns
   (MG-REQ-0638), and like `partitioned_by` it enters the definition hash only.

- Kind: behavior
- Verify: test `mg_req_0685_rows_sorted_in_files`
- Decision: 0109, 0201

### MG-REQ-0686 · Layouts that make small files are named

After each publication, Mergus MUST warn, with a `diagnostic` warning that has the next free
`MG-06xx` code, when a table's layout made too many small files:

1. MG-REQ-0686.1: the warning is raised when the publication wrote more than 1,000 data files
   for the table, or more than 10 files whose median size is under 8 MiB.
2. MG-REQ-0686.2: it names the model, the number of files and their median size, and gives
   the fix: a coarser date part (`month` instead of `day`), or `bucket(n, c)` instead of a
   column with many values, or that column in `order_by` instead.
3. MG-REQ-0686.3: the warning never blocks the publication.

- Kind: behavior
- Verify: test `mg_req_0686_small_file_layout_warned`
- Decision: 0109
