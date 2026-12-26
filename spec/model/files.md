---
id: model-files
title: The folder files/ of a project, read and written by Python models
crate: mergus-cycle
phase: "0.11"
status: draft
depends_on: [model-free-python]
---

# Files of a project

Some things are not tables: a trained model, a report, an export. They live in `files/`, in the folders the
person wants, and Python models read and write them there with the functions of their own libraries.

```python
import duckdb, joblib

model = joblib.load("files/churn.joblib")
customers = duckdb.sql('FROM "active customers"').pl()
features = customers.select("purchases", "days_without_buying").to_numpy()

customers.with_columns(risk=model.predict_proba(features)[:, 1])
```

`files/` is no door for data. An Excel or a CSV that a person has comes in by a connection, as any other source, and is read as a
table, with its history, its tests, its personal data protected and its place in Flow. What another model needs is best a
table too: a prediction is the last line of its model, published in gold as any other.

### MG-REQ-0628 · A Python model writes in files, and reads there what is no data of a person

A `.py` model MUST be able to write any kind of file under `files/` of the project, in any subfolder, and to read there those that
models of the project wrote and the trained models that a person put, and nothing else anywhere:

1. MG-REQ-0628.1: the model receives the files, or the folders, whose path its text names, starting with `files/`. Another one
   is not there, and the error says to write its path in the text. A subfolder it writes in is made for it.
   A file of data that no model wrote, or that was changed since, is never given, whatever reads it, DuckDB, Polars or
   another library: the error says that data come in by a connection, and the page of the model offers "Add data" with that
   file (MG-REQ-1451). Files of data are, by their ending, CSV, TSV, Parquet, Excel, Arrow, Feather, DuckDB and SQLite, compressed or not. Any other that a
   person put is given, such as a model trained in a notebook (`.joblib`, `.pkl`, `.onnx`, `.json`, `.txt`): it runs under the same
   confinement as the code (MG-REQ-0688).
2. MG-REQ-0628.2: what it writes is kept apart until the model ends well, and then takes its place at once, together with
   its table. A model that fails, or that is not published, leaves `files/` as it was.
3. MG-REQ-0628.3: a draft (MG-REQ-1483) and an environment other than `prod` write in a copy of their own, which only they read
   afterwards. `files/` of the project changes only with `prod`.
4. MG-REQ-0628.4: the content of each file a model reads is part of its fingerprint: a new one computes the model again.
   What a model writes is not part of its own.
5. MG-REQ-0628.5: who writes a file goes before who reads it, and Flow draws the arrow. Mergus learns who writes it when it runs. The
   first time, a model that fails because a file it names is not there runs once more after the others that name it. A
   file that two models write is an error with the next free `MG-06xx` code and exit code 1 that names both.
6. MG-REQ-0628.6: the versions before the last are kept as long as those of raw (MG-REQ-0516), private to the person. `mergus files
   [--json]` lists the files with who wrote them and when, and `mergus files restore <path> [--version <n>]` brings one back;
   the page of the model does both, and downloads a file.
7. MG-REQ-0628.7: Mergus lists what models wrote in `files/.gitignore`, and touches no other line of it. What a person put
   there is theirs and is left as it is, unless a model writes that same path: then `plan` says it first, and the file of the
   person is kept as a version.
8. MG-REQ-0628.8: a model that reads a column labelled `pii` not masked and writes a file gives a warning that names both: a
   file is not encrypted.
9. MG-REQ-0628.9: a connection to files may read one of `files/`, in its place and with no copy, such as the CSV of predictions that a model
   exported. Raw loads before the models run, so it brings the file as the run before left it, and "Add data" says so and
   offers the shorter way, which is to publish that result as a table. A model that reads, itself or through others, the table that brings
   the file it writes is a cycle (MG-REQ-0375).

- Kind: behavior
- Verify: test `mg_req_0628_files_read_and_written_by_models`
- Depends: MG-REQ-0516, MG-REQ-0621, MG-REQ-0688, MG-REQ-1035
- Decision: 0187, 0189

### MG-REQ-0629 · A model computed at most every so often

The model option `every`, a duration, MUST keep a model from being computed again before that time has passed since it last
was, when only its data changed. Training once a month is `every = "30 days"`. A change of its code and a run that
names the model compute it at once. `plan` says that it is reused and until when, and "Scheduled" in Runs lists it
and changes it (MG-REQ-1444.7).

- Kind: behavior
- Verify: test `mg_req_0629_model_computed_at_most_every`
- Depends: MG-REQ-0332, MG-REQ-1444
- Decision: 0187
