# 0199 · One folder at first, any place for who needs it

- Status: accepted
- Date: 2026-12-27
- Amends: 0042, 0170, 0197
- Rules: MG-REQ-0538, MG-REQ-0539, MG-REQ-0535, MG-REQ-1301, MG-REQ-1349, MG-REQ-1447, MG-REQ-1461, MG-REQ-1557

## Context
The screen that creates a project asked only for its folder. Another disk for the data, or the catalog apart from the data, was written by hand in `project.toml`,
and a store that already had data was moved by hand.

## Decision
The owner asked on 2026-12-27 for this to be solved well without limiting the person. One folder is proposed for everything; "Change" separates the catalog from the
data; Settings gives each store its own places and moves what is there.
The owner also decided that who creates a project chooses, on that screen, who keeps the catalog: Mergus, with Quack (decision 0197), or PostgreSQL. It comes with
both in 0.12, and either one works with data in a folder or in an object store.

## Alternatives
- Two folders asked of everybody: who begins does not know what a catalog is, and most need one.
- One folder and no other choice: no fast disk for the catalog, and no large one for the data.

## Consequences
Together, the folder is moved whole and still works. Apart, a copy of the data folder alone cannot be opened, because the keys are in the catalog, and both
folders have to be saved: the copy that Mergus makes takes both.
