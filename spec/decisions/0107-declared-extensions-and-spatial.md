# 0107 · Projects declare DuckDB extensions; spatial is the first

- Status: accepted
- Date: 2026-12-13
- Context for: `project/extensions.md`, MG-REQ-0194, roadmap phase 0.12, #652

## Context
The owner asked how a user transforms spatial data. DuckDB's spatial functions live in the
`spatial` extension. Mergus loads only the extensions it needs itself (MG-REQ-0194), user
SQL cannot `INSTALL` or `LOAD` (MG-REQ-0308), and no rule mentions geometry. The owner
also asked that the user need not edit TOML, and that spatial support ships before 1.0.

## Decision
- A project declares extensions in `[extensions] duckdb`; Mergus installs and loads them
  with the pinning, signature check and cache of MG-REQ-0194. A step never installs
  anything. The allowed list starts with `spatial` and grows by decision.
- `mergus extension add|remove|list` edits the declaration; the UI gets a switch in
  settings when the UI rules of phase 0.10 are planned. An unknown function that an allowed
  extension provides names the extension and the command.
- The file readers of `spatial` are table functions, which MG-REQ-0374.2 already rejects, so
  the closed world of a step holds. Spatial files enter through raw, as file sources.
- A geometry column does not cross to Polars silently: Polars has no geometry type, so the
  user converts to and from well-known binary in DuckDB steps.
- In the catalog a geometry column is `unsupported` until Menura defines a logical type.
- All of it belongs to Reach, phase 0.12: more sources and more kinds of data.

## Alternatives rejected
- Allowing `INSTALL spatial; LOAD spatial` in a step: code from the network inside a
  transformation, with no pinned version.
- Any DuckDB extension by name: an extension is native code in the engine's process.
- Converting geometry to binary at the engine boundary without telling the user: the
  column would come back from Polars with another type.

## Consequences
- When phase 0.12 is planned, the specifier confirms that the pinned DuckLake stores
  `GEOMETRY` in raw, work and gold; if it does not, MG-REQ-0381 changes to well-known binary
  at rest.
- A request to Menura for a geometry logical type is to be filed.
- Showing geometry on a map is not planned.
