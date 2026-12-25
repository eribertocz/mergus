---
id: contracts-menura-program
title: The Menura program: found, fetched and read
crate: mergus-menura
phase: "0.10"
status: draft
depends_on: [contracts-menura-inputs]
---

# The Menura program

Menura stays a program and a product of its own. Mergus needs it only when the project has a
semantic model (MG-REQ-0751), and then the person installs nothing by hand.

### MG-REQ-0221 · Mergus finds Menura, or fetches it verified

From phase 0.10, when a command needs Menura, Mergus MUST use the first of these, in this order:

1. MG-REQ-0221.1: the file that the environment variable `MERGUS_MENURA` names, an absolute path.
   An installer or the person sets it. When it is set, nothing else is tried: a file that is
   missing or of a version Mergus does not accept is an error;
2. MG-REQ-0221.2: the program `menura` on `PATH`, when its version is accepted. An entry of `PATH`
   that is relative, or that lies inside the project, is skipped. A version not accepted is named
   in a notice, and the search goes on;
3. MG-REQ-0221.3: Mergus's own copy, in `menura/<version>/` under the cache of MG-REQ-1550. The
   first time, it
   downloads the archive of the pinned release for the platform from the release of
   `https://github.com/eribertocz/menura`, over verified TLS, and compares its SHA-256 with the one
   recorded in the Mergus binary before it opens it. A file that differs is deleted and is an
   error. Two commands at once leave one whole copy;
4. MG-REQ-0221.4: the accepted versions are the pin and every later release of the same major
   version. `MERGUS_NO_DOWNLOAD=1` forbids the download of .3;
5. MG-REQ-0221.5: with no program, the command stops before any data is written with its own next
   free `MG-02xx` code, exit code 1. The message says why it is needed (the project has metrics),
   the host that could not be reached when that is the cause, and the ways to go on: connect once,
   or put the file of the release in place and set `MERGUS_MENURA`. It never asks for Rust;
6. MG-REQ-0221.6: no path of a program is read from a project file. `mergus doctor` shows which
   program is used, its version and where it comes from.

It replaces MG-REQ-0299.3 for users; CI installs the pin by the same clause .3.

- Kind: behavior
- Verify: test `mg_req_0221_menura_found_or_fetched_verified`
- Depends: MG-REQ-0299, MG-REQ-1550, MG-REQ-1067
- Decision: 0173

### MG-REQ-0222 · Newer members are ignored

Mergus MUST ignore a member it does not know in a document that Menura prints, at any depth, as
Menura's CON-6.4 asks of its consumers. A known member that is missing, has another type or holds a
value outside its enumeration is still refused as MG-REQ-0299.5 says. The contract tests run the
lowest and the newest accepted release of MG-REQ-0217.2 on models with and without deprecated
forms.

- Kind: behavior
- Verify: test `mg_req_0222_unknown_menura_members_ignored`
- Depends: MG-REQ-0299, MG-REQ-0217
- Decision: 0173
