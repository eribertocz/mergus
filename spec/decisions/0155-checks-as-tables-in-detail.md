# 0155 · What checks as tables give, and where the Python child writes on Windows

- Status: accepted
- Date: 2026-12-22

## Context

Issue #885 found results MG-REQ-0806 left open: a NULL in `range`, lists with no table form, the
name a test is reported under, and what the fingerprint takes. It also found that `validate` never
reads `checks`, against MG-REQ-0801.7. The work of #800 showed two facts of Windows that the rules
of the confined child did not name: the folder of the AppContainer, and a UDP datagram the system
drops without an error.

## Decision

- `range` is replaced by an expression that says what it did with a NULL. A replaced option gives
  the results it gave.
- `relationship` takes one target or a list. Any other pair on one column is left to the user:
  `migrate` names it and does not choose.
- A test is reported by the TOML the user wrote. The old form keeps its names until it is migrated.
- The fingerprint takes one text per test, the same for both forms, and nothing for a model
  without tests. A model with tests may be computed again once after the upgrade.
- On Windows the folder of the container is the second place the child writes. The system creates
  it and it ends with the child.

## Rejected

- `BETWEEN` alone: a migrated project could stop publishing on a NULL that passed before.
- Merging two entries of one column in `migrate`: the number of tests would change in silence.
- Clock functions in `expect`: two runs of the same data would differ (MG-REQ-0804).
