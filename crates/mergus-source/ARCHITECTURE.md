# mergus-source architecture

## Main types

| Item | Role |
|---|---|
| `check_sources` | Every problem of the sources of a `Configuration` |
| `SourceProblem`, `Severity` | One problem: code, severity (`Error`, which fails validation, or `Warning`), file, line, key and message |
| `SourceKind` | `database`, `files` or `rest` (MG-REQ-0401) |
| `Mode` | `copy`, `connect` or `live`, and the engines each allows for each kind (MG-REQ-0409) |
| `attach_duckdb_file`, `attach_postgres` | Attach a database source read-only and identify its engine (MG-REQ-0421, MG-REQ-0410) |
| `AttachedSource`, `DatabaseEngine` | The connection, the alias and the `EngineIdentity` of an attached source; `postgresql` or `duckdb`, the databases Mergus reads (MG-REQ-0409.4) |
| `declared_tables`, `DeclaredTable` | The tables a source declares, with their key and incremental column (MG-REQ-0402) |
| `RawTables` | The raw tables a declared table lands in (MG-REQ-0403) |
| `read_table`, `TableReader` | The chunks of one table, read on demand (MG-REQ-0404, MG-REQ-0411, MG-REQ-0417) |
| `ReadOptions`, `Projection` | The caller's columns, incremental mark and chunk size |
| `extract_source`, `TableExtraction` | Every declared table of a source, with its raw tables |
| `ConnectError` | `EngineMismatch` (`MG-0404`) or a `PortError` |
| `SourceCare`, `Load`, `Budget` | The care options of a source with their defaults, and its budget (MG-REQ-0426, MG-REQ-0427) |
| `Brake`, `read_with_brake`, `SourceIncident` | The pace of the reads of a source, and the stop after three failures (`MG-0406`, MG-REQ-0428) |
| `Window`, `LoadKind`, `wait_for_window` | When a full load or a backfill may start (MG-REQ-0430) |
| `check_indexes`, `IndexWarning` | Keys and incremental columns without an index (`MG-0407`, MG-REQ-0431) |
| `InspectError`, `ImpactUnknown` | A source `doctor` cannot reach or read (`MG-0408`), and the warning of `plan` for one (`MG-0409`, MG-REQ-0432.2) |
| `source_impact`, `TableImpact` | What reading each table costs the source (MG-REQ-0432) |
| `PG_INDEXES`, `SCHEMA_INDEXES`, `PG_ESTIMATES`, `SCHEMA_ESTIMATES` | The fixed statements of the index check and the estimates, so that tests can record their answers |
| `copied_tables` | The tables copied into raw: none of a `connect` or `live` source (MG-REQ-0405) |
| `source_columns`, `SourceColumn` | The columns of a source table and their DuckDB types, from `DESCRIBE` |
| `breaking_changes`, `ColumnChange`, `SchemaChange` | The dropped, renamed or retyped columns since the last load, which stop the table (`MG-0405`, MG-REQ-0407) |
| `extract_source_timed`, `SourceExtraction`, `TableRead` | A source read with its changes checked and each table's read times and spread (MG-REQ-0419) |
| `load_options`, `LoadOptions`, `DeletePolicy`, `DeleteCheck` | A table's `overlap`, `deletes`, `delete_check` and `delete_window` |
| `IncrementalReader`, `Start`, `Chunk` | An incremental read whose position moves on commit (MG-REQ-0412, MG-REQ-0413, MG-REQ-0418) |
| `IncrementalReader::watermark`, `Temporal` | The watermark of committed rows in DuckDB's text (MG-REQ-0412.1, MG-REQ-0413) |
| `Comparison` | The deletes and very late rows a `compare` found (MG-REQ-0415.3, MG-REQ-0420) |
| `ExtractError`, `LateRows` | `MG-0411`, a missing delete column, `MG-0413`, and the `MG-0412` warning |
| `list_files`, `FileTable`, `Listing`, `ListedFile`, `ListingError`, `hive_partitions` | The files of a file table through the `FileSystem` port's `entry` and `list_dir`, and its hive columns (MG-REQ-0452, `MG-0414`); the walk and the globs are documented in `listing.rs` and `glob.rs` |
| `RawNames`, `RawColumn`, `Assigned`, `Renumbered`, `RenameCase` | The raw names of the columns of a file: kept as the file gives them, held once given, numbered when taken (MG-REQ-0455, `MG-0419`) |
| `describe_workbook`, `read_workbook`, `ExcelScan`, `ExcelOptions`, `ExcelFile`, `ExcelField`, `ExcelRead`, `KnownNames`, `Area`, `ExcelError` | An Excel file, first described, then read in the types of raw (MG-REQ-0461 to MG-REQ-0463). Only `excel/workbook.rs` knows `calamine`, and `excel/hidden.rs` reads the hidden rows and columns it does not give |
| `ColumnStats`, `Cells`, `CellRef`, `TextForms`, `in_forms`, `form_stats`, `formed_batch`, `FormedColumn` | What the cells of a column hold: its type, and up to 20 of the cells that do not fit it; the forms `dates` and `decimal`, also for CSV files |
| `propose_tables`, `FoundTable`, `FolderProposal`, `ProposedTable`, `ProposedColumn`, `Presence`, `ChangeRefused` | A folder grouped into tables by its columns (MG-REQ-0464) |
| `file_options`, `FileOptions`, `FileFormat`, `Vanished`, `CsvOptions` | The options of a file table |
| `sniff_dialect`, `file_columns`, `read_file`, `FileScan`, `Dialect`, `FileColumn`, `ReadColumn`, `FileReadError`, `json_layout`, `refuse_encrypted`, `common_type`, `lossless`, `witness`, `sql_type` | One file read by DuckDB, strictly, its dialect sniffed over the whole file, each value `TRY_CAST` with a flag column naming the first that does not cast or loses what a cast back to its `witness` type keeps (`MG-0417`), an encrypted Parquet footer (`PARE`) refused (`MG-0418`, MG-REQ-0454); `common_type` joins types only by the widenings of MG-REQ-0456.3, else `VARCHAR`; `sql_type` lets only a quote-aware, balanced type text into SQL |

