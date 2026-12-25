# 0173 · Mergus stands alone, and one door for the programs beside it

- Status: accepted
- Date: 2026-12-25
- Amends: 0011, 0053, 0120, 0168
- Rules: MG-REQ-0143, MG-REQ-0220 to MG-REQ-0222, MG-REQ-0293, MG-REQ-0299, MG-REQ-0412, MG-REQ-0465,
  MG-REQ-0527 to MG-REQ-0529, MG-REQ-0688, MG-REQ-0719, MG-REQ-0751, MG-REQ-0752, MG-REQ-0915,
  MG-REQ-0916,
  MG-REQ-1063, MG-REQ-1066 to MG-REQ-1073, MG-REQ-1230, MG-REQ-1410, MG-REQ-1431, MG-REQ-1433,
  MG-REQ-1451,
  MG-REQ-1443, MG-REQ-1447, MG-REQ-1452, MG-REQ-1459, MG-REQ-1466, MG-REQ-1469 to MG-REQ-1473, MG-REQ-1555, MG-REQ-1556, MG-REQ-1629, MG-REQ-1634

## Context
The owner asked for two audits, of Mergus and of Nucifraga, each used alone and inside Ornis, and
approved one proposal from both on 2026-12-25. Tried with Mergus 0.9.1:

- A project with `[gold]` and no semantic model ends in `MG-0710` and publishes nothing. The flow from a
  file to a published table of 0.10 (MG-REQ-1451) writes no semantic model, so it would have failed.
- With one, a machine without Menura computes and does not publish, and the fix asked for Rust.
- A load cut in half, a row already read changed and the load resumed: the change never arrived, 3
  times of 3, with every run reported as correct.
- Menura 1.7.0 adds an optional member and Mergus refuses it, against Menura's CON-6.4.
- `validate` runs, unconfined, a program that the project names.

## Decision
- **Metrics are optional.** Menura protects metrics; with none there is nothing to protect. The manifest
  of a project without them is version 2, and version 1 does not change, so Accipiter, which
  requires `model_hash`, reads what it read.
- **Saving is not publishing.** A file, like a database, can be saved as a source and used later (the owner,
  2026-12-25): "Add data" offered only "Publish" for a file (MG-REQ-1451, MG-REQ-1452).
- **Adding data asks nothing** (the owner, 2026-12-25). A column that looks personal is left out, as a run already
  does (MG-REQ-0406), so the safe answer needs no question, and it is decided from its own menu when it is
  needed (MG-REQ-1473). Asking first stopped a person who only wanted to save; loading it first would keep
  what nobody chose to keep.
- **Menura is brought, not asked for,** verified by a hash inside Mergus, and stays a program apart.
- **The bound of a load comes from the source, before it reads.** A clock of Mergus is wrong for a
  numeric column and for a source whose clock differs.
- **No project file names a program to run.** Paths come from the person or the installation, also for
  Ornis, by `MERGUS_MENURA` and `MERGUS_PYTHON`.
- **One door for programs,** the HTTP API, the same with Ornis and without it. What cannot be undone
  ends in Mergus by the person's own hand. The limits of the door are written beside it.
- **The rest by its version:** several machines, power cuts and cleaning in 0.12, where a finding
that comes
  from reading is first shown by a test; Mergus as a service, scheduler and read door together, in 1.1.

## Alternatives
- Menura inside the archive of Mergus: ties two versions and is there twice beside Ornis.
- An empty semantic model written by Mergus: Mergus would write what it holds opaque (MG-REQ-0231).
- Making `model_hash` optional in version 1: breaks a closed schema its readers rely on.
- The time a load began as the watermark: see above.
- A path of Menura in `project.toml`: a project of somebody else would choose the program.
- The door of the server brought forward from 1.1: Ornis has no date to install Nucifraga.

## Consequences
0.10 gets four more issues and 0.11 one; MG-REQ-0751 comes before the flow of a file (#861).
Accipiter accepts
version 2 when it wants to show such tables. REQ-1.8 of #906 is MG-REQ-1469 to MG-REQ-1472, and the
detail of it that Nucifraga needs is sent to it with the owner's word. The text of 0168 that says REQ-1.10
is done was wrong: `contracts/consumers.md` is right from this decision.
