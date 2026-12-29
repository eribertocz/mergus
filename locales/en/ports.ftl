# The texts of `mergus-ports`: why the outside world did not answer (MG-REQ-1318).

## The errors

ports-not-found = `{ $target }` was not found: { ports-cannot-it }
ports-unreachable = `{ $target }` cannot be reached: { ports-cannot-it }{ ports-explained }
ports-storage-full = the disk or the quota is full: { ports-cannot }{ ports-explained }
ports-access-denied = access to `{ $target }` was denied: { ports-cannot-it }{ ports-explained }
ports-undecodable = `{ $target }` cannot be decoded: { ports-cannot-it }{ ports-explained }
ports-failed = { ports-cannot }: { $detail }
ports-timed-out = `{ $target }` took too long: { ports-cannot-it }
ports-stopped = `{ $target }` did not finish within { $after } and was stopped: { ports-cannot-it }
ports-conflict = `{ $target }` already exists or changed since it was read
ports-refused = { $detail }
ports-unsupported-type = `{ $name }` is not a DuckDB column type Mergus can create
ports-store-not-connected = PostgreSQL did not open the store with the connection of its secret{ $place ->
    [none] { "" }
   *[other] {" "}(`{ $place }`)
  }
ports-extension-unavailable = the DuckDB extension `{ $extension }` is not in `{ $directory }` and cannot be downloaded from `{ $host }`
ports-extension-rejected = the DuckDB extension `{ $extension }` in `{ $directory }` failed DuckDB's signature check: { $detail }; delete its cached file so that it is downloaded again
ports-unverified-tls = the PostgreSQL connection `{ $connection }` sets `sslmode={ $sslmode }`, which does not verify the server's certificate and host name; only a local connection may, so use `sslmode=verify-full`
ports-unencrypted-catalog = the data of the store `{ $catalog }` is not encrypted, and the project says that it is
ports-contended = other programs were writing to the same place each time that Mergus tried, and nothing was written: { $detail }
ports-encrypted-catalog = the data of the store `{ $catalog }` is encrypted, and the project says that it is not
ports-moved-without-data = the store was moved without all its data: `{ $file }` is not in the folder `{ $folder }`, and nothing was changed; copy the whole folder of the store again
ports-other-data-path = the store's catalog remembers its data in `{ $remembered }`, and the project gives `{ $given }`; set `data` of `[warehouse]` to the folder that holds the data
ports-session-parameter-set = the connection value of source `{ $source_name }` already sets `{ $parameter }`, which Mergus sets for every source session
ports-python-not-found = no Python interpreter was found; tried { $searched }
ports-python-syntax = { $detail }
ports-cancelled = the operation was cancelled
ports-lock-refused = the locked session refused the statement: { $access }
ports-asked-file = it asked to read or write a file
ports-asked-url = it asked to reach a URL
ports-asked-attach = it asked to attach a database
ports-asked-install = it asked to install an extension
ports-asked-load = it asked to load an extension
ports-asked-setting = it asked to change a setting
ports-could-not-reach = `{ $host }` could not be reached: { $detail }
ports-could-not-write = `{ $path }` could not be written: { $detail }
ports-unconfined-missing = a Polars model runs only in a confined process: this machine cannot confine a process: { $mechanism ->
    [none] a mechanism for this operating system
   *[other] { $mechanism }
  } is not available ({ $detail })
ports-unconfined-unreadable = a Polars model runs only in a confined process: a confined process cannot read `{ $path }`; to allow it, run: { $command }

## What failed: a port and what it was doing

ports-port = { $port ->
    [file-system] the file system
    [network] the network
    [object-store] the object store
    [source] the source connector
    [database] the database
    [sql-parser] the SQL parser
   *[process] the operating system
    [python] the Python runner
    [environment] the environment
    [keychain] the keychain
    [random] the random numbers
  }
ports-cannot = { ports-port } cannot { $operation ->
    [answer-from] answer from
    [append] append
    [attach] attach
    [connect-to] connect to
    [copy] copy
    [create] create
    [delete] delete
    [describe] describe
    [draw] draw
    [enter] enter
    [find] find
    [flush] flush
    [get] get
    [interrupt] interrupt
    [list] list
    [lock] lock
    [open] open
    [parse] parse
    [put] put
    [read] read
    [receive-from] receive from
    [remove] remove
    [rename] rename
    [resolve] resolve
   *[run] run
    [send-request-to] send a request to
    [send-to] send to
    [start] start
    [stop] stop
    [wait-for] wait for
    [write] write
  } `{ $target }`