## Data flow

1. The caller reads the project with `mergus_project::read_configuration`; only a valid
   configuration is checked, so every value has the type of its schema.
2. `check_sources` takes each source in the order of the configuration and reads its file
   again through the `FileSystem` port, only to find the line of each key with
   `mergus_project::key_line`.
3. For a source of a known kind it checks the `engine` against the `mode` (default `copy`),
   then each table that declares `incremental`: a missing `key` is an error, a missing
   `deletes` a warning. The line is that of `engine`, of `mode` when no engine is declared,
   or of `incremental`.
4. For a `copy` source of `kind = "database"` the engine is required and must be
   `postgresql` or `duckdb`; a missing one is located at `kind`.
5. The problems of a source are sorted by line, code and key, so their order does not
   depend on the order of the keys in memory (MG-REQ-0005).

## Attaching a database source

1. `attach_duckdb_file` and `attach_postgres` open a connection whose own database is in
   memory, so nothing is ever written to a DuckDB file of a source.
2. A DuckDB file is attached with the `Database` port's `attach_duckdb_file`; a refused
   attach is an engine that cannot be identified. Then `SELECT version()` gives the bundled
   DuckDB's version.
3. PostgreSQL is attached with the port's `attach_postgres`; a failure there is a
   `PortError`. Then `SELECT * FROM postgres_query(?, ?)` runs `SELECT version()` on the
   server; an answer that does not start with `PostgreSQL` is another engine, and a failed
   query an engine that cannot be identified. On a mismatch the source is detached.

## Reading a table

1. `declared_tables` reads the `tables` object of the validated source file, sorted by
   name; a `key` is one column or a list.
2. `read_table` builds `SELECT <columns> FROM "<alias>"."<table>"`. The columns are `*`, or
   the caller's list followed by the key and incremental columns it lacks, each quoted.
3. When the table declares `incremental` and the caller gives a mark, `"<incremental>" >= ?`
   is added; the mark is inclusive so that a row at the mark is never missed.
4. When the caller gives a chunk size and the table has a key, each chunk adds
   `ORDER BY <key> LIMIT ?` and, after the first, `<key> > ?` (a row comparison for a
   composite key) bound to the key of the last row read. A chunk shorter than the size is
   the last. Each chunk is one statement, so no transaction outlives it.
5. A key value is bound with its Arrow type when `SqlValue` has one, and as text otherwise.

## Taking care of the source

