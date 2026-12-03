# REC: Internal records

Declared mutations, durable outcomes, conflict recovery and concurrency.

| Order | Ticket | Phase | Sprint | Category | Priority | Size | Status | Depends on |
|---|---|---|---|---|---|---|---|---|
| 15 | [APP-013: Commit one declared internal record and recover outcome](../4-done/APP-013.md) | [PH01](../phases/PH01.md) | S02 | REC | P0 | L | Done | APP-012 |
| 16 | [APP-014: Prove command retries, conflicts and authorization race ordering](../4-done/APP-014.md) | [PH01](../phases/PH01.md) | S02 | REC | P0 | M | Done | APP-013 |
| 32 | [APP-030: Generalize forms and commands without weakening transaction invariants](../0-backlog/APP-030.md) | [PH02](../phases/PH02.md) | S05 | REC | P0 | L | Backlog | APP-013, APP-014, APP-028, APP-029 |
| 247 | [APP-245: Prove source references and a missing reference target on a general definition](../0-backlog/APP-245.md) | [PH02](../phases/PH02.md) | S05 | REC | P1 | S | Backlog | APP-030 |
