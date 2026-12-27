# 0200 · The store belongs to the company

- Status: accepted
- Date: 2026-12-27
- Amends: 0042, 0089, 0197, 0198
- Rules: MG-REQ-0018, MG-REQ-0515, MG-REQ-0532, MG-REQ-0534, MG-REQ-0537, MG-REQ-0540, MG-REQ-0541, MG-REQ-1053, MG-REQ-1546

## Context
No rule said what Mergus is for, nor whose the data is. So others took the data for Mergus: catalogs with a key that it never showed, a keeper that only it could
reach, raw always encrypted, a store of the company refused, and all the data loaded again when a version changed.

## Decision
The owner decided on 2026-12-27: Mergus is an ELT tool. It brings the data, keeps it as it arrived in the store of the company and turns it into tables there. The store
and the data belong to the company, and Mergus only works in them. If Mergus is removed, the data is still there and other programs open it.

## Alternatives
- The store as a part of Mergus: nobody changes the tool without losing or exporting the data.
- Nobody as the owner: nobody decides who sees the data, when it is deleted, or answers for it.

## Consequences
Mergus still is the only one that writes its tables (MG-REQ-0141): that is a task, not property. No compatibility until 1.0 (decision 0198) reaches the forms, the
contracts and what Mergus keeps for itself, not the tables of the company. The copy for readers (MG-REQ-0540.1) is tried on the three systems before it is implemented.