1. `SourceCare::of` reads `connection`, `replica`, `load`, `max_connections`, `window` and
   `query_timeout` of a validated source file, with their defaults for the environment.
2. `SourceCare::extraction_reference` is the secret reference the caller resolves: the
   replica's when there is one. `SourceCare::postgres_source` builds the `PostgresSource` of
   the `Database` port with the budget's connections and `query_timeout`, which the port
   sets as `pg_pool_max_connections` and `pg_statement_timeout_millis` (MG-REQ-0196.3).
3. `read_with_brake` reads the chunks of `read_table` with the `Brake`'s chunk rows, the
   budget's, sleeping on the `Clock` port for the `Brake`'s pause before each chunk but the
   first, and measuring each chunk on the monotonic clock. The running median is the lower middle of the sorted latencies of the
   chunks before; an extra pause below 1 ms is dropped so that halving ends. A failed chunk
   is sent again by `TableReader::retry`, from the same key.
4. `wait_for_window` reads the wall clock and sleeps until the window's start, in UTC, so
   that the result does not depend on the machine's time zone (MG-REQ-0005).
5. The index check and the estimates send a fixed PostgreSQL text through `postgres_query`
   once per source, and choose the schema with a bound parameter in the DuckDB query around
   it (MG-REQ-0007); the answer is grouped by table. A table is in the schema `public`, where
   DuckDB's `postgres` extension reads `<alias>.<table>`. An index covers columns when its
   leading columns are those columns, in their order (MG-REQ-0431.4).

## Source changes and read times

1. `copied_tables` is `declared_tables` for a `copy` source, the default, and empty for a
   `connect` or `live` source; `extract_source` and `extract_source_timed` read only these,
   so such a source returns no table and sends no statement (MG-REQ-0405). `extract_source`
   does without the check and the times below.
2. For each copied table, `extract_source_timed` first runs
   `SELECT column_name, column_type FROM (DESCRIBE "<alias>"."<table>")`, which resolves the
   table as the read does, and compares the columns with those of the last load the caller
   gives. Each column of the last load that is missing, or whose type text differs, is a
   `ColumnChange`; an added column is not one, nor is anything at a first load (empty last
   columns). A table with changes becomes a `SchemaChange` and is not read; the other
   tables go on (MG-REQ-0407).
3. The wall clock of the `Clock` port is read just before the first statement of a table,
   its `DESCRIBE`, and just after its last one (MG-REQ-0419.1). `spread` is the latest end minus the
   earliest start, zero if the wall clock went backwards (MG-REQ-0419.2). No official DuckDB
   page documents a snapshot shared by several attached PostgreSQL tables, so every source
   records times (MG-REQ-0419.3).

## Incremental reads

1. `IncrementalReader::open` reads the columns with `DESCRIBE`; a missing `column:<name>`
   stops it with `MG-0411`, an unrunnable `compare` or `delete_window` with `MG-0413`.
2. The start of the reads is computed in Rust: `Temporal` parses the watermark, subtracts
   the overlap (whole days, rounded up, from a `DATE`) and writes DuckDB's text, bound as
   `>= ?`. Other types are bound as the watermark itself.
3. `next_chunk` reads from the committed position; `committed` moves it. A chunk shorter
   than the chunk size is the last.
4. `watermark` takes the largest value in Arrow's row format, skipping NULL, and asks DuckDB
   `SELECT CAST(COALESCE((SELECT <col> FROM <table> WHERE false), ?) AS VARCHAR)`: the bound
   text is cast to the column's type with no type name in the SQL.
5. `compare` sends `SELECT <key>, <incremental>`, with `>= now − delete_window` for a
   temporal column, and compares keys in Arrow's row format: raw rows the source lacks are
   deletes; source rows raw lacks, older than the start of the reads, are very late rows.

## Dependencies

- `mergus-ports`: the ports and `PortError`; `arrow`: the rows and the keys of chunks.
- `mergus-project`: `Configuration` and `Source`, the validated source files, and
  `key_line`, the line of a key, so that this crate parses no TOML (MG-REQ-0186).
- `serde_json`: the JSON values of those files; `thiserror`: derives the errors.
- `calamine`, `zip`, `cfb`: Excel files; `icu_normalizer`: names without accents.
- Dev-dependencies only: `mergus-sim`, the simulated ports of the tests; `mergus-ports` with
  `real`, the real DuckDB; `proptest`.
