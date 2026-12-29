---
id: project-extensions
title: DuckDB extensions a project declares
crate: mergus-project
phase: "0.14"
status: draft
depends_on: [project-project-toml, MG-REQ-0194]
---

# Declared extensions

A project that needs functions DuckDB does not ship, such as spatial functions, declares the
extension once. Mergus installs it and loads it; no step ever does.

```toml
# project.toml
[extensions]
duckdb = ["spatial"]
```

```sql
SELECT id, ST_Distance(location, ST_Point(-77.03, -12.04)) AS distance
FROM _step1
```

### MG-REQ-0378 · Extensions are declared in the project

`project.toml` MAY hold `[extensions] duckdb`, a list of extension names without duplicates.
Mergus MUST install and load each declared extension as MG-REQ-0194.1 to MG-REQ-0194.3
define, in every connection that prepares or runs the SQL of a model or a check:

1. MG-REQ-0378.1: the allowed names are `spatial`. Any other name is a validation error with
   the next free `MG-03xx` code and exit code 1 that lists the allowed names.
2. MG-REQ-0378.2: `INSTALL` and `LOAD` in user SQL stay rejected (MG-REQ-0308).
3. MG-REQ-0378.3: the declared names and the version DuckDB reports for each enter the
   fingerprint (MG-REQ-0711) of every model, with the version of DuckDB.
4. MG-REQ-0378.4: the table functions of an extension stay rejected by MG-REQ-0606.1, and its other functions are on the list of that rule, so
   `ST_Read` and the other file readers of `spatial` cannot be called from a model.

- Kind: behavior
- Verify: test `mg_req_0378_declared_extensions_loaded`
- Decision: 0107, 0201

### MG-REQ-0379 · extension

`mergus extension add <name>`, `mergus extension remove <name>` and `mergus extension list`
MUST change and show `[extensions] duckdb`, so that no user edits the file by hand:

1. MG-REQ-0379.1: `add` checks the name (MG-REQ-0378.1), installs the extension, writes the
   list in name order in the canonical form (MG-REQ-0318) and is idempotent. When the
   extension cannot be downloaded nothing is written, and the error is the one of
   MG-REQ-0194.3.
2. MG-REQ-0379.2: `remove` writes the list without the name, then validates the project and
   reports every step that no longer prepares. It is idempotent.
3. MG-REQ-0379.3: `list` shows each allowed name, whether the project declares it, and the
   installed version or `not installed`. With `--json` it emits the same content as events.

- Kind: behavior
- Verify: test `mg_req_0379_extension_add_remove_list`
- Decision: 0107

### MG-REQ-0380 · A missing extension is named

When a step does not prepare because a function is unknown, and an allowed extension that
the project does not declare provides a function of that name, the error MUST name the
extension and give the fix `mergus extension add <name>`. The names of the functions of each
allowed extension are recorded in the binary for the pinned DuckDB version.

- Kind: behavior
- Verify: test `mg_req_0380_missing_extension_named`
- Decision: 0107

### MG-REQ-0381 · Geometry columns

With `spatial` declared, a column of type `GEOMETRY` MUST be stored in raw, work and gold as
any other column:

1. MG-REQ-0381.1: a `GEOMETRY` column cannot cross to a Polars step: it is the error of
   MG-REQ-0634.3, with the fix "convert the column with `ST_AsWKB` before the Polars step
   and with `ST_GeomFromWKB` after it".
2. MG-REQ-0381.2: in the catalog a `GEOMETRY` column maps to `unsupported` with its warning
   (MG-REQ-0215), until Menura defines a logical type for it.
3. MG-REQ-0381.3: `preview` and every report show a geometry value as its well-known text.
4. MG-REQ-0381.4: PII labels, tests and contracts apply to a geometry column as to any
   other column.

A declaration has no type for geometry (MG-REQ-0604.4): from phase 0.10 the output of a model gives it as `binary`, with `ST_AsWKB`, and one of raw is declared so and read with `ST_GeomFromWKB`. Point 1 does not apply.

- Kind: behavior
- Verify: test `mg_req_0381_geometry_columns`
- Decision: 0107, 0201

### MG-REQ-0382 · Spatial files

With `spatial` declared, a file table MUST accept `format = "geojson"`, `"shapefile"` and
`"geopackage"`, read by the extraction connection through the extension's reader, with
external access limited to `location` (MG-REQ-0454):

1. MG-REQ-0382.1: each feature is one row. Its attributes are columns named as in the file
   (MG-REQ-0455) and its geometry is the column `geom` of type `GEOMETRY`.
2. MG-REQ-0382.2: `path` matches the `.geojson`, `.shp` or `.gpkg` file. The `.dbf`, `.shx`,
   `.prj` and `.cpg` files beside a `.shp` file belong to it: they are hashed with it
   (MG-REQ-0453) and a missing `.dbf` or `.shx` fails the table.
3. MG-REQ-0382.3: with `geopackage`, the key `layer` is required and names the layer read.
4. MG-REQ-0382.4: coordinates are stored as the file gives them, never reprojected. The
   coordinate reference system the file declares is recorded per file in the file registry
   (MG-REQ-0458). Files of one table that declare different systems fail the table.
5. MG-REQ-0382.5: one of these formats without `spatial` declared is a validation error
   with the next free `MG-03xx` code and exit code 1, with the fix
   `mergus extension add spatial`.

- Kind: behavior
- Verify: test `mg_req_0382_spatial_files_read_into_raw`
- Decision: 0107
