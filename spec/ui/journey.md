---
id: ui-journey
title: The whole journey of a person, from an empty screen to a table in use
crate: none
phase: "0.11"
status: draft
depends_on: [ui-first-table, ui-sections, ui-map, run-scheduler]
---

# The journey

This is the thread of the UI: a person who opens Mergus for the first time reaches a table that is
true, refreshes itself and is in use, without a terminal and without a file edited by hand.

| Step | What the person does in 0.11 | Later |
|---|---|---|
| Start | Creates a project, tries the example, or opens one (MG-REQ-1461) | |
| Connect | Files, PostgreSQL, a DuckDB file (MG-REQ-1451, MG-REQ-1459) | Other databases and APIs: 0.14 |
| Choose | Sheets, tables, columns; key and personal data any day, from the column (MG-REQ-0464, MG-REQ-1451, MG-REQ-1473) | |
| Bring | Follows the load, looks at raw whole (MG-REQ-1444, MG-REQ-1460) | |
| Transform | Publishes as it is, or sees the result and the code of a model (MG-REQ-1465, MG-REQ-1460) | Writes models: 0.12 (MG-REQ-1408) |
| Check | Sees the tests, their history and the rows that fail (MG-REQ-1449) | Writes tests: 0.12 |
| Publish | Sees the plan, then all or nothing (MG-REQ-1444) | Compares, promotes, goes back: 0.12 (MG-REQ-1445) |
| Keep alive | Says when it runs and who is told of a failure (MG-REQ-1462) | |
| Repair | Follows an incident to its cause and its way out (MG-REQ-1446) | Repairs a model on the screen: 0.12 |
| Trust | Flow, lineage of a column, what breaks (MG-REQ-1448, MG-REQ-1450) | Time machine, trust page: 0.12 |
| Use | Opens the table in another tool or downloads it (MG-REQ-1463) | Inside Ceyx: 1.1 |

### MG-REQ-1461 · A project begins on the screen

Outside a project, `mergus ui` MUST open a first page in place of stopping, with one main action:

1. MG-REQ-1461.1: "Create a project" asks only for a name. The folder proposed is
   `<current directory>/<name>`, shown whole and open to change. It does what `mergus init` does,
   with the same refusals, and goes on to "Add data". One line says where the data is kept, with "Change" (MG-REQ-0538.6).
2. MG-REQ-1461.2: "Try the example" does what `mergus init --demo` does in a folder of its own, which the
   page names, so that a person sees a finished project before bringing data.
3. MG-REQ-1461.3: "Open a project" lists the last ten opened by this user, newest first, with their
   folder; one that is gone says so and can be taken off the list. The list is kept in the user
   configuration folder of Mergus and holds only names and paths.
4. MG-REQ-1461.4: until a project is open the server answers only this page and its three actions,
   under MG-REQ-1431, and writes only the folder confirmed. With `--no-open`, `--json` or no
   terminal, `mergus ui` outside a project stops as every command does.

- Kind: behavior
- Verify: test `mg_req_1461_project_created_or_opened_from_the_ui`
- Depends: MG-REQ-1301, MG-REQ-1302, MG-REQ-1430, MG-REQ-1431
- Decision: 0170

### MG-REQ-1462 · When it runs, and who is told

After the first publication, the UI MUST let a person say when the project runs, later in Runs
(MG-REQ-1444.7), and who hears of a failure, later in Settings (MG-REQ-1447.4):

1. MG-REQ-1462.1: the choices are: only by hand (the default); every day, chosen weekdays or every
   hour, at a time; when a source has new data; and a `cron` expression behind "Advanced". Before
   saving, the page shows the next three runs with their date and the time zone, which starts from
   the one of the computer.
2. MG-REQ-1462.2: saving writes `[schedule]` and `[[triggers]]` of `project.toml` (MG-REQ-0733) with the
   protection of MG-REQ-1434 and starts `mergus schedule` for `prod` as a process of its own, which
   closing the page or `mergus ui` does not stop. A schedule already running takes the change.
