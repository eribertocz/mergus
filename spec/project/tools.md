---
id: project-tools
title: Commands that edit and explain the project for the user
crate: mergus-cli
phase: "0.9"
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

- Kind: behavior
- Verify: test `mg_req_0354_mv_moves_model_and_configuration`

### MG-REQ-0355 · fmt

`mergus fmt` MUST rewrite every TOML file of the project in canonical order and spacing
without changing its meaning. `mergus fmt --check` exits 1 when a file is not formatted.

- Kind: behavior
- Verify: test `mg_req_0355_fmt_preserves_meaning`

### MG-REQ-0356 · contract lock

`mergus contract lock <model>` MUST write `contracts/<model>.json` with the columns, types and
nullability of the model's real output.

- Kind: behavior
- Verify: test `mg_req_0356_contract_lock_writes_real_schema`

### MG-REQ-0357 · ls --config

`mergus ls --config` MUST list every model with its published name, refresh mode, tests count
and owner.

- Kind: behavior
- Verify: test `mg_req_0357_ls_config_lists_models`

### MG-REQ-0358 · Impact before effect

When a configuration change alters a model's publication, refresh mode or published name,
`mergus plan` MUST show it before execution, classified as no data effect, compatible,
possibly incompatible, or affecting history.

- Kind: behavior
- Verify: test `mg_req_0358_plan_classifies_configuration_impact`

### MG-REQ-0377 · Model steps edited through the runtime

The runtime MUST offer operations that add, edit, reorder and delete the steps of a model and
set each step's engine, writing the model file itself, so that no client writes model code:

1. MG-REQ-0377.1: a model of one DuckDB step is written as a `.sql` file; any other model as a
   `.py` file with one function per step, as `model/python.md` defines; Mergus writes the
   function definitions, their parameters and their returns, and the client gives only each
   step's engine, inputs and transformation;
2. MG-REQ-0377.2: reading a written file gives back the same steps, engines, inputs and
   transformations, byte for byte;
3. MG-REQ-0377.3: a file edited by hand that `model/python.md` accepts is read as steps the
   same way; a file whose code is not one transformation per step is shown as one block,
   edited as text;
4. MG-REQ-0377.4: the operations are the ones the UI (MG-REQ-1408) and the MCP adapter
   (MG-REQ-0290) use, with the CLI's validation and errors.

- Kind: behavior
- Verify: test `mg_req_0377_model_steps_round_trip`
- Decision: 0078

### MG-REQ-0378 · Each step is checked on every row

The preview of a model step, in `mergus dev` (MG-REQ-1308), the UI (MG-REQ-1408) and the MCP
adapter, MUST compute that step and the steps before it over every row of their inputs in the
environment, never over a sample of them:

1. MG-REQ-0378.1: an error raised by any row stops the preview at the step that raised it and
   names the step, the error with its code and, when the engine reports it, the value and the
   count of rows that raise it, such as `strptime` on `30/02/2026`;
2. MG-REQ-0378.2: a step that ends shows its first 100 rows and its total row count; only the
   rows shown are limited, never the rows computed;
3. MG-REQ-0378.3: a preview writes only to work, publishes nothing and moves no pointer.

- Kind: behavior
- Verify: test `mg_req_0378_step_preview_covers_every_row`
- Depends: MG-REQ-0377, MG-REQ-1308
- Decision: 0106
