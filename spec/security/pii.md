---
id: security-pii
title: Personal data handled at the door, detection and labels
crate: mergus-security
phase: "0.6"
status: draft
depends_on: [security-secrets, extract-sources]
---

# Personal data

```toml
# sources/erp.toml
[pii]
"customers.email"    = "pseudonymize"
"customers.phone"    = "block"
"customers.notes"    = { allow = true, reason = "free-text support notes, legal basis X" }
"customers.tax_id"   = { pseudonymize = "digits" }
"products.name"      = { none = true, reason = "product names, not people" }
```

| Decision | Effect |
|---|---|
| `block` | The column is excluded from the extraction query; it never leaves the source |
| `pseudonymize` | The value is replaced by hex `HMAC-SHA256(environment key, normalized value)` |
| `allow` | Passes unchanged with label `pii`; requires `reason`; audited |
| `none` | Not personal: passes unchanged with no label; requires `reason`; audited. For a column the detector flags wrongly |

### MG-REQ-1031 · Applied at extraction

PII decisions MUST be applied during extraction, from the first load, so that blocked and
pseudonymized values never reach raw.

1. MG-REQ-1031.1: a key of `[pii]` is `"<table>.<column>"` of a declared table; a key that
   names no declared table is a validation error with its own next free `MG-10xx` code and
   exit code 1, before any source is read. A key naming a column the table does not have when
   it is read stops that table only, as MG-REQ-0407 does, with its own next free `MG-10xx` code
   and exit code 1, naming the table and the column; the other tables of the source load. A
   column of the last load that is missing is reported by MG-REQ-0407.2 instead;
2. MG-REQ-1031.2: on every extraction, the first one included, a column raw does not have
   that has no decision and that the detector flags (MG-REQ-1032) is held as MG-REQ-0406
   says: it does not reach raw, the other columns load, and the incident names it;
3. MG-REQ-1031.3: a raw column takes the label `pii` from `allow` and `pseudonymized` from
   `pseudonymize`; a blocked column is absent from raw; a column decided `none` has no label
   and is never held by the detector. Labels are not stored in raw: lineage (MG-REQ-1035) and
   the manifest (MG-REQ-1037) take them from the source's `[pii]` decisions of the run;
4. MG-REQ-1031.4: `block` or `pseudonymize` on a column that is the table's `key`, its
   `incremental` column or its `deletes = "column:<name>"` column is a validation error with
   its own next free `MG-10xx` code and exit code 1, before any source is read. It names the
   table, the column and what Mergus uses it for: Mergus needs the column's real values to
   resume, to find new rows and to detect deletes;
5. MG-REQ-1031.5: `block` or `pseudonymize` on a source that is not copied into raw
   (`mode = "connect"`, `mode = "live"` or `raw = false`) is a validation error with its own
   next free `MG-10xx` code and exit code 1, before any source is read, naming the source and
   the column, with the fix `mode = "copy"` and `raw = true`. Mergus never accepts a decision
   it does not apply. It ends in phase 0.10, when every source is copied (MG-REQ-0466).

- Kind: behavior
- Verify: test `mg_req_1031_pii_applied_before_raw`
- Depends: MG-REQ-0146
- Decision: 0076, 0080, 0084

### MG-REQ-1032 · Detector

New and first-seen columns MUST be checked by name (lists in English, Spanish and Portuguese:
email, correo, dni, ssn, phone, telefono, iban, name, nombre, address, direccion and similar)
and by patterns on a small in-memory sample never stored (emails, cards with Luhn, IBAN,
phones). The detector is local and deterministic, without AI or external services.

- Kind: behavior
- Verify: test `mg_req_1032_detector_names_and_patterns`

### MG-REQ-1033 · Keyed pseudonyms

Pseudonyms MUST use a per-environment key from the secret chain. Mergus MUST NOT clean or
change a value on its own: a value is hashed as it comes, unless its decision names a form, so
that the same value always yields the same pseudonym across loads and sources of one
environment.

1. MG-REQ-1033.1: the key is the secret `pii_key` (MG-REQ-1001), resolved once per run; its
   bytes are the HMAC key and MUST be at least 32 bytes. A project with any `pseudonymize`
   decision and no `pii_key`, or a shorter one, fails before any source is read with `MG-1003`
   and the fix `mergus secret set pii_key`; `mergus doctor` lists `pii_key` with its origin
   (MG-REQ-1004). Until environments are due, the project has one environment and one key;
