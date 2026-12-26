# 0175 · A project can move, and its models say who changed them

- Status: accepted
- Date: 2026-12-25
- Amends: 0171
- Rules: MG-REQ-0530, MG-REQ-1467, MG-REQ-1475, MG-REQ-1476, MG-REQ-1557, MG-REQ-1558, MG-REQ-1559, MG-REQ-1560

## Context
The owner asked what happens to who used Mergus alone, with many models, and later installs Ornis, and
whether Mergus knows who made or changed a model. Tried with 0.9.1:

- A copy passes `backup verify`, and `run` on it in another folder fails with `MG-0902` or `MG-0506`: the
  DuckLake catalog remembers its data path, and Mergus attaches it with another one. `backup verify`
  already overrides it. With only the files of the project, everything is computed again and works.
- The audit log says who ran, not which model changed nor who changed it.
- `migrate` takes only the previous minor version, so who comes from further back has no way.

## Decision
1. A moved store works where it is (0.10). It is a defect, not a feature.
2. The history of a model is taken when it is run or published, not at each save (0.11). It names a person
   only when Mergus knows it. A project is edited with any editor, and Mergus neither forbids it nor guesses.
3. One encrypted file carries a project, and `import` brings it to an empty installation (0.12). Ornis
   installs Mergus empty and calls the same command: one way for everybody. What arrives waits for a person,
   because it brings code and the first Mergus may still read the same sources.
4. The name is `import`: `restore` recovers the installation it runs in.

Agreed with Ornis on 2026-12-25: the two commands enter C6 1.3; the key arrives as a file; the places and
the addresses are those of the new installation.

## Alternatives
- Taking the author from Git or from the owner of the file: often another person, and it would look certain.
- Forbidding changes outside Mergus: it ties the user, and any editor can still do it.
- Importing into a project with content: two models of one name have no right answer.
- A file without encryption: the raw catalog holds the keys of its data.

## Consequences
Rollback does not cross a move until the next publication. The texts of the models grow the ops directory,
once for each different text.
