# P06-EXIT · Independent-server removal and branch migration rehearsal

Status: **in_progress — disposable rehearsal executed; exit pack rolled up, certification gates remain.** This file is the queue resource for `P06-EXIT` ("Rehearse removing an independent server and migrating a branch from the shared base, with per-field exceptions"); it was created by the lead on 2026-12-19 to close a dangling pointer (lane 170 audit found the queue referenced this file before it existed). The rehearsal receipt below (2026-12-19, HEAD `6778e2ba80`) proves the four owed proofs at data level in a disposable two-server harness and records one blocked leg; the lane654 rollup at the end of this file inventories that evidence at current HEAD, maps [data.md](../contracts/data.md) section 7, and classifies every remaining gate. Queue status and any evidence pointer remain lead-owned and are unchanged by this file.

## Owed proofs

1. Remove one independent server from a running pair and prove the remaining server continues authorized work with no data loss.
2. Migrate one branch database from the shared base to its own server, byte/data compared before and after.
3. Per-field exceptions recorded for every field whose value or sync behavior differs after migration.
4. Revoked/replayed work from the removed server is refused or reconciled explicitly, never silently merged.

## Entry conditions

- Disposable database harness (harness B leased PostgreSQL) rather than any shared or staging database.
- Pair-wiring precedent from `P06-RETRY` (integrated) reused for transport; this task proves exit, not pairing.

## Next action

Rehearsal executed and rolled up below. Before any status change past `in_progress`: lead decides the worker-leg follow-up (https pinned fixture vs transport Host override, composition-owned) and the durable-harness registration; sibling legs LINK/OFF/RETRY/REVOKE land green at committed HEAD; human gates (signed agreement, approvers, manifest, rollback plan) are supplied by their owners, never fabricated by a lane. Exact gate list in the rollup.

## Rehearsal receipt (2026-12-19, HEAD `6778e2ba80`, lane `.scratch/dev/ember-native/p06exit/`)

Disposable two-server rehearsal executed against reused binary `/workspace/erpx/target/debug/erpx-server` sha256 `9d2bb35fc1eff980b9a011ad79f75e8947d60e46a8f964ab926ba9cd1b976abb` (2763750768 B, verified in Foundation container; no rebuild). Topology: one lane compose project (pg + scanner + server/jobs A+B + server C for migration leg), shared loopback netns, distinct data homes and `erpx_local_p06exit_{a,b,mig}_*` DBs (12), peer config `ERPX_PAIR_PEER_CONFIG` http loopback both ways, pair seeded both sides (company-1, PMS fixtures on B). Full evidence: scratch `REPORT.md` + `logs/01..18`, `mig-compare.json`.

Verdicts per owed proof:

1. **Remove one server, survivor continues authorized work with no data loss — PASS.** Authorized sign-in/select + USD asset create on both (A1 AST-P06EXIT-A1, B1 AST-P06EXIT-B1). B server+jobs stopped; B direct POST then RemoteDisconnected. Survivor A health serving (503 degraded, schema 482, writesAllowed true); survivor write AST-P06EXIT-A2 200. A counts before removal assets=1/intents=1/receipts=0, after removal assets=2 with A1 intact — delta is exactly the survivor write.
2. **Branch DB migration shared base -> own server, compared — PASS (data level).** A quiesced, pg_dump/restore A four DBs into `mig_*` DBs (0 restore errors; dumps 200354/3538952/4398/9425 B). Every public base table (971; 59 nonzero) count + sorted-row md5 identical source vs target (`ALL_MATCH True`). Server C booted on migrated DBs, health serving, A admin credential signs in on C. Byte-for-byte dump equality not claimed; row/checksum equality proven.
3. **Per-field exceptions — PASS.** Differing fields only: C data-home installation identity (id `555f522c-...` vs A `3eadbaed-...`, fingerprint/publicKey/secretKey all new); copied `installation_pairs` initiator/peer ids+fingerprint still name A/B (C is neither party, pair bond does not transfer); copied session/sso rows and `active_work_contexts` (bytes identical, unused/stale on C); copied `runtime_health` job heartbeat; DB names/owners/URLs differ by construction. All other columns identical per checksum.
4. **Revoked/replayed work refused or reconciled — PASS.** Pair revoked on survivor A (+pair tombstone). B-originated cmd-p06exit-replay1 presented to A: saved receipt `denied INSTALLATION_PAIR_REVOKED`. Confirmed-on-B cmd-p06exit-1 presented to A: saved `denied INSTALLATION_PAIR_REVOKED` on A (explicit reconciliation; B receipt untouched). A business rows unchanged (assets 2, pms_sources 0). Stale queued intent held with sent_at null. Unknown lookup 404 creates nothing. Supporting pair leg: direct POST confirmed on B (PMS entry due 1500, pms_sources=1), duplicate returned identical receipt without re-execution.

Blocked leg (recorded, not fabricated): worker-originated send A->B. Worker stamped `sent_at` (intent-before-send proven) but B received nothing; IP-literal-Host POST reproduced bare 404 saving zero rows — http loopback peer presents IP Host that audience routing rejects, http named hosts fail peer validation, https peer needs TLS listener + pin fixture. A receipt reconciliation therefore never completed (worker also in exponential backoff); cmd-p06exit-1 was explicitly reconciled to denied on A per proof 4. Lead decision needed: https peer fixture vs transport Host override (composition-owned).

