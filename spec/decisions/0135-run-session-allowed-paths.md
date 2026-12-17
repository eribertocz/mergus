# 0135 · What the locked run session may still reach

- Status: accepted
- Date: 2026-12-17
- Context for: MG-REQ-0134, MG-REQ-1053, #756, #708, #757, #758, #759. Completes decision 0116.

## Context
MG-REQ-0134 turns external access off in the run session after setup. The session still
needs some files after the lock:
- it reads Parquet boundaries lazily, with `read_parquet` over a variable;
- it reads the data files of the DuckLake catalogs it attaches;
- it spills into DuckDB's temporary directory.

As the rule was written, the lock broke all three. Checked with DuckDB 2.0.1, the version
bundled by `libduckdb-sys`:
- DuckDB allows the files of attached databases and the temporary directory by itself
  (`custom_settings.cpp`), but not a DuckLake `data_path`.
- `allowed_paths` and `allowed_directories` cover writes as well as reads.
- Neither setting can change once external access is off.
- Paths are matched exactly, after DuckDB normalizes them.

A step's Parquet output is written by a second database instance, which runs no project text.
The session is opened in `mergus-engine-duckdb`. Test queries load their candidates through
Arrow and read no file.

## Decision
- Allow exactly what the session reads:
  - each boundary file by its path;
  - each DuckLake `data_path` as a directory;
  - nothing else beyond what DuckDB allows by itself.
- A locked session spills into a directory of its own inside the run's spill directory.
  Otherwise the temporary directory DuckDB allows would be the whole spill directory of the
  run, and a project text could reach every other session's files.
- The output session runs no project text and is not locked.
- A project text could write to an allowed path, since DuckDB does not tell reads from writes.
  The first layer stops that: model SQL and check expressions are single queries (MG-REQ-0374,
  MG-REQ-0807), and a `COPY` is refused before any session runs. Only data of the same run, or
  files of the lake that no catalog lists, could be touched if that layer failed.
- Rejected: materializing Parquet inputs into tables before the lock. It costs memory and
  spill, against the lazy reads of MG-REQ-0633, and does not remove the DuckLake data path.

- A refusal by the lock is an attempt to leave the session, not a mistake in SQL, so it gets
  its own code. The code is `MG-0103`, the next free code in the area of MG-REQ-0134. The
  port failure codes of MG-REQ-0153 (phase 0.9, not yet emitted) move up one, to `MG-0104`
  to `MG-0109`: MG-REQ-1335.6 keeps the codes of an area without gaps, so a code emitted now
  cannot sit above codes no one emits yet. The exit code is 6, the code of security refusals.
- DuckDB raises every refusal of external access as a `PermissionException` ("Permission
  Error"), with several texts, and raises a refused setting as an `InvalidInputException`
  ending "the configuration has been locked". The error type is the signal, not one text.
  A Permission Error from another setting, such as the temporary directory, is also a
  security refusal and gets the same code on purpose.
- The message never carries DuckDB's text, which can quote a path or URL holding a
  credential.
- A test query refused this way stops the run instead of counting as a failed test, so an
  attempt to leave the session is never hidden among quality results.

## Consequences
- #708 adds `crates/mergus-engine-duckdb/` and `crates/mergus-cli/` (where the spill directory
  is chosen) to its files. `crates/mergus-quality/` is not needed, since test queries read no
  file.
