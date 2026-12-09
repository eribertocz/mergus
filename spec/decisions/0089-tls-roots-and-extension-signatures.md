# 0089 · TLS roots and refused extension signatures

- Status: accepted
- Date: 2026-12-09
- Context for: phase 0.6 (`security/protection.md` MG-REQ-1052.1, MG-REQ-1058.1), #480, #561

## Context
MG-REQ-1052.1 said "the system's trust roots", but libpq's `verify-full` checks the file in
`sslrootcert`, or `~/.postgresql/root.crt`. The system store needs `sslrootcert=system`, which
only libpq 16 and later accept, and the libpq inside the DuckDB `postgres` extension may be older.
The error codes of MG-REQ-1052.1 and MG-REQ-1058.1 were "next free", while spec #552 already
takes `MG-1010` to `MG-1012`, and the only typed extension error says "not cached", which is
wrong for a cached file whose signature is rejected.

## Decision
1. **Roots are the driver's.** Mergus keeps a given `sslrootcert` (a private CA is the user's
   explicit choice) and adds none. Adding `sslrootcert=system` could break every connection on an
   older libpq; shipping our own root bundle would need a new dependency. The guarantee that
   matters, no `sslmode` weaker than `verify-full` outside local connections, is unchanged.
2. **Codes.** The weak `sslmode` refusal is `MG-1013`. The rejected signature is `MG-1014`, exit
   code 6 (security), with its own variant in the `Database` port.

3. **Windows spill directory.** The Rust standard library cannot set a Windows access list, and
   a crate that can needs `unsafe` code or a new dependency. In 0.6 the private directory on
   Windows inherits its parent's access list; a private access list comes in phase 0.7.

## Consequences
- #480 implements both codes; #552 merges first, so the codes do not collide.
- A database whose certificate needs a root outside libpq's default must name it in
  `sslrootcert`.
