---
id: glossary
title: Terms used across the specification, CLI, UI and documentation
crate: none
phase: "0.1"
status: draft
depends_on: []
---

# Glossary

Every term below has exactly this meaning everywhere: specification, code, CLI output, UI and
documentation. Synonyms in the right column are forbidden in user-facing text.

| Term | Meaning | Do not say |
|---|---|---|
| **project** | A folder with the four parts `code`, `warehouse`, `files` and `mergus` (MG-REQ-0538) | repo, workspace |
| **source** | A declared origin of data: a database, a set of files, an API or Python | connector, input |
| **adapter** | Code that implements the storage contract for one storage format | driver, plugin |
| **extraction** | Copying data from a source into raw | ingestion, sync |
| **raw** | The schema that holds the data as they arrived | bronze, landing |
| **changes table** | `raw.<table>__changes`: the row-level changes captured for a table | delta table, CDC log |
| **model** | One declaration, by Pauta, and one `.sql` or `.py` file that make one table (MG-REQ-0600) | transformation, job |
| **step** | Until phase 0.10, one transformation inside a model: a top-level common table expression of a `.sql` model or a public function of a `.py` model. From then on a model is one code (MG-REQ-0671.6), and the word stays only in published contracts |
| **store** | The one DuckLake catalog of a project with its data, in the schemas `raw`, `intermediate`, `gold` and `mergus` (MG-REQ-0532) | warehouse, lakehouse |
| **declaration** | The `.model.yaml` file that says which table a model gives, as Pauta defines it | configuration, contract |
| **part** | A named piece of the code of a model, whose rows a person can look at (MG-REQ-0625) | node, task |
| **intermediate table** | A model of the schema `intermediate`, the steps in between | silver, staging |
| **gold table** | A model of the schema `gold`, published as `gold.<table>` | mart, published model |
| **history table** | A model with `history`, that keeps every version of each key | snapshot, SCD table |
| **watermark** | The highest value of the incremental column already extracted | cursor, bookmark |
| **overlap** | The time window re-read below the watermark to catch late rows | lookback |
| **period** | A part of a table by time (`parts` with `every`), the unit that is computed again and of tokens | partition, chunk |
| **token** | The identifier of the data version of one period | hash, etag |
| **fingerprint** | The hash of everything that defines a model's output: code, config, inputs | checksum |
| **plan** | The ordered, fingerprinted list of work a run will do | DAG, graph |
| **run** | One execution of a plan | job, build |
| **gate** | A check that must pass before data moves forward | guard, barrier |
| **test** | A data check declared for a model or source | assertion, expectation |
| **contract** | A versioned document that crosses a module boundary | interface, API |
| **manifest** | The document describing one complete publication | snapshot, release |
| **pointer** | The reference `envs/<env>/latest` naming the current manifest of an environment | head, tag |
| **publication** | Moving the pointer to a new manifest | deploy, release |
| **environment** | An isolated set of published data and pointer, such as `dev` or `prod` | target, stage |
| **catalog** | The schema and state documents Mergus produces for Menura | metadata, metastore |
| **journal** | The hash-chained, append-only log of everything a run did | audit log, history |
| **ops tables** | The tables of operations (MG-REQ-0536) describing runs, tests, freshness and incidents | metadata tables |
| **incident** | A recorded failure or violation that needs attention | alert, issue |
| **secret reference** | `{ secret = "<name>" }` (before 0.10 also `secret:<name>`), pointing to a secret resolved by `mergus-security` | credential, password |
| **writer identity** | The only identity allowed to write gold | service account |
| **owner** | The human maintainer of the repository | admin, maintainer |
