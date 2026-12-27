# The texts of `mergus-source` (MG-REQ-1318).

source-source-incident = the extraction of source `{ $source_name }` stopped after { $failures } consecutive failures reading table `{ $table }`; it is not retried until the next trigger. Last failure: { $last }
source-engine-mismatch = source `{ $source_name }` declares engine `{ $declared }` but the engine that answers is `{ $detected }`
source-password = the workbook `{ $file }` has a password; open it in Excel, remove the password and save it
source-not-a-workbook = the file `{ $file }` is not an Excel workbook: it holds { $holds }; save it from Excel as `.xlsx`, or leave it out of `path`
source-no-value = { $count ->
        [one] 1 cell holds
       *[other] { $count } cells hold
    } no value: { $cells }; { $fix }
source-unfit = { $count ->
        [one] 1 cell does
       *[other] { $count } cells do
    } not fit the type of the column: { $cells }; no row of the file was loaded
source-several-sheets = several sheets of `{ $file }` hold a table; choose with one of these lines: { $sheets }
source-missing-sheet = `{ $file }` has no sheet `{ $sheet }`; it has { $sheets }
source-no-header = no row of sheet `{ $sheet }` of `{ $file }` is the header of a table; set `header_row` or `range`. Its first rows:{ $rows }
source-missing-required = sheet `{ $sheet }` of `{ $file }` has no column `{ $column }`, which `required` names; it has { $columns }
source-nothing-shared = `{ $file }` shares no column with its table, which has { $table }; it has { $columns }. Move it out of `path`, or give it a table of its own
source-malformed = file `{ $file }` cannot be read: { $message }; no row of it was loaded
source-encrypted = the Parquet file `{ $file }` is encrypted; Mergus does not read encrypted Parquet
source-unknown = the proposal has no such file or table
source-formats = a table holds files of one format
source-empty = a table needs at least one file
source-missing-delete-column = table `{ $table }` of source `{ $source_name }` declares `deletes = { "{" } column = { $column } { "}" }` but the source table has no column `{ $column2 }`
source-deletes-not-runnable = table `{ $table }` of source `{ $source_name }` declares `{ $option }` but { $reason }
source-null-keys = table `{ $table }` of source `{ $source_name }` has { $count } rows with a NULL in its key { $columns }; keyset chunks never read them, so the load stops. Declare a key whose columns are never NULL, or remove `key` so that the table loads whole
source-late-rows = table { $source_name }.{ $table }: { $count } rows older than { $since } arrived late; run mergus backfill --source { $source_name } --table { $table } --from { $oldest }
source-unreachable = source `{ $source_name }` cannot be reached: { $detail }
source-unreadable = the catalog of source `{ $source_name }` cannot be read: { $detail }
source-impact-unknown = the estimated rows and indexes of source `{ $source_name }` are unknown: { $reason }
source-not-a-directory = the location `{ $location }` of table `{ $table }` of source `{ $source_name }` does not exist or is not a directory
source-renumbered = { $file }: { $name } is stored as { $raw }, because { $taken } exists
source-rename-case = `rename` maps `{ $name }` to `{ $target }`, which equals the raw column `{ $existing }` but for letter case; rename it to `{ $existing }` exactly, or to another name
source-incremental-without-key = `{ $path }` line { $line }: table `{ $table }` of source `{ $source_name }` is incremental but declares no `key`
source-engine-not-allowed = `{ $path }` line { $line }: source `{ $source_name }` { $problem }
source-no-delete-policy = `{ $path }` line { $line }: table `{ $table }` of source `{ $source_name }` is incremental but declares no `deletes`; rows deleted in the source will not be seen
source-deletes-refused = `{ $path }` line { $line }: table `{ $table }` of source `{ $source_name }` declares `{ $option }` but { $problem }
source-pii-unknown-table = `{ $path }` line { $line }: `[pii]` key `{ $key }` of source `{ $source_name }` names table `{ $table }`, which the source does not declare under `[tables]`
source-pii-on-structural-column = `{ $path }` line { $line }: `[pii]` key `{ $key }` of source `{ $source_name }` blocks or pseudonymizes column `{ $column }`, the { $role } of table `{ $table }`; Mergus needs the real values of that column to resume a load, to find new rows and to detect deletes
source-pii-not-copied = `{ $path }` line { $line }: `[pii]` key `{ $key }` of source `{ $source_name }` blocks or pseudonymizes a column, but the source declares `{ $how }` and is not copied into raw, so the decision would not be applied; set `mode = "copy"` and `raw = true`
source-schema-change = table `{ $table }` of source `{ $source_name }` changed since its last load: { $changes }

