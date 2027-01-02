# The texts of `mergus-adapter-ducklake` (MG-REQ-1318).

adapter-ducklake-port = DuckLake storage failed: { $error }
adapter-ducklake-unsupported-mode = the DuckLake adapter does not implement write mode `{ $detail }`
adapter-ducklake-unsupported-type = the DuckLake adapter does not store column `{ $column }` of type `{ $data_type }`
adapter-ducklake-unknown-version = the DuckLake catalog has no snapshot `{ $value }`
adapter-ducklake-overtaken = another publication of this environment was committed since this one began
adapter-ducklake-unexpected-rows = DuckDB answered `{ $detail }` with rows of an unexpected shape

adapter-ducklake-reader-stopped = the reader stopped
adapter-ducklake-no-thread = no thread to read with: { $error }
adapter-ducklake-read-stopped = the read of a table stopped
adapter-ducklake-view-of-a-person = the view `{ $name }` of the store was not made by Mergus, which leaves it as it is: { $said }
