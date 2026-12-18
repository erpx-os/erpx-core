# P06-EXIT · Independent-server removal and branch migration rehearsal

Status: **in_progress — no rehearsal evidence exists yet.** This file is the queue resource for `P06-EXIT` ("Rehearse removing an independent server and migrating a branch from the shared base, with per-field exceptions"); it was created by the lead on 2026-12-19 to close a dangling pointer (lane 170 audit found the queue referenced this file before it existed). Nothing below claims a rehearsal has run.

## Owed proofs

1. Remove one independent server from a running pair and prove the remaining server continues authorized work with no data loss.
2. Migrate one branch database from the shared base to its own server, byte/data compared before and after.
3. Per-field exceptions recorded for every field whose value or sync behavior differs after migration.
4. Revoked/replayed work from the removed server is refused or reconciled explicitly, never silently merged.

## Entry conditions

- Disposable database harness (harness B leased PostgreSQL) rather than any shared or staging database.
- Pair-wiring precedent from `P06-RETRY` (integrated) reused for transport; this task proves exit, not pairing.

## Next action

Dispatch a rehearsal lane once a disposable two-server fixture exists; record commands, SHAs, and before/after comparisons here before any status change.
