---
id: run-raw-and-models
title: Loading raw, and computing models from it
crate: mergus-cycle
phase: "0.10"
status: draft
depends_on: [run-stages, run-scheduler, extract-loads]
---

# Raw first, then the models

A run has two halves. Loading brings each table of raw by itself. Computing starts when raw is complete, and publishes everything together or nothing.

```text
load raw.orders     ✓ kept
load raw.customers  ✓ kept
load raw.stock      ✗ ─► tried again, alone ─► ✗
                         │
                         └► raw is not complete: no model runs, gold stays as it is

⚠ raw.stock did not load. It has been failing for 3 days.
  The reports show the data of 26 December.
```

| What changed | What happens |
|---|---|
| Nothing | Nothing is computed and no version is made |
| A model | It and those that read it are computed from the last complete raw, and no source is asked |
| Data | What reads that data is computed |

### MG-REQ-0753 · Each table of raw is loaded, and tried again, alone

A table that fails to load MUST change nothing of the others: they stay as they were loaded, and are not read again from their source because of it:

1. MG-REQ-0753.1: each table is one commit of the store (MG-REQ-0469). A failed one leaves nothing that a reader sees.
2. MG-REQ-0753.2: with a transient error Mergus tries again that table alone, within the same run, at the times of MG-REQ-0736.1, and goes on from the last part that it had (MG-REQ-0469.2). The run waits for it before
   it computes.
3. MG-REQ-0753.3: with a permanent error it is not tried again (MG-REQ-0736), and the alert names the table, the error and its fix.
4. MG-REQ-0753.4: the brake of a connection (MG-REQ-0428) stops that connection alone.
5. MG-REQ-0753.5: a run that starts again after an interruption does not load again a table that the interrupted one had loaded.

- Kind: behavior
- Verify: test `mg_req_0753_only_the_failed_table_is_loaded_again`
- Depends: MG-REQ-0428, MG-REQ-0469, MG-REQ-0736
- Decision: 0201

### MG-REQ-0754 · Models are computed only from a complete raw

No model MUST be computed before raw is complete: when every table that was to load in this run and that some model of the project reads, through others too, has loaded:

1. MG-REQ-0754.1: a table that was not to load in this run does not count, such as one with a schedule of its own. One that no model reads gives a warning and stops nothing.
2. MG-REQ-0754.2: when raw is not complete nothing of intermediate or gold changes, and the run ends as failed with the exit code of the load.
3. MG-REQ-0754.3: the run, `status`, the alert and the screen say, for each table that is missing: its name, since when it fails, in days, and the date of the data that the reports show. The date is that of the last
   complete raw.
4. MG-REQ-0754.4: every model of a run reads one and the same version of the store, that of the complete raw, whatever is loaded meanwhile.

- Kind: behavior
- Verify: test `mg_req_0754_models_wait_for_a_complete_raw`
- Depends: MG-REQ-0753
- Decision: 0201

### MG-REQ-0755 · A person goes on without a table

When a table keeps failing, only a person MUST be able to go on without it, once or from then on, and Mergus never decides it:

1. MG-REQ-0755.1: once: `mergus run --without <table> [--reason <text>]`, or its button, computes with the rows that the table had when it last loaded. It holds for that run alone. A schedule cannot carry it.
2. MG-REQ-0755.2: from then on: `optional = true` in the table of its connection (`sources/<connection>.toml`), written by hand, by `mergus` or by the screen. When it fails, its former rows are used and nothing stops, until the
   key is removed.
3. MG-REQ-0755.3: in both, each table of gold that comes from it says so wherever it is shown, with the date of those rows: "`raw.stock` is of 26 December". Its entry of the manifest has the optional member
   `older_inputs`, a list of {`table`, `loaded_at`}, sorted by `table`, and the documents of `status` and `lineage` have the same.
4. MG-REQ-0755.4: a table that never loaded has no rows to use: going on without it is an error, and `optional` does not serve it.
5. MG-REQ-0755.5: the audit log says who did it, when and, when it was given, why: the user of the computer, or the one that Ceyx gives (MG-REQ-1410). For `optional`, when Mergus wrote the key; by hand, Git says it.

- Kind: behavior
- Verify: test `mg_req_0755_only_a_person_goes_on_without_a_table`
- Depends: MG-REQ-0754, MG-REQ-1055
- Decision: 0201

### MG-REQ-0756 · Loading does not depend on the models

An error in a model, also one that validation finds, and a pause because models failed MUST NOT stop raw from being loaded:

1. MG-REQ-0756.1: `mergus run` loads raw first and reports the errors of the models, which it computes only when there is none. `mergus plan` and `mergus validate` report them as always.
2. MG-REQ-0756.2: `mergus load [<table|connection>...] [--dry-run] [--json]` loads raw alone, all of it or what is named, and needs no valid model. A trigger with `load`, `"all"` or a list of connections and
   loaded tables, does the same on its schedule.
3. MG-REQ-0756.3: what stops a load is what would make it wrong: an error in the file of its connection, or in its decisions on personal data (MG-REQ-1031), stops that connection, before its source is read, and the others load. An error
   in `project.toml` stops all.
4. MG-REQ-0756.4: the emergency brake (MG-REQ-0737) counts apart the runs whose models failed and pauses only the computing of models: loads go on, scheduled ones too. `schedule status` and the alert say which half is paused.

- Kind: behavior
- Verify: test `mg_req_0756_raw_loads_although_models_fail`
- Depends: MG-REQ-0733, MG-REQ-0737, MG-REQ-1031
- Decision: 0201

### MG-REQ-0757 · Nothing is computed when nothing changed

A run MUST compute only what a change of data or of a model reaches, and ask a source only when it is to load:

1. MG-REQ-0757.1: a run loads the tables that its selection reaches: with no selection all, with `+gold.sales` those that it comes from, and with `gold.sales` alone none. Publishing a change of a model from the
   screen loads none, but for a table that was never loaded.
2. MG-REQ-0757.2: a run that does not load reads the last complete raw (MG-REQ-0754). When today a table failed, that is the version of before, and not a mix of both.
3. MG-REQ-0757.3: Mergus records, in the store, the version of each complete raw. One that a person accepted without a table, or that lacks only optional ones (MG-REQ-0755), counts as complete from then on, so that no later run goes
   back to older data. Maintenance keeps the last one whatever its age (MG-REQ-0545.5).
4. MG-REQ-0757.4: a run that computes nothing and has nothing left to publish (MG-REQ-0712) writes nothing in the store: no version, no publication. `plan` and `why` say that nothing changed.
5. MG-REQ-0757.5: a load that brought the same rows is no change (MG-REQ-0711.1). A model with `repeatable: false` is computed as MG-REQ-0669.1 says.

- Kind: behavior
- Verify: test `mg_req_0757_nothing_computed_when_nothing_changed`
- Depends: MG-REQ-0711, MG-REQ-0712, MG-REQ-0754
- Decision: 0201
