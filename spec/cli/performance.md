---
id: cli-performance
title: Performance targets
crate: mergus-cli
phase: "0.12"
status: draft
depends_on: [architecture-principles]
---

# Performance targets

Every target is a benchmark in CI (MG-REQ-0181), on reference machines that #680 defines
before this file's phase (0.12).

### MG-REQ-1341 · CLI responsiveness

`mergus --help` MUST start in under 50 ms; `validate` of a 200-model project without querying
sources MUST finish in under 1 s; completions, once they exist
(MG-REQ-1311), MUST answer in under 100 ms.

- Kind: behavior
- Verify: test `mg_req_1341_cli_latency_targets`

### MG-REQ-1342 · Data volume targets

On a 16 GB laptop Mergus MUST complete the TPC-H SF10 reference project; on the reference
server SF100; and a model five times larger than RAM MUST finish using spill.

- Kind: behavior
- Verify: test `mg_req_1342_volume_targets`

### MG-REQ-1343 · Binary size and startup

The core binary MUST be under 40 MB and start in under 20 ms.

- Kind: behavior
- Verify: test `mg_req_1343_binary_size_and_startup`

### MG-REQ-1353 · Scale with bounded memory

On the reference server, Mergus MUST load and publish a project of one million entities with
60 monthly partitions (60 million rows), incrementally and in full, with a peak resident memory
under the configured `memory` limit (MG-REQ-1501), and then the same with ten times the
entities. The benchmark records rows per second and peak memory for each, and fails when either
regresses by more than 10 % against the last release.

- Kind: behavior
- Verify: test `mg_req_1353_scale_with_bounded_memory`
- Phase: 0.12
- Depends: MG-REQ-0279, MG-REQ-0460, MG-REQ-1342
- Decision: 0118

### MG-REQ-1355 · Work grows with the change, not with the history

The work of a command MUST grow no faster than the size of the project and of the data it changes:

1. MG-REQ-1355.1: `validate`, `ls`, `plan` and one turn of the scheduler visit each model and each
   dependency a bounded number of times, whatever the depth of the graph and the number of gold
   tables, and read and parse each file of the project once.
2. MG-REQ-1355.2: a run reads each registry of raw and ops a bounded number of times, whatever the
   number of its tables, and writes nothing in a registry for each unchanged table alone: what
   has to be recorded goes in one commit.
3. MG-REQ-1355.3: writing an audit entry reads and writes a bounded part of the log.
4. MG-REQ-1355.4: the tests count reads, writes and visits through the ports, on two sizes of the
   same project, never the time.

- Kind: behavior
- Verify: test `mg_req_1355_work_grows_with_the_change_in_a_plan`
- Phase: 0.9
- Decision: 0163

### MG-REQ-1356 · Help

`mergus --help` MUST print the usage and every command, and `mergus <command> --help` the usage of
the command and its options, each with one line that says what it does. Both exit with code 0,
read no project and take the text from the one table of commands.

- Kind: behavior
- Verify: test `mg_req_1356_help_lists_commands_and_options`
- Phase: 0.9