2. MG-REQ-1033.2: the value is cast to `VARCHAR` as DuckDB writes it, then normalized by the
   form the decision names, if any: `{ pseudonymize = "text" }` trims; `"email"` trims and
   lowercases; `"digits"` keeps only the characters `0` to `9`. The short form
   `"pseudonymize"` names no form: the value is hashed exactly as cast. Neither the detector
   nor the data ever chooses a form;
3. MG-REQ-1033.3: the pseudonym is the lowercase hex of HMAC-SHA256 over the normalized UTF-8
   bytes, a `VARCHAR` of 64 characters; NULL stays NULL. The computation is done by Mergus
   between reading and writing raw, never by sending the key to the source.
4. MG-REQ-1033.4: from phase 0.9, the key of every `dev-*` environment is the secret
   `pii_key_dev`, under the rules of .1 with its own name in the error and the fix. It is needed
   by a `pseudonymize` or an `allow` decision (MG-REQ-1205.3). `pii_key` is never resolved in a
   `dev-*` environment, nor `pii_key_dev` in another.

- Kind: behavior
- Verify: test `mg_req_1033_pseudonym_keyed_and_normalized`
- Decision: 0080, 0157

### MG-REQ-1034 · Key rotation is explicit

Rotating the PII key MUST be done only with `mergus secret rotate --pii`, which rebuilds the
affected raw and gold tables and is audited.

- Kind: behavior
- Verify: test `mg_req_1034_pii_rotation_rebuilds_and_audits`
- Phase: 0.13
- Decision: 0094

### MG-REQ-1035 · Labels follow lineage

Every column derived from a `pii` column MUST inherit the label. When lineage cannot prove
independence (for example opaque Polars code), the output inherits it. A label MAY be removed
only with a `none` entry and a reason, which is audited (MG-REQ-1055).

1. MG-REQ-1035.1: the labels are `pii` and `pseudonymized`; a column holding both takes `pii`;
2. MG-REQ-1035.2: in a SQL model, an output column takes the labels of every input column
   that its select expression references, through common table expressions, subqueries and
   `*`, as DuckDB's parser gives them; a column referenced only in `WHERE`, `JOIN ... ON`,
   `GROUP BY`, `HAVING`, `QUALIFY` or `ORDER BY` passes no label;
3. MG-REQ-1035.3: in a Python model, and in a SQL model whose parse does not resolve an output
   column to input columns, every output column takes the labels of every input column of the
   model;
4. MG-REQ-1035.4: a model removes the labels of one of its output columns with
   `pii = { <column> = { none = true, reason = "..." } }` in its options; an empty reason or an
   unknown column is a validation error.
5. MG-REQ-1035.5: the `pii` option is set only in the model's own options, never in a folder
   `mergus.toml`, and is not inherited. Each entry holds exactly one of `none = true` (MG-REQ-1035.4)
   or `allow = true` (MG-REQ-1036) and a non-empty `reason`. An entry with neither or both, or with
   an empty reason, is error `MG-1011`; an entry whose column is not an output column of the model
   is error `MG-1012`. Both are raised when the plan is built (stage 2), with exit code 1, naming
   the model and the column;
6. MG-REQ-1035.6: the labels are computed from the read project and the plan's lineage wherever
   they are needed, in stage 4 and again in stage 6; they cross no contract.
7. MG-REQ-1035.7: before stage 5, a model's output columns are those its parse names: an alias,
   a plain column reference, and each labelled input column that `*` passes. A model whose parse
   names every output column is resolved. For a model that is not resolved (a Python model, or a
   SQL model under MG-REQ-1035.3), the `MG-1012` check of clause .5 is not made in stage 2; it is
   made in step 1 of stage 6 (MG-REQ-0901), before any commit, against the model's real output
   columns, with the same code, exit code and message. A model whose `*` passes the columns of a
   model that is not resolved, or of a `NATURAL` join, is not resolved either; a column merged by
   `USING` takes the labels of both sides. A repeated name has the one it is stored under
   (`<name>_<n>`, MG-REQ-0639).

