# 0100 · DuckLake locations a consumer can attach

- Status: accepted
- Date: 2026-12-12
- Context for: phase 0.7 (`contracts/manifest.md`, `contracts/manifest-schema.md`), #629

## Context
MG-REQ-0254 allowed "the catalog URL, path or object-store prefix" as a location, and tests
used a data path such as `s3://lake/gold/`. A consumer that reads a publication pinned by
DuckLake snapshot (Accipiter 0.4.0) must attach the metadata catalog with
`SNAPSHOT_VERSION` and the data path, and could not find the metadata catalog.

## Decision
1. A DuckLake `catalogs[].location` is the metadata catalog attach string of the storage
   profile, without credentials; a DuckLake table entry's `location` equals it.
2. Each `catalogs[]` entry gains `data_path`, the data files' directory or prefix. The
   manifest contract becomes 1.3.0 (minor: a new member).
3. Mergus promises no reading by a DuckDB older than its pinned `duckdb` crate.

## Consequences
An implementation issue writes both members and bumps `schemas/mergus_manifest/` to 1.3.0.