3. MG-REQ-1462.3: the page tells the truth about it: running since when; or stopped, with the action
   that starts it. It says that nothing runs while this computer is off or asleep, and
   `mergus ui` starts again a schedule that the person had left on.
4. MG-REQ-1462.4: missed runs are one line on Home, with how many and since when, and one "Run now",
   which runs once. Nothing is run in silence for the hours missed.
5. MG-REQ-1462.5: for alerts the page asks for the address of a channel of Slack, of Teams or of any other
   tool (`[alerts] webhook`, a secret stored as MG-REQ-1009 says), and `[alerts] format` tells which:
   `mergus`, the default, `slack` or `teams`, with the cause, what it affects and the way out in
   words. "Send a test" shows the answer of the channel. Only a failure, a late table and their
   solution are told, never each good run.
6. MG-REQ-1462.6: with "when a source has new data", the page says how often Mergus looks, and names the
   sources it looks at and those it cannot look at, with the reason (MG-REQ-0733.4). For the latter it
   offers a time.

- Kind: behavior
- Verify: test `mg_req_1462_schedule_and_alerts_set_from_the_ui`
- Depends: MG-REQ-0733, MG-REQ-0748, MG-REQ-0750, MG-REQ-1009, MG-REQ-1124, MG-REQ-1434
- Decision: 0170, 0185

### MG-REQ-1463 · A table is taken to where it is used

The page of a published table MUST give it to the person and to their tools:

1. MG-REQ-1463.1: "Download" gives CSV (UTF-8, RFC 4180), Excel (`.xlsx`), Parquet or a DuckDB database (`.duckdb`). The person ticks which
   published tables: one, several or all, the one of the page ticked first. Excel writes one file with a sheet per table and DuckDB one
   file with them all; CSV and Parquet write one file per table, together in a `.zip` when there are several. Of one table it gives all
   the rows or those the view filters, and it says how many rows of each before it starts. CSV offers its separator: comma by
   default, semicolon, tab or `|`. A `.duckdb` file keeps the types, and the page says that it is a copy of this moment and is not
   encrypted. The rows and values are those of the manifest shown: what a table publishes protected is protected in the file.
2. MG-REQ-1463.2: an Excel sheet holds at most 1,048,576 rows with its header, 16,384 columns and 32,767
   characters in a cell. A table with more than 1,048,575 rows is written in several sheets of one file, each with the header, and the page
   says before how many sheets and that a total over them is the person's to add. A table over one of the other two limits is not cut: the
   page says which and offers the other formats. CSV, Parquet and DuckDB have no limit of their own but the space on the disk.
3. MG-REQ-1463.3: numbers, dates and texts reach Excel as such, with no digit lost: a number of more
   than 15 digits is written as text, and the page says for which columns. A text is never written as
   a formula.
4. MG-REQ-1463.4: the file is written as the rows are read, so that memory does not grow with the table,
   and "Stop" leaves no half file.
5. MG-REQ-1463.5: only published tables are downloaded, never raw or an intermediate model. A download is
   an entry of the audit log with the table, the number of rows and the actor.
6. MG-REQ-1463.6: "Open in another tool" gives the text to copy that reads the table with DuckDB, Python and
   Ceyx, with no secret in it.
7. MG-REQ-1463.7: `mergus export <table>... --to <file> [--env <name>]`, or `--all` instead of the names, writes the same file, its format
   from the extension; `.zip` needs `--format csv` or `--format parquet`, and `--separator` belongs to CSV. It replaces an existing file
   only with `--force`.
- Kind: behavior
- Verify: test `mg_req_1463_published_table_downloaded_whole`
- Depends: MG-REQ-1405, MG-REQ-1433, MG-REQ-1460
- Decision: 0170, 0191