8. MG-REQ-1035.8: from phase 0.10 a model says which of its columns are personal in its declaration (MG-REQ-1038): .4, .5 and the checks of .7 end, a column marked `personal_data` has the label `pii`, or keeps `pseudonymized` when its values are pseudonyms already, and what lineage finds serves to
   warn and to hide.

- Kind: behavior
- Verify: test `mg_req_1035_pii_label_inherited_conservatively`
- Decision: 0086, 0201

### MG-REQ-1036 · Gold gate for allowed PII

Publishing a gold column labelled `pii` with decision `allow` MUST be an error in stage 4
unless the model declares `pii = { <column> = { allow = true, reason = "..." } }`.
Pseudonymized columns pass.

1. MG-REQ-1036.1: the PII gate of stage 4 (MG-REQ-0720) reports it as error `MG-1010`, exit
   code 1, one per column, naming the model and the column, with the fix line
   `pii = { <column> = { allow = true, reason = "<why>" } }`; the PII gate is checked from phase
   0.6 on.
2. MG-REQ-1036.2: stage 4 checks the output columns of MG-REQ-1035.7. A gold model that is not
   resolved is checked again in step 1 of stage 6, before any commit, against its real output
   columns, each of which takes the labels of MG-REQ-1035.3, in every run, whether the run
   computes the model or skips it; a column without its `allow` entry is reported there as in .1,
   and nothing is published. The message names the part of the query that lineage does not
   follow, and gives the `allow` line and the `none` line.

- Until: 0.10 (replaced by MG-REQ-1038, decision 0201)
- Kind: behavior
- Verify: test `mg_req_1036_gold_gate_blocks_allowed_pii`
- Decision: 0086

### MG-REQ-1037 · Labels in the manifest

The manifest MUST list, per table and column, the labels `pii` and `pseudonymized`.

1. MG-REQ-1037.1: each `table` of `mergus_manifest` gains the optional member `pii`, a
   non-empty array of objects {`column`, `labels`}, sorted by `column`, no column twice;
   `labels` is a non-empty array of `pii` and `pseudonymized`, sorted, each once. It is an array,
   not a map, because the contract schemas have no open object (`schemas/README.md`). Only
   labelled columns are listed; the member is absent when no column of the table is labelled.
   Every table carries it, `connect` and `live` ones included. The contract version becomes
   `1.1.0`.

- Kind: behavior
- Verify: test `mg_req_1037_labels_in_manifest`
- Decision: 0086

### MG-REQ-1038 · Personal columns are marked in the declaration

Which columns of a table hold data of a person MUST be said with `personal_data` in its declaration, with the meaning of Pauta. What enters raw, and how, stays in `[pii]` of the connection (MG-REQ-1031):

1. MG-REQ-1038.1: Mergus writes the marks of a loaded table from its decisions: `allow` and `pseudonymize` are `true`, `none` is `false`, and a column that nobody decided about has no mark. When they differ later, `validate`
   says so, with the line to change.
2. MG-REQ-1038.2: no log, event or alert holds a value of a row, and no message holds one of a personal column (MG-REQ-1069). For a table that has such a column, or reads one that has it, the texts of DuckDB and of Python are not passed on, because they may quote it, and in their place Mergus gives the rule, the
   model, the column and the number of rows. What is written in the project may be shown. The rows of a preview hide those columns (MG-REQ-1069, MG-REQ-1404).
3. MG-REQ-1038.3: a column that keeps the name of a personal one and does not say whether it is personal stops the model (`T116`). One that comes from a personal column by another name or inside another value, as far as lineage
   follows it, gives a warning that names both columns and the line to add, in `validate`, in `plan` and before a publication, until the declaration says `true` or `false`. In a Python model Mergus says that it cannot follow them.
4. MG-REQ-1038.4: the mark goes to the manifest and to the published catalog (MG-REQ-1037), and a change of a mark is audited (MG-REQ-1055).

- Kind: behavior
- Verify: test `mg_req_1038_personal_columns_marked_and_hidden`
- Phase: 0.10
- Depends: MG-REQ-0600, MG-REQ-1031, MG-REQ-1035
- Decision: 0201