ports-cannot-it = { ports-port } cannot { $operation ->
    [answer-from] answer from
    [append] append
    [attach] attach
    [connect-to] connect to
    [copy] copy
    [create] create
    [delete] delete
    [describe] describe
    [draw] draw
    [enter] enter
    [find] find
    [flush] flush
    [get] get
    [interrupt] interrupt
    [list] list
    [lock] lock
    [open] open
    [parse] parse
    [put] put
    [read] read
    [receive-from] receive from
    [remove] remove
    [rename] rename
    [resolve] resolve
   *[run] run
    [send-request-to] send a request to
    [send-to] send to
    [start] start
    [stop] stop
    [wait-for] wait for
    [write] write
  } it
ports-explained = { $explained ->
    [yes] : { $detail }
   *[no] { "" }
  }

## What it was working on

ports-a-child-process = a child process
ports-this-executable = the executable of this process
ports-current-directory = the current directory
ports-a-secret = a secret
ports-process-sid = the SID of the process token
ports-python-tree = the tree of a Python file

## Why it failed

ports-why-shorter = it is shorter than the part to keep
ports-why-no-file-name = it has no file name
ports-why-no-directory = it is not a directory
ports-why-no-duckdb = it is not a DuckDB database
ports-why-keychain-unreached = the keychain cannot be reached
ports-why-no-text = the value is not valid text
ports-why-keychain-refused = the keychain refused the operation
ports-why-invalid-request = the request is not valid
ports-why-unsaid = the system does not say it
ports-why-no-pipes = it has no pipes
ports-why-unreadable-output = its output cannot be read
ports-why-none = this port has none
ports-why-not-detached = these processes cannot outlive this one
ports-why-archive-lacks = the archive has no `{ $program }`
ports-change-list = `to_json({ $column }) AS { $column }` to keep it whole, as text, or `unnest({ $column }) AS { $column }` for one row per element
ports-change-nested = `to_json({ $column }) AS { $column }` to keep it whole, as text
ports-change-other = `CAST({ $column } AS VARCHAR) AS { $column }` to keep it as text
ports-no-limit = cannot limit a connection to `{ $shown }`
ports-no-macro-files = this database cannot run macro files
ports-no-second-connection = this connection cannot open another to its database
ports-no-describe-query = this connection cannot describe `{ $sql }`
ports-duckdb-path-not-unicode = the DuckDB file `{ $path }` is not valid Unicode
ports-why-answered = it answered { $status }
ports-why-redirects = too many redirects
ports-no-create-stream = this file system cannot create `{ $path }` as a stream
ports-no-create-conditionally = this file system cannot create `{ $path }` conditionally
ports-no-remove-directory = this file system cannot remove the directory `{ $path }`
ports-no-rename = this file system cannot rename `{ $from }` to `{ $to }`
ports-no-rename-directory = this file system cannot rename the directory `{ $from }` to `{ $to }`
ports-no-describe = this file system cannot describe `{ $path }`
ports-metadata-not-text = the metadata of the DuckLake catalog is not text
ports-no-write-conditionally = this object store cannot write `{ $key }` conditionally
ports-not-confined = these processes cannot be confined
ports-why-no-tree = not a Python tree: { $error }
ports-why-tree-version = Python tree version { $found } is not { $expected }
ports-why-it-failed = it failed: { $error }
ports-why-no-paths = it does not say where its files are: { $error }
ports-duckdb-cannot-run = the database cannot run a statement: DuckDB failed: { $error }
ports-location-not-unicode = the location `{ $path }` is not valid Unicode
ports-why-duckdb-failed = DuckDB failed: { $error }
ports-temporary-not-unicode = the temporary directory `{ $path }` is not valid Unicode
ports-extensions-not-unicode = the extension directory `{ $path }` is not valid Unicode
ports-memory-limit = DuckDB gave `{ $memory }` as its `memory_limit`
ports-keychain-entry = the keychain entry of service `{ $service }` and account `{ $account }`
ports-why-no-http-method = `{ $method }` is not an HTTP method
ports-the-server = the server
ports-why-printed = it printed { $error }
ports-python-not-recorded = no Python environment is recorded for { $system } on { $processor }
ports-why-stopped = it stopped
ports-why-no-versions = it does not report its versions: { $error }
ports-wrong-sha = `{ $archive }` of `{ $host }` has the SHA-256 { $found }, not the recorded { $recorded }
ports-uv-cannot-run = `uv` cannot be run: { $error }
ports-uv-failed = `uv` failed: { $detail }
ports-why-process-id = process id { $pid }
ports-parser-not-open = the SQL parser cannot read a statement: it is not open
ports-parser-cannot-read = the SQL parser cannot read a statement: { $error }
ports-no-select-list = this parser cannot parse a select list

ports-why-archive-unreadable = the archive is not readable
ports-said = { $said }
ports-of-archive = `{ $archive }`: { $error }
