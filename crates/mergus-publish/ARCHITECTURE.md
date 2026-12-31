# mergus-publish architecture

## Main types

| Item | Role |
|---|---|
| `schema_gate`, `SchemaChange`, `PublishedSchema` | The schema gate of stage 4: Menura `validate`, errors and new `W0*` warnings (MG-REQ-0232) |
| `SchemaForce`, `SCHEMA_GATE_FORCED` | Where a run that forces the schema gate reports its findings instead of blocking (MG-REQ-0233) |
| `test_candidates`, `TableTests`; `run_checks`, `pin_sources` | Step 1 of stage 6: the tests of the candidates, the `Gate` of `mergus-quality`; then Menura's checks on the candidates and the pinned versions (zero rows pass, `MG-0210` omits, `MG-0805` blocks under `strict_integrity`) |
| `publish_run`, `RunPublication`, `PublishTarget`, `publication_target` | Stage 6 of a run, from its plan, its candidates and its project |
| `publish`, `Stage6`, `GoldTable`, `PublicationChecks`, `Documents`, `Published` | The steps of stage 6, over what the caller judges and documents |
| `PublicationStep`, `PublishError` | Where and why nothing was published, with its code |
| `Previous` | The manifest the pointer names, read once |
| `manifest_chain`, `current_manifest` | The chain of manifests of an environment, from its pointer back (MG-REQ-1054.3) |
| `Summaries`, `SummaryPlan`, `SummaryRows` | The summaries, built from the candidates, and their checks |
| `QualityRecord`, `QualityRecorder`, `ColumnProfile`, `MonitorHistory` | The quality outputs, given to the caller as they end |
| `acquire`, `Held`, `Detached`, `PointerLease`, `LeaseError` | The publisher lease of an environment (MG-REQ-0734) |
| `FreshTable`, `Judged`, `judge` | The freshness of a gold table (MG-REQ-0731) |
| `ProjectPii`, `PiiModel` | The PII labels of the columns of the project |
| `scratch_dir`, `RUNS`, `CANDIDATES`, `RESULT` | The layout of the work zone the cycle writes and stage 6 reads |

## Data flow

1. `publication_target` tells before anything runs whether the run publishes (MG-REQ-0719.4).
2. `publish_run` reads the current manifest once, describes the candidates, labels their
   columns and attaches gold once; one connection serves every step.
3. Step 1 runs the tests of the candidates, their profiles, the monitors and the schema gate;
   step 4 builds the summaries from the candidates and step 3 runs the integrity checks on both.
   Until here nothing is in the store: a failure leaves it as it was.
4. Step 2 copies the candidates, the stored intermediates and the summaries in one transaction
   (MG-REQ-0906), whose version also holds the document that says which publication it is.
5. Step 5 computes the tokens that changed; steps 6 and 7 write the documents and the manifest;
   step 8 checks the lease and moves the pointer by compare-and-swap. When it stops here,
   `finish_left` does these steps again from what the version holds, at the next command that
   writes (MG-REQ-0906.4).

## Dependencies

- `mergus-catalog`: the documents, the manifest, the pointer and the file of the lease.
- `mergus-adapter`, `mergus-adapter-ducklake`: the contract gold is written through, its store
  and its session.
- `mergus-quality`: the tests, the monitors and the `Gate`; `mergus-menura`: `validate` and the
  integrity checks.
- `mergus-ops`: the health of each table, as `mergus status` judges it (MG-REQ-1121.3).
- `mergus-security`: the witness of secret values and the PII key.
- `mergus-plan`, `mergus-project`, `mergus-contracts`: the plan, the project, the documents.
- `mergus-ports`: every effect; `arrow`, `serde_json`, `thiserror`.
- Dev-dependencies only: `mergus-cycle`, which reads and plans the projects of the tests;
  `mergus-sim`, the simulated ports; `mergus-ports` with `real`.