Harness note: local mode hardcodes assets company `local-co` while pair/PMS owner hardcodes `company-1`; fixture seeds both scopes (no product change). Harness stays in scratch (no `tests/integration/pair_exit`): suite-manifest has no pair owner and durable registration needs composition Cargo.toml + manifest entry (lead-owned). Teardown: supervisor terminated, `compose down -v`, all lane containers/volumes/network verified removed (logs/18-teardown.log). No cargo builds run; no edits outside this receipt + scratch.

## Exit pack rollup (lane654, 2026-12-21, HEAD `a05c9ffc524715c8aa5beb8c30303efcd9ccf311`)

EXIT-assembly lane only: criteria rollup, evidence inventory, remaining-gate classification. No sibling leg (LINK/OFF/RETRY/REVOKE) was re-run or re-claimed, no code was edited, and no status was changed. Probe `.scratch/dev/ember-native/lane654/probe654.py` (stamped read-only; PDA 69368 and gateway 68922 verified alive, never signalled) re-run after this rollup landed: the three pack defects below flipped to PASS and the only remaining FAIL is the clean-tree precondition tripped by this lane's own grant edit to this file; full inventory in lane654 `REPORT.md`.

| Criterion | Verdict | Evidence |
|---|---|---|
| 1. Remove one server; survivor continues authorized work, no data loss | PASS (disposable rehearsal) | Receipt proof 1; p06exit `logs/09`, `logs/12-snapshot-before-removal`, `logs/13-*` |
| 2. Migrate branch DB shared base -> own server, compared | PASS at data level (byte equality not claimed) | Receipt proof 2; `mig-compare.json` (971 tables, ALL_MATCH), `logs/15-migrate`, `logs/16-probe-c-health` |
| 3. Per-field exceptions for every differing field | PASS | Receipt proof 3 exception table; identity/session/heartbeat/DB-name fields only |
| 4. Revoked/replayed work refused or reconciled, never silently merged | PASS for presented work | Receipt proof 4; `logs/14-revoke-a`, `logs/14-replay*`; full no-resurrection proof is P06-REVOKE scope (sibling) |
| Worker-originated pair send (supporting leg) | BLOCKED — not counted in the four PASSes | Receipt blocked-leg paragraph; IP-Host 404 reproduced (`logs/11-pair-direct-b-iphost.log`) |

[data.md](../contracts/data.md) section 7 minimum evidence, mapped honestly: reconciled totals and retained shared evidence — present (comparison + retained scratch); replacement sign-in — present for the migrated server (fresh sign-in on C as the same user), absent for pre-cutover replacement users; two-sided separation and single-writer authority — partial (survivor-only writes after removal plus revoke fence; the removed side was stopped, not exercised alive-but-fenced); no resurrection via cache/index/restore — sibling P06-REVOKE scope, not proven here; signed agreement with per-field register, approvers and effective date — absent (synthetic seeded pair, no agreement artifact); rehearsal manifest and rollback plan — absent as records (scratch compose/scripts are the de facto fixture, never recorded as an approved manifest; no rollback plan text); open work closed or carried over item by item with both approvers — partial (awaiting intent explicitly reconciled, stale intent held unsent; stock/finance open-work enumeration not exercised).

Remaining gates for tier-2, classified:

- Lead decision (composition-owned): worker leg — assemble the https pinned-peer fixture on the LAN TLS seam landed since the rehearsal (`pinned_tls_config_with_roots` / `with_additional_roots` in `pair_command_transport.rs`, `b25b5704cc`), or rule a transport Host override. Until then no worker-originated end-to-end claim.
- Lead registration: durable `tests/integration/pair_exit` harness with composition `[[test]]` and suite-manifest entry (both absent at HEAD, probe-verified); queue evidence pointer for P06-EXIT (absent today).
- Sibling dependencies (in flight at probe stamp, owners elsewhere): LINK has no lane639 artifact yet and the rehearsal pair was DB-seeded, not handshake-produced (LINK stages 1-3 have since landed; a handshake-pair exit rerun is unproven); OFF queue row is still `planned` with lane640 empty at probe time; RETRY lane641 stamped verdicts were still pending in its REPORT; REVOKE lane642 first run was red (3 held-replay tests) in dirty WIP files. EXIT proof 4 and the cross-server claim inherit these verdicts.
- Owner-human gates (never fabricated by a lane): signed detachment agreement, both-side approvers, effective date, pre-approved manifest and rollback plan, open-work carryover approvers.
- Hardware / second-device gates (owner-dependent): detachment of a real branch server and replacement sign-in on a second physical installation over the LAN TLS listener. The container rehearsal above is the ceiling of lane evidence; nothing here claims otherwise.
- Drift: 61 commits touched exit-relevant files between the rehearsal HEAD and the rollup HEAD (LINK stages, held-Ok converge, peer-validation and inbox wiring, `fresh_until` required at registration). Tier-2 should require an exit-leg rerun at integration HEAD on a rebuilt binary, or explicitly waive it citing the committed suites (field-sharing lib and the exit fence integration test) as drift cover. The working tree at probe time carried 15 dirty files from sibling lanes (including `field_sharing` and the exit test); committed-HEAD facts above were read via `git show HEAD:`, and no clean-tree claim is made.

Risks: scratch harness bit-rot (pinned retired binary SHA, torn-down compose project — rerun cost is real); the missing queue evidence pointer can hide this receipt from tier-2; red sibling WIP can be misread as an EXIT regression. Edits by lane654: this file only (header, Next action, this rollup); scratch probe, logs and REPORT under `.scratch/dev/ember-native/lane654/`.
