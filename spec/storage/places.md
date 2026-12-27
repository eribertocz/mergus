---
id: storage-places
title: Where the data is kept
crate: mergus-runtime
phase: "0.11"
status: draft
depends_on: [storage-profiles, storage-zones]
---

# Where the data is kept

```text
<folder of the data>/          one folder, chosen when the project is made
  raw/   intermediate/   gold/   operations/
     catalog + data files      together, or each in its own place
```

### MG-REQ-0538 · One folder at first, any place for who needs it

Mergus MUST propose one folder for all the data of a project, and let the person choose another place for any part of it:

1. MG-REQ-0538.1: "Create a project" (MG-REQ-1461.1) shows one line, "Your data is kept in `<folder>`", with "Change". The folder proposed is
   `<folder of the project>-data`, beside the project and not in it, because a catalog holds keys (MG-REQ-0515) and the project goes to
   Git. The person who changes nothing answers nothing.
2. MG-REQ-0538.2: "Change" takes the folder of the data and, off at first, "Keep the catalog in another place", which takes a second folder.
   Both hold for every store, each in a folder of its own inside.
3. MG-REQ-0538.3: Settings, Storage, lists each store with the folder of its data, the folder of its catalog, its size and the free space of
   the disk. There each store may have its own two folders. The stores of another environment that has them are listed apart.
4. MG-REQ-0538.4: a folder is typed or pasted, and the server completes it with the names of the folders that exist. Before it is accepted, Mergus checks
   that it can write there, that there is room, that no other project or store uses it and that it is not inside the project;
   each refusal says what to do. A folder of the network is accepted with the warning of MG-REQ-0528.
5. MG-REQ-0538.5: the answers are written in `project.toml` as `location`, `catalog` and `data_path` (MG-REQ-0521), only those that differ from the default of
   the profile, so that who edits the file and who uses the screen see the same.
6. MG-REQ-0538.6: `mergus init` asks for the name and the folder of the data, and takes `--data <folder>` and `--catalog <folder>`.
   A profile `cloud` is written in `project.toml`, and from phase 0.12 the screen lets the person choose PostgreSQL and an object store too (MG-REQ-0535.7).
7. MG-REQ-0538.7: where an installer sets the places (MG-REQ-1550.4), the screen shows them and says who changes them.

- Kind: behavior
- Verify: test `mg_req_0538_places_chosen_when_the_project_is_made`
- Depends: MG-REQ-0521, MG-REQ-0531, MG-REQ-1461
- Decision: 0199

### MG-REQ-0539 · A store moves to another place

A person MUST be able to move the data, the catalog or both, of one store or of all, at any time, from Settings, Storage, or with
`mergus storage move [--store <name>] [--data <folder>] [--catalog <folder>] [--env <name>] [--dry-run] [--json]`:

1. MG-REQ-0539.1: before, it says what is copied, how much and the free space of the new place. It begins when the person confirms, and
   shows how far it is. Meanwhile the project can be read, and what writes waits.
2. MG-REQ-0539.2: Mergus copies, checks that each file is equal, and only then writes the new place in `project.toml`. Interrupted, the former place is still the one
   in use, and the same command goes on from what was copied.
3. MG-REQ-0539.3: a move of gold ends with a publication that computes nothing and names the new place (MG-REQ-0530.2), so that readers
   follow it.
4. MG-REQ-0539.4: the former folder stays until the person deletes it, with one button on the same page that says its size. Mergus deletes only the files of its store.
5. MG-REQ-0539.5: who moved the folder by hand, or whose disk has another letter, says where it is now, with "It is in another folder" or `--found`:
   nothing is copied, Mergus checks that the files are there (MG-REQ-0530.3) and writes the new place. The error of a store that is not found offers it.
6. MG-REQ-0539.6: a catalog or data in a local folder outside the `location` of its store is a part of the store: a copy in one file takes it and
   `import` brings it (MG-REQ-1557, MG-REQ-1558).

- Kind: behavior
- Verify: test `mg_req_0539_store_moved_whole_or_not_at_all`
- Depends: MG-REQ-0530, MG-REQ-0538
- Decision: 0199
