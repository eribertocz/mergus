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
