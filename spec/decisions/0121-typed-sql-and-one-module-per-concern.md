# 0121 · Typed SQL, typed port failures and one module per concern from 0.9

- Status: accepted
- Date: 2026-12-14
- Context for: MG-REQ-0151 to MG-REQ-0156, MG-REQ-0184, MG-REQ-1746,
  `architecture/code.md`, `architecture/dependencies.md`, roadmap phase 0.9

## Context
The audit of 2026-12-14 (decision 0112, issue #684) found that the SQL check sees only
`format!`, `write!` and `concat!` literals that start with one of eleven keywords: seven
formatted statements and about 43 `push_str` fragments are not seen. Four quoting functions
exist while the code says one. 92 port failures are `Failed(String)`, so network, permission
and disk failures all become the internal error `MG-1304` with exit code 10, and a scheduler
cannot tell a retryable failure from a defect. Civil-date code exists in seven places, two
JSON Schema validators exist, and 26 crates are built in two versions.

## Decision
- A text pattern cannot prove SQL safe; a type can. Statement text is one type built only
  from constant text, quoted identifiers and literals, and other values of the type; the
  Database port takes nothing else (MG-REQ-0151). The waiver comment of MG-REQ-0184 ends in
  0.9.
- One quoting module (MG-REQ-0152), one civil-time module (MG-REQ-0154), one contract
  validator (MG-REQ-0155).
- Port failures carry six kinds with their own codes in the architecture range and the exit
  codes of the exit-code table, so retries (MG-REQ-0736) see transient failures as exit 3
  (MG-REQ-0153).
- `multiple-versions = "deny"` with listed exceptions (MG-REQ-0156).

## Consequences
Runs that today end with exit code 10 on a network, timeout or disk failure end with 3 from
0.9, and with 6 or 1 for denied access and missing or undecodable files. This is a fix of a
misclassified failure, not a change of a documented exit code: `MG-1304` keeps its meaning.
