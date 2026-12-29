---
id: project-tools
title: Commands that edit and explain the project for the user
crate: mergus-cli
phase: "0.14"
status: draft
depends_on: [project-folder-config]
---

# Project tools

The user never needs to remember where an option lives.

### MG-REQ-0351 · explain

`mergus explain <model>` MUST print every effective option of the model with its value and
origin (MG-REQ-0335), its inputs, its published name and its engine per step.

- Kind: behavior
- Verify: test `mg_req_0351_explain_prints_values_and_origins`

### MG-REQ-0352 · config

`mergus config <model> <option>=<value>` MUST write the option in the model's section of the
`mergus.toml` of the model's folder, creating file or section if needed, preserving comments
and order, and MUST validate the result before saving.

- Kind: behavior
- Verify: test `mg_req_0352_config_writes_right_file_preserving_comments`

### MG-REQ-0353 · suggest

`mergus suggest <model>` MUST propose options from deterministic rules over the model and
source metadata (size, time columns, primary keys). With `--apply` it writes them through
`config`. It MUST NOT use AI or the network beyond the configured sources.

- Kind: behavior
- Verify: test `mg_req_0353_suggest_is_deterministic`

### MG-REQ-0354 · mv

`mergus mv <old> <new>` MUST move or rename a model file and its configuration section
together, and update `contracts/<model>.json` if present.

From phase 0.10 it takes the names of tables, as MG-REQ-0387.4 and MG-REQ-0390 say.

- Kind: behavior
- Verify: test `mg_req_0354_mv_moves_model_and_configuration`
- Decision: 0201

### MG-REQ-0355 · fmt

`mergus fmt` MUST rewrite every TOML file of the project in canonical order and spacing
without changing its meaning. `mergus fmt --check` exits 1 when a file is not formatted. The
command exists since phase 0.9 for `.sql` models (MG-REQ-0699).

- Kind: behavior
- Verify: test `mg_req_0355_fmt_preserves_meaning`

### MG-REQ-0356 · contract lock

`mergus contract lock <model>` MUST write `contracts/<model>.json` with the columns, types and
nullability of the model's real output.

- Until: 0.10 (replaced by MG-REQ-0600, decision 0201)
- Kind: behavior
- Verify: test `mg_req_0356_contract_lock_writes_real_schema`

### MG-REQ-0357 · ls --config

`mergus ls --config` MUST list every model with its table, whether it is stored, by parts or with history, its number of checks
and its owner.

- Kind: behavior
- Verify: test `mg_req_0357_ls_config_lists_models`
- Decision: 0201

### MG-REQ-0358 · Impact before effect

When a configuration change alters a model's publication, way of being computed or name,
`mergus plan` MUST show it before execution, classified as no data effect, compatible,
possibly incompatible, or affecting history.

- Kind: behavior
- Verify: test `mg_req_0358_plan_classifies_configuration_impact`
- Decision: 0201

### MG-REQ-0377 · Model steps edited through the runtime

The runtime MUST offer operations that add, edit, rename, move and delete the steps of a
`.sql` model, writing the model file itself, so that no client writes the code around a
step, and one operation that saves the text of a `.py` model. From phase 0.10 the only operation is
that of MG-REQ-0377.7, for a model of either language: those of MG-REQ-0377.1 to .6 have no caller
and are deleted with their code and tests (decision 0171):

1. MG-REQ-0377.1: the client gives only a step's name, title and text. Mergus writes the
   file in the form of MG-REQ-0677, with the code around each step.
2. MG-REQ-0377.2: a new step is placed after a given step, or first. Its name is `_step<N>`
   and its text is a template that reads the step before it: `SELECT * FROM <previous>`. The
   step after the new one reads the new one wherever it read the step before. A new first step
   reads the first relation the former first step read, in the order of the text, and the
   former first step reads the new one wherever it read that relation. When the former first
   step read none, the text is `SELECT 1 AS id`, and the former first step is left as written.
3. MG-REQ-0377.3: after an add, a move or a delete, Mergus renames every `_step<N>` to its new
   position and rewrites the references to the renamed steps in the other steps. A name the
   user gave is kept. Renaming a step rewrites its references the same way. The last
   step is always `_step<N>` (MG-REQ-0672.2). Moving a step chains the steps around its old
   place as a delete does, and those around its new place as an add does; the moved step reads
   its new previous step wherever it read the old one.
4. MG-REQ-0377.4: deleting a step makes the step after it read the step before the deleted
   one, wherever it read the deleted one. Deleting the first step makes the next step read
   the first relation the deleted step read, in the order of the text; when it read none, the
   next step is left as written. A reference to a column that no longer exists is left as
   written, and is the error of the step that has it.
5. MG-REQ-0377.5: deleting every step leaves one step, `SELECT * FROM <relation>`, on
   the first relation the former first step read, or `SELECT 1 AS id` when it read none. A
   model never has zero steps.
6. MG-REQ-0377.6: each operation returns the new list of steps and the validation result of
   the model, with the CLI's errors.
7. MG-REQ-0377.7: the operation that saves a `.py` model takes the whole text of the file,
   writes it unchanged and returns its steps (MG-REQ-0612; from phase 0.10 its parts, MG-REQ-0625) and
   the validation result. The
   step operations above refuse a `.py` model with a typed error that names this operation.
8. MG-REQ-0377.8: an operation that cannot be done writes nothing and is an error with the next
   free `MG-06xx` code and exit code 1 that says why: a `.py` model, a step or a place that does
   not exist, a file whose steps cannot be read. A text that is not exactly one query is the
   error of MG-REQ-0374, and nothing is written either. Any other result is written, and its
   errors are in the validation result: a step may name what does not exist yet.
9. MG-REQ-0377.9: from phase 0.10 the same operation saves the text of a declaration, and one more writes the lines that MG-REQ-0609 proposes.

- Kind: behavior
- Verify: test `mg_req_0377_model_steps_round_trip`
- Phase: 0.9
- Decision: 0078, 0106, 0143, 0171, 0201