source-no-raw-column = the raw table has no column `{ $name }`
source-no-compare-row = DuckDB returned no row of a compare
source-raw-rows-lack = the raw rows have no column `{ $name }`
source-no-version = DuckDB returned no version
source-version-not-text = `version()` returned no text
source-fix-formula = a formula has no stored value: open the file in Excel and save it
source-fix-errors = correct them, or set `errors = "null"` to read them as NULL
source-hidden-untold = { $place }: the file does not tell which rows are hidden; all are read
source-rows-unordered = the rows of sheet `{ $sheet }` are not in order
source-no-visible-sheet = { $file }: no visible sheet matches { $join }
source-sheet-without-table = { $file }: sheet `{ $sheet }` holds no table and is not read
source-holds-other-document = another kind of document
source-holds-opendocument = an OpenDocument file
source-holds-zip = a zip of other files
source-holds-web-page = a web page
source-holds-other-data = data of another kind
source-holds-text = text, such as CSV
source-not-read-as-text = a column was not read as text
source-record-cell = record { $record }, column `{ $column }`
source-no-json-layout = no JSON layout
source-name-count = DuckDB reads { $described } columns and the file names { $named }, so the names of its columns cannot be told
source-no-dialect = DuckDB found no CSV dialect
source-no-columns = the file has no column
source-not-a-type = `{ $data_type }` is not a DuckDB type
source-value-unfit = record { $record } has a value of column `{ $column }` that does not fit { $target }
source-no-cast = a value does not cast
source-field-count = its records have { $count } fields and `names` gives { $count2 }
source-no-delete-column = the rows have no delete column `{ $column }`
source-mark-not-a-value = the watermark `{ $watermark }` is not a value of the column `{ $column }`
source-compare-without-key = it has no `key` to compare
source-window-not-a-date = its incremental column is missing or not a date or time column
source-no-files = no files match { $globs }
source-no-count = the source returned no count
source-no-null-count = the count of NULL keys returned no row
source-delete-no-key = no `key`; `compare` compares the keys of the source with raw
source-delete-no-incremental = no `incremental`; the window is counted on a date or time incremental column
source-engine-forbidden = declares `engine`, which a `{ $kind }` source in `copy` mode must not declare
source-engine-missing-copy = is a `{ $kind }` source but declares no `engine`; a `{ $kind }` source in `copy` mode allows { $engines }
source-engine-missing = is read in `{ $mode }` mode but declares no `engine`; `{ $mode }` allows { $engines }
source-engine-refused = is read in `{ $mode }` mode on engine `{ $engine }`, which it does not allow; `{ $mode }` allows { $engines }
source-chunk-empty = a full chunk holds no row
source-chunk-no-key = the chunk has no key column `{ $name }`
source-key-not-bound = cannot bind a key value: { $error }
source-describe-no-text = `DESCRIBE` returned no text column `{ $name }`
source-listed = { $items }
source-more-cells = and { $more } more
source-cell = { $place }, { $cell }
source-cell-holding = { $place }, { $cell }: "{ $shown }"
source-above = { $place }: { $count ->
        [one] 1 row
       *[other] { $count } rows
    } above the header
source-outside = { $place }: { $count ->
        [one] 1 cell
       *[other] { $count } cells
    } outside `range`
source-left-out = { $place }: { $count ->
        [one] 1 row
       *[other] { $count } rows
    } left out, without `{ $required }`: { $left }
source-errors-null = { $place }: { $count ->
        [one] 1 cell
       *[other] { $count } cells
    } with an error read as NULL: { $cells }
source-uncomputed-null = { $place }: { $count ->
        [one] 1 cell
       *[other] { $count } cells
    } with a formula without value read as NULL: { $cells }
source-merged-first = { $place }: { $count ->
        [one] 1 cell
       *[other] { $count } cells
    } of a merged range read in its first cell only, as it is not text: { $cells }
source-hidden-rows = { $place }: { $count ->
        [one] 1 hidden row
       *[other] { $count } hidden rows
    } read
source-hidden-columns = { $place }: { $count ->
        [one] 1 hidden column
       *[other] { $count } hidden columns
    } read
source-or = { $others } or { $last }
source-role-key = key
source-role-incremental = incremental column
source-role-delete = delete column
source-column-type = column `{ $column }` changed type from `{ $old_type }` to `{ $new_type }`
source-column-gone = column `{ $column }` (`{ $old_type }`) was dropped or renamed
source-impact-unknown-value = unknown
source-impact-rows = up to { $rows }
source-impact-no-window = none
source-impact = source { $source_name }.{ $table }: estimated rows { $rows }, index { $index }, window { $window }, load { $load } ({ $connections } connections, { $chunk_rows } rows per chunk, pause { $pause } ms)
source-key-without-index = the key ({ $columns }) of table `{ $table }` of source `{ $source_name }` has no index in the source; suggested index: { $suggestion }
source-incremental-without-index = the incremental column ({ $columns }) of table `{ $table }` of source `{ $source_name }` has no index in the source; suggested index: { $suggestion }
source-engine-unidentified = source `{ $source_name }` declares engine `{ $declared }` but the engine that answers cannot be identified: { $detail }
source-common-numbers = numbers
source-common-dates = dates
source-common-times = times
source-common-booleans = booleans
source-common-text = text
