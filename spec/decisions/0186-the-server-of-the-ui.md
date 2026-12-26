# 0186 · The server of the UI

- Status: accepted
- Date: 2026-12-26
- Amends: 0111, 0144, 0168
- Rules: MG-REQ-0116, MG-REQ-0126, MG-REQ-1430, MG-REQ-1431, MG-REQ-1432, MG-REQ-1458

## Context
Implementing #854 showed four things that the rules did not allow or did not say.

## Decision
- **`mergus-cli` may depend on `mergus-http`.** There is one binary, and something has to start the server in it.
  Nothing else crosses from one edge to another, and the server still acts only through the command API.
- **`mergus ui --json` writes a document of its own**, `mergus_ui`. It says where the server listens, which is not an event of a
  run: as one, it would be a new major version of `mergus_events` for every reader.
- **The token is not an argument of the browser.** Any account of the computer can list the arguments of a program, and
  could use the token before the page does. A private file leads to the address, and the address printed in the
  terminal serves the browsers that cannot read it.
- **`TRACEPARENT`** takes the trace to the run, the name OpenTelemetry gives it between processes.

## Alternatives
- A crate for the binary alone: one more crate, and the same exception for it.
- Version 2 of `mergus_events`: two versions alive at once for one line.
- Ending the session when a token is used twice: it tells of the theft after the data were seen.

## Consequences
The threat model lists the file. #854 goes on with these rules.
