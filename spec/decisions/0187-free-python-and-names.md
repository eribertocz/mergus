# 0187 · Free Python, names as written, and drafts apart from raw

- Status: accepted
- Date: 2026-12-26
- Amends: 0106, 0128, 0143, 0171, 0173, 0176
- Rules: MG-REQ-0373, MG-REQ-0374, MG-REQ-0387, MG-REQ-0388, MG-REQ-0620 to MG-REQ-0629, MG-REQ-0676, MG-REQ-0679, MG-REQ-0681 to
  MG-REQ-0683, MG-REQ-0687, MG-REQ-0695, MG-REQ-1068, MG-REQ-1408, MG-REQ-1433, MG-REQ-1468, MG-REQ-1477, MG-REQ-1483

## Context
Before the issues of 0.11 start, the owner went through how a model is made, named and written, on 2026-12-26. 0176 gave the
tables to a Polars model as names out of nowhere, which is no Python that anybody knows, and allowed Polars alone.

## Decision
- **Two engines, SQL and Python.** Python is free: any library, and nothing of ours in the code. It reads with
  `duckdb.sql("FROM shop.orders")`, which people know, and its last line is any object that becomes Arrow, at once or in batches.
- **The confinement protects, not a list of libraries.** The child has no network, no key and no store, so what it imports does not matter.
- **Python belongs to the person**, as in Power BI. Mergus asks for it when it is needed and keeps the choice on the computer: a path in
  the project would not serve another person, and would let a project choose a program.
- **A name is written once** and used as it is, between quotes when DuckDB asks for them. The identifier stays for files and other programs.
- **The connection is the schema** of its raw tables: nobody has to learn `shop__orders`.
- **A draft keeps its data in a store of its own**, so that a trial never fills raw.
- **`files/`** holds what is no table: a trained model, a report. It is written only when the model ends well.

## Evidence
Tried on 2026-12-26 with DuckDB 2.0.1 and Polars 2.2.0, on small tables: tables of the default connection read by schema and between
quotes; writes to them refused; `connect()` empty and `connect(":default:")` the same connection; `getvariable` in a query; a
`RecordBatchReader` of a million rows read batch by batch; a pandas table losing `DECIMAL`, and the others keeping it. A lazy table of
Polars read again by its own connection fails ("connection is busy"), hence MG-REQ-0621.7. Not tried yet: large tables, and
scikit-learn, XGBoost and LightGBM confined, hence MG-REQ-0626.

## Alternatives
- Tables as loose names (0176) or a `table()` of ours: syntax that no Python has.
- The person attaches DuckLake by its path: it needs the key of raw, and reads another version in each query.
- A Python managed by Mergus: one more thing to update, and never the libraries that a person needs.
- A form of the name for the code and another for the screen: the person has to remember both.

## Consequences
The machine that runs a `.py` model needs Python with `duckdb` and `pyarrow`; one with SQL models alone needs nothing. Two machines may have
other versions of a library and give other results: each run says which it used. The `.py` models of 0.10 are
written again once, as 0176 said.
