---
id: model-files
title: Files, and what the Python of a model may do
crate: mergus-cycle
phase: "0.10"
status: draft
depends_on: [model-free-python]
---

# Files

Some things are not tables: a trained model, a PDF, an image, a text, a report. The Python of a model reads them and writes them, with the functions of its
own libraries. `files/` is their place in the project, in the folders the person wants, and the backup takes it.

```python
import duckdb, joblib

model = joblib.load("files/churn.joblib")
customers = duckdb.sql("FROM intermediate.sales.active_customers").pl()
features = customers.select("purchases", "days_without_buying").to_numpy()

customers.with_columns(risk=model.predict_proba(features)[:, 1])
```

An Excel or a CSV that a model reads by itself has no history, no tests when it comes in and no protection of personal data, and its lineage says so. As a connection
it has all of them, so that is what the documentation recommends.

| The Python of | Internet | Files | Tables of the stores | Delivers | Lineage |
|---|---|---|---|---|---|
| a connection (`sources/`) | Yes | All of the person | Not given | Tables, to raw | Complete, from raw on |
| a model (`models/`) | Yes | All of the person | The ones it names, read only | One table, to intermediate or gold | Partial, or none |

### MG-REQ-0628 · The Python of a model is free

The Python of a model MUST run with what the person can do on that computer: the internet, every file, other programs and any library. Mergus restricts none of it and looks into
no file. The person answers for what the code does (MG-REQ-0018.5):

1. MG-REQ-0628.1: a path that starts with `files/` is in the `files` of the project (MG-REQ-0538.4), wherever that is. Any other is as the operating system reads it.
2. MG-REQ-0628.2: what a model takes from outside does not pass through raw. The lineage says that it is partial, or none, and why (MG-REQ-1129). It stops nothing.
3. MG-REQ-0628.3: only Mergus writes in the stores: the model delivers its table and Mergus keeps it, whole or not at all. The model is given no address and no key of a store, and what
   its code changes in one by itself is supported by no rule.
4. MG-REQ-0628.4: what it writes in a file is there at once, as with any program: Mergus does not undo it when the model fails, and keeps no earlier version.
5. MG-REQ-0628.5: the content of each file of `files/` whose path its text names is part of its fingerprint. A change in anything else outside, such as an address, is not noticed:
   `every` (MG-REQ-0629) or a run that names the model computes it again.
6. MG-REQ-0628.6: no order comes from files. A model that must go after another one reads its table.
7. MG-REQ-0628.7: `validate`, `plan`, `ls` and opening a project run no Python of it (MG-REQ-0468.4).

- Kind: behavior
- Verify: test `mg_req_0628_model_python_is_free`
- Depends: MG-REQ-0538, MG-REQ-0621, MG-REQ-1129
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

For each result of a model whose text names files of `files/`, Mergus MUST record in operations their paths and the hash of their content. `mergus why <table>`, its `--json` and
the lineage say it: "computed with `files/churn.joblib` of 24 Dec".

- Kind: behavior
- Verify: test `mg_req_0649_table_says_its_files`
- Depends: MG-REQ-0628, MG-REQ-1102
- Decision: 0193, 0200
