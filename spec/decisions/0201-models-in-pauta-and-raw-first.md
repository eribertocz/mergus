# 0201 · Models written in Pauta, one store, and raw loaded first

- Status: accepted
- Date: 2026-12-29
- Amends: 0110, 0128, 0163, 0171, 0173, 0175, 0187, 0189, 0196, 0198, 0199, 0200
- Supersedes: 0129, 0176
- Rules: MG-REQ-0387 to MG-REQ-0391, MG-REQ-0469, MG-REQ-0531, MG-REQ-0532, MG-REQ-0545, MG-REQ-0600, MG-REQ-0607 to MG-REQ-0610, MG-REQ-0640, MG-REQ-0650, MG-REQ-0659, MG-REQ-0660, MG-REQ-0668, MG-REQ-0669, MG-REQ-0753 to
  MG-REQ-0757, MG-REQ-0808, MG-REQ-0906, MG-REQ-1038, MG-REQ-1429, MG-REQ-1477

## Context
How a model is written was of Mergus alone, in three places: the code, the folder and `mergus.toml`. Nothing said its columns, so an error was found when a report was already wrong, and no other tool could read a
project. With three stores nothing could write intermediate and gold together, and a source that failed stopped or mixed everything. Pauta, an open standard that the owner made apart, says what a model is. On 2026-12-28 and
29 the owner went through what follows in fourteen points and approved each one.

## Decision
1. A model follows Pauta whole, at one exact version, and Mergus drafts what a person would have to write.
2. The former forms are errors that say the new one. Nothing is converted.
3. The four levels are met on DuckDB, and every case runs in every change. Names are of any language.
4. `stored` is of Pauta. A new model of intermediate is written with `stored: false`, SQL or Python, and one of gold keeps the default. Gold that reads as it is asked gives a warning.
5. `personal_data` marks columns; what enters raw stays in the connection. No message shows a value.
6. The table is in the declaration; when and how it runs is in `mergus.toml`. Gone: `lookback`, locked output, `deletes = "tombstone"`, history by a date of the source, parameters, macros and functions of a project, preset functions.
7. One DuckLake store with the schemas raw, intermediate and gold. A name has two parts, folders only order, and only gold is published.
8. Earlier versions last 90 days, for the whole store, and the company changes it. The version in force and the last complete raw stay.
9. Each table of raw is loaded by itself, and only the one that failed is tried again.
10. Models are computed only from a complete raw; what is missing, since when and the date of the data shown are always said.
11. Only a person goes on without a table, once or by marking it optional, and the reports that come from it say its date.
12. What is stored of intermediate and gold enters in one transaction. Raw is never undone.
13. Loading does not depend on the models: not on their errors, nor on their pause.
14. Nothing is computed when nothing changed. A change of a model reads the last complete raw and asks no source.

## Alternatives
- Three stores, as 0200 said: DuckDB does not write to two attached databases in one transaction, so gold could be of today and intermediate of yesterday. What is lost is a term and a permission for each. A company whose readers must
  not see raw keeps gold in a project of its own.
- A term for each schema: DuckLake expires a catalog as a whole.
- Parts of Pauta only, or a form of Mergus beside it: two ways to write the same, and a project that no other tool reads.
- Publishing the models that went well when another fails, as four cases of Pauta ask: reports that do not agree with each other. The implementer tries those cases and opens an issue in Pauta.
- Going on alone with old rows after some tries: a report would mix days and nobody would have decided it.
- `now()` refused, as in 0.9: not every case can be found, so the author says it, and Mergus warns.
- A term for the changes of raw: history and parts are computed from them.

## Evidence (DuckDB 2.0.1, DuckLake; Pauta at 5951f01)
- The reference tool of Pauta passes its 160 cases on DuckDB, so they can all be met at once.
- One `BEGIN … COMMIT` with several tables makes one version of the store, so what is ready and checked is only copied inside. A model that fails inside it leaves nothing. A transaction refuses to write to a second attached database.
- `ducklake_expire_snapshots` takes a list of versions, so one of them can be kept by itself.
- A SQLite catalog needs its journal in WAL for a load and a publication at once. With it, a second writer in parallel ended well.
- A value as a model of one row, read by others, does what a parameter did.
- Not tried: large tables and the catalog in PostgreSQL. The issues try them.

## Consequences
- The rules of 0.9 for steps, refresh, history, checks, macros and parameters end in 0.10, with their code and tests.
- The issues of 0.10 are cut again, and its date and the later ones move.
- Pauta is private and ours for now: what Mergus vendors is its text at one commit, so a project depends on no network.
