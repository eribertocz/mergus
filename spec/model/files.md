---
id: model-files
title: The files that are no table, read and written by Python models
crate: mergus-cycle
phase: "0.10"
status: draft
depends_on: [model-free-python]
---

# Files that are no table

Some things are not tables: a trained model, a PDF, an image, a text, a report. The Python of a model reads them and writes them, with the functions of its
own libraries. They live in `files/`, in the folders the person wants.

```python
import duckdb, joblib

model = joblib.load("files/churn.joblib")
customers = duckdb.sql("FROM intermediate.sales.active_customers").pl()
features = customers.select("purchases", "days_without_buying").to_numpy()

customers.with_columns(risk=model.predict_proba(features)[:, 1])
```

`files/` is no door for data. An Excel or a CSV comes in by a connection, as any other source: then it is a table, with its history, its tests, its personal
data protected and its place in the lineage.

| The Python of | Internet | Tables of the stores | Files that hold tables | Other files | Delivers |
|---|---|---|---|---|---|
| a connection (`sources/`) | Yes | No | Yes | Yes | Tables, to raw |
| a model (`models/`) | No | Reads the ones it names | No, wherever they are | Reads them; writes in `files/` | One table |

### MG-REQ-0628 · A model reads any file but those that hold tables

The Python of a model MUST be able to read any file of the person that holds no table, and to write in `files/`, and MUST NOT read a file that holds one,
wherever it is and whatever reads it:

1. MG-REQ-0628.1: a path that starts with `files/` is in the `files` of the project (MG-REQ-0538.4), wherever that is, and one from the root is anywhere else on the computer. A model
   receives every file of `files/`, and from elsewhere the files and the folders whose path its text names. Mergus looks at each one before the model starts (.2), and the model opens it with
   the same path that the person wrote. Another one is not there, and the error says to write its path in the text.
2. MG-REQ-0628.2: a file holds a table when it is CSV or any text in columns, Excel, OpenDocument, Parquet, Arrow, Feather, ORC, Avro, SQLite, DuckDB or another database, or JSON or XML that is
   a list of records, alone, one for each line or inside one member. Mergus knows it by looking at the content, never by the name alone, also inside
   a compressed file. It is not given, and the error says that data come in by a connection and shows the command.
3. MG-REQ-0628.3: a JSON that is one object, such as the settings of a program or a trained model, is given, and so is any format that Mergus does not know. A table that a person hid in
   one, such as a pickled table, is not found out: the documentation says so, and that what comes from it has no lineage.
4. MG-REQ-0628.4: a model MAY write any kind of file in `files/`, a report in Excel included, and what it wrote does not come back as a table by
   itself. A connection may read it, as any other file.
5. MG-REQ-0628.5: what it writes is kept apart until the model ends well, and then takes its place at once, together with its table. A model
   that fails, or that is not published, leaves `files/` as it was. An environment other than `prod` writes in a copy that only it reads.
6. MG-REQ-0628.6: the content of each file that a model reads is part of its fingerprint: a new one computes the model again. What a model writes is
   not part of its own.
7. MG-REQ-0628.7: who writes a file goes before who reads it. Mergus learns who writes it when it runs. The first time, a model that fails because a file
   it names is not there runs once more after the others that name it. Two models that write one file are an error with the next free `MG-06xx` code and exit
   code 1 that names both.
8. MG-REQ-0628.8: a model that reads a column labelled `pii` not masked and writes a file gives a warning that names both.
9. MG-REQ-0628.9: Mergus keeps no earlier version of a file and deletes none: they are the person's. The backup takes them (MG-REQ-1557).

- Kind: behavior
- Verify: test `mg_req_0628_model_reads_files_but_no_tables`
- Depends: MG-REQ-0538, MG-REQ-0621, MG-REQ-0688, MG-REQ-1035
- Decision: 0187, 0189, 0200

### MG-REQ-0629 · A model computed at most every so often

The model option `every`, a duration, MUST keep a model from being computed again before that time has passed since it last
was, when only its data changed. Training once a month is `every = "30 days"`. A change of its code and a run that
names the model compute it at once. `plan` says that it is reused and until when, and "Scheduled" in Runs lists it
and changes it (MG-REQ-1444.7).

- Kind: behavior
- Verify: test `mg_req_0629_model_computed_at_most_every`
- Depends: MG-REQ-0332, MG-REQ-1444
- Decision: 0187

### MG-REQ-0649 · A table says which files it was computed with

For each result of a model that reads files, Mergus MUST record in operations the path, the content hash, and the model and the run that wrote it, or that a person
put it there. `mergus why <table>`, its `--json` and the lineage say it: "computed with `files/churn.joblib` of 24 Dec, written by
`intermediate.training.churn`".

- Kind: behavior
- Verify: test `mg_req_0649_table_says_its_files`
- Depends: MG-REQ-0628, MG-REQ-1102
- Decision: 0193, 0200
