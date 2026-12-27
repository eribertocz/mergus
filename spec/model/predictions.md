---
id: model-predictions
title: Predictions, from the examples to the check of what was predicted
crate: mergus-runtime
phase: "0.11"
status: draft
depends_on: [model-files, model-history]
---

# Predictions

Mergus is no machine learning tool. It makes a prediction one more table: computed by itself, tested, with its
history, and with an answer to "which trained model said this, and was it right?". The learning is done by the libraries of the
person. Mergus gives the models written, as ordinary code that the person changes, and adds nothing that only a prediction can use.

Everything starts from one table of examples, a model or a table like any other:

| Column | What it holds |
|---|---|
| key | Who or what the row is about: a customer, a product |
| date | The day the row speaks of. The other columns hold only what was known on that day |
| answer | What happened. Empty while it is not known: those are the rows to predict |
| the rest | What to learn from |

A person who puts in a row something that was only known later gets a prediction that looks good and is not. Mergus
cannot see it, so the page and the code say it where the table is chosen.

| Kind | Answers | Example | In |
|---|---|---|---|
| `classification` | which one, with its probability | Will this customer leave? | 0.11 |
| `regression` | how much | What will this house sell for? | 0.11 |
| `forecast` | how much, on each coming date | What will each shop sell next month? | 0.11 |
| groups, unusual rows, recommendations | no known answer to measure against | Which customers are alike? | free code from 0.11; written models, 1.6 |

### MG-REQ-0647 · A prediction is made of ordinary models

`mergus new prediction <name> --kind <kind> --from <table> --key <columns> --date <column> --answer <column> --gold <schema>`,
and "New model", "Prediction" in the UI, MUST write these models and their options in `mergus.toml`, and nothing else:

1. MG-REQ-0647.1: `models/training/<name>_training.py` learns and measures (MG-REQ-0648). It writes `files/<name>.joblib` and has
   `every = "30 days"` and `materialize = true`. Its table is one row, and is not published.
2. MG-REQ-0647.2: `models/training/<name>.py`, with `catalog = "gold"` and its schema, predicts the rows whose answer is empty: the key, the date and `prediction`, and
   `probability` too for `classification`. It is computed when its data or the trained model change.
3. MG-REQ-0647.3: `models/training/<name>_history.sql`, in the same schema of gold, keeps what was predicted, with `refresh = "history"`, the key and the date
   as `key`, the prediction as `by` and `deletes = "ignore"`, so that a row stays when its answer arrives.
4. MG-REQ-0647.4: `models/training/<name>_review.sql` joins the last prediction of each row with the answer that came: for
   each month, how many, the error, and the error that the training measured. A `warnings` item tells when the last whole month,
   with 30 rows or more, has an error over 1.2 times the measured one. It is not published.
5. MG-REQ-0647.5: `forecast` takes a table with the date and the number, `--every day|week|month` and `--ahead <n>`, and
   writes one model more, `models/training/<name>_examples.sql`, with the calendar, the values of at least `n` periods before
   and the dates to come. `--key` may be left out: then there is one series.
6. MG-REQ-0647.6: the predictions go in the schema of what they speak of, such as `customers` or `sales`, and never in one for
   predictions: who reads them looks for the customer. The UI proposes the schema of the table of examples and lets it be changed.
   In the UI the models are one draft, published together (MG-REQ-1467); `training` is a folder as any other (MG-REQ-1468.2).
7. MG-REQ-0647.7: columns labelled `pii`, the key and the date are not learned from. The command names the columns it left out.
   A column that is missing, an answer that does not fit the kind, or a name that is taken, is an error with exit code 1 before any
   file is written. The command takes `--dry-run` and `--json`.
8. MG-REQ-0647.8: the code uses scikit-learn, Polars and DuckDB. When the Python of the person has no scikit-learn the
   models are written all the same, and the command and the UI show how to install it (MG-REQ-0620.2).

- Kind: behavior
- Verify: test `mg_req_0647_prediction_written_as_ordinary_models`
- Depends: MG-REQ-0628, MG-REQ-0629, MG-REQ-0661, MG-REQ-0688, MG-REQ-1304
- Decision: 0193, 0196

### MG-REQ-0648 · A trained model gives way only to one that is no worse

The training that MG-REQ-0647 writes MUST measure the new trained model and the one in use on the same rows, which neither
learned from, and MUST keep the one in use when it is better:

1. MG-REQ-0648.1: it learns from the oldest four fifths of the dates with an answer and measures on the later ones; never on
   rows taken by chance, which would let it learn from the future. The one in use is measured only on rows later than the
   last date it learned from, which its file holds, and the new one on those same rows.
2. MG-REQ-0648.2: the error is the logarithmic loss for `classification` and the mean absolute error for the others. It is one line of
   the code, for the person to change. Lower is better.
3. MG-REQ-0648.3: the file is written only when there is none, when the error of the new one is no higher, or when the one in use cannot
   read the table because a column it learned from is gone. What is written is what was measured: it is not
   trained again on all the rows.
4. MG-REQ-0648.4: a new one that is worse stops nothing. The file stays, so nothing that reads it is computed again, and the
   rest of the run is published. With no row to measure on, the one in use stays.
5. MG-REQ-0648.5: the row of its table says which one stayed and why in plain words, the error of each, that of a simple guess
   (the usual answer, or for a forecast the value of the same season before), how many rows each part had and until which date it learned. A
   `warnings` item tells when the one that stayed is no better than the simple guess.
6. MG-REQ-0648.6: too few rows to learn from, or one answer alone in `classification`, is an error that says what is missing, and writes no file.
7. MG-REQ-0648.7: the same rows and the same libraries give the same trained model: the code fixes every seed.

- Kind: behavior
- Verify: test `mg_req_0648_worse_trained_model_never_replaces`
- Depends: MG-REQ-0628, MG-REQ-0647
- Decision: 0193

### MG-REQ-0649 · A table says which files it was computed with

For each model that reads a file of `files/`, Mergus MUST record in the ops zone, with each result, the path, the content hash, the
version, and the model and the run that wrote it, or that a person put it there:

1. MG-REQ-0649.1: `mergus why <table>`, its `--json` and the page of the table say it: "computed with
   `files/churn.joblib` of 24 Dec, written by churn_training". It holds for any file, not only for a trained model.
2. MG-REQ-0649.2: `mergus files --json` says, for each version, which published results used it.
3. MG-REQ-0649.3: the record stays after the version of the file is gone (MG-REQ-0628.6), and says so.
4. MG-REQ-0649.4: restoring a version computes again what reads the file, and the next training is measured against the
   restored one.

- Kind: behavior
- Verify: test `mg_req_0649_table_says_its_files`
- Depends: MG-REQ-0628, MG-REQ-1102
- Decision: 0193
