# mergus-runtime

The command API: one typed function for every command.

## What it does

- Gives each command of `mergus_cli` one function, for every edge: the binary today, Python,
  MCP and HTTP later (MG-REQ-0116). The function takes the ports of a machine, the call, a
  request and a listener, and returns what the command made or why it stopped.
- Reads a request with `mergus-command`, and refuses a wrong one with the code of the catalog
  before anything runs. The `run_started` event, `next` and the hash of an
  idempotency key say the same words whichever edge asked.
- Says what a command does while it runs to the listener of the edge, in the order it
  happens: the events of `contracts/events.md`, the diagnostics, the log lines, the result.
- Decides here, once, what every edge must do alike: the confirmation of an irreversible
  action (MG-REQ-1307), the idempotency key (MG-REQ-1313), the exit code (MG-REQ-0262), who
  the actor is (MG-REQ-1108), the journal and the audit chain (MG-REQ-1102).
- Asks a person through one trait, whatever it asks: a choice, a confirmation or a secret. A
  call without a person never waits for an answer.
- Runs `mergus ui` (MG-REQ-1430): it starts the server that the edge gives, prints its address,
  opens the browser through a private page, tells the pages what happens in the project and starts
  the runs they ask for, each a process of its own. Whoever opens that address can see and do
  everything there, as the person who started it: Mergus has no users and no roles
  (MG-REQ-1410).
- `on_this_machine` gives the ports of the machine the process runs on, and `Ports::guarded`
  a writer that refuses a secret value the command read (MG-REQ-0145).

## What it does not

- It prints nothing and reads no terminal: an edge shows what its listener hears.
- It holds no rule of the domain: `mergus-cycle` runs models, `mergus-publish` publishes and
  the lower crates check, plan and compute.
