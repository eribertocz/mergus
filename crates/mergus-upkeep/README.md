# mergus-upkeep

Back up, verify, roll back and migrate the state of a project.

## What it does

- Checks the version of the state of a project with `State::check`: a newer state is
  `MG-1501`, an older one asks for `mergus migrate` (MG-REQ-1541). `State::mark` writes the
  version of a new state root.
- Migrates the state with `State::migrate`: it saves what it will change first, then rewrites
  the documents and the ops database (MG-REQ-1553). `State::restore` puts the newest save back.
- Finds every deprecated form in the files of a project with `deprecated`: `MG-1017` for a
  value, and the codes of the partition and of the checks. `rewrite` writes the new form and
  keeps every other byte (MG-REQ-1554).
- Walks the hash chains: `audit_chain` the audit lines, `environment_chain` the manifests of
  one environment (MG-REQ-1054).
- Checks a copy made while Mergus was stopped with `verify`: a missing place (`MG-1502`), a
  newer state, a broken chain, and a pinned table version that cannot be read (`MG-1503`), all
  in one pass. It opens private duplicates and changes nothing in the copy (MG-REQ-1551).

## What it does not

- It does not make the copy: the user copies the places of the project.
- It decides no exit code and prints nothing: what it finds are the `Diagnostic` of the
  contracts, which `mergus-runtime` reports.
- It asks no confirmation: the command API does before it calls.
