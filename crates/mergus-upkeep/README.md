# mergus-upkeep

Check, mark, verify and roll back the state of a project.

## What it does

- Checks the version of the published documents of a project with `State::check`: a newer one is
  `MG-1501`, an older one or one without a version `MG-1504`. Neither is read, changed or
  deleted: the error says how to begin again (MG-REQ-1541, MG-REQ-1546.2). `State::mark` writes
  the version of new ones. Operations carries its own (MG-REQ-0536.4).
- Moves the catalog of a store between SQLite and PostgreSQL with `Moving`, and operations with it,
  without moving a data file; both sides are compared before the project changes (MG-REQ-0535).
- Renames a table with `Renamed` and `Renaming`: its declaration, those that read it and, for a loaded
  one, its rows in the store, all or nothing (MG-REQ-0390).
- Drafts the declaration of a table with `Declaring`: a model from its code, a loaded table from what
  its load gave. It says what it does not know, and gives the lines that one that exists would change
  (MG-REQ-0609).
- Compares what two environments published with `diff` (MG-REQ-1221), each change with its class,
  from `change_classes` (MG-REQ-1204.3).
- Lists the secret references of the files of a project with `references` (MG-REQ-1008).
- Walks the hash chains: `audit_chain` the audit lines, `environment_chain` the manifests of
  one environment (MG-REQ-1054).
- Checks a copy made while Mergus was stopped with `verify`: a missing place (`MG-1502`), a
  state of another version, a broken chain, and a pinned table version that cannot be read (`MG-1503`), all
  in one pass. It opens private duplicates and changes nothing in the copy (MG-REQ-1551).

## What it does not

- It does not make the copy: the user copies the places of the project.
- It decides no exit code and prints nothing: what it finds are the `Diagnostic` of the
  contracts, which `mergus-runtime` reports.
- It asks no confirmation: the command API does before it calls.
