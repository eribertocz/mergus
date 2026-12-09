# 0087 · Adapters add missing columns on write

- Status: accepted
- Date: 2026-12-09
- Context for: MG-REQ-0285, MG-REQ-0407.3, MG-REQ-0406; answers #553

## Context
An added source column is not a breaking change (MG-REQ-0407.3), and a new column that passes
the PII detector reaches raw (MG-REQ-0406). No adapter operation could add a column to a raw
table, so a table that gained a column could not load.

## Decision
`write` adds the stream's missing columns to the table, nullable, NULL in earlier rows, inside
the same commit. Every adapter does it; no capability is needed.

## Consequences
- Issue #547 gains `crates/mergus-adapter-ducklake/` and `crates/mergus-adapter/`.
- Type changes and dropped columns still stop the table (MG-REQ-0407).
