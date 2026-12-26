# P06 gaps evidence: G1–G8 implemented / proven / missing against live code

Lane: evidence only, no code changed. Queue rows are unchanged by this file:
`P06-LINK` is `in_progress`, `P06-REVOKE` and `P06-EXIT` are `in_progress`,
`P06-RETRY` is `review`, and `P06-OFF` is `planned` in [queue.json](../queue.json).

Audited at HEAD `ba215d1d107644ac6cf8fdc855ede27072797c16` on
`codex/erpx-dioxus-foundation`. The working tree was dirty at audit time with
other lanes' files; none of the files cited below for identity-access
`field_sharing`, composition `pair_field_masking` / `pair_command_transport`,
or runtime `receipt_lookup` was part of that dirty set. Requirement source:
[p06-link.md](p06-link.md) sections 3–5 (gaps G1–G8, invariants H/F/R,
handoffs). Prior audits at older HEADs: [p06-off-evidence.md](p06-off-evidence.md)
(`6777bc0f`), [p06-revoke-evidence.md](p06-revoke-evidence.md) (`6777bc0f`),
[p06-retry.md](p06-retry.md). Where this file repeats their findings it says
so; new findings at this HEAD are marked as such.

Execution environment (per grant): Docker context `colima-erpx-foundation`,
`ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, every cargo command via
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`
in `/workspace/erpx`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`,
never on host. Focused results are in section 9; no broad sweep ran.

## Verdict

G1–G8 are all implemented as code in the tree at this HEAD, which the
2026-12-17 addenda in [p06-link.md](p06-link.md) did not yet claim. None of
the eight is proven end to end as a two-installation product. The recurring
shape of the remaining gap is the same: the identity-access domain,
application, and Postgres layers are real and unit-tested, while the last
composition mile is either unwired or wired fail-closed. Specifically, the
destination owner mounted in production always denies, no production caller
creates or verifies a pair command, the envelope sealant is never
constructed, and the runtime receipt lookup has no caller at all.

| Gap | Implemented | Proven in this lane | Still missing (summary) |
| --- | --- | --- | --- |
| G1 Installation identity | Yes, skeleton keys | Unit tests exist; see §9 | Real asymmetric keypair, signing identity, launcher pair display |
| G2 Pair record + handshake | Yes, single-row state machine | Domain/application tests exist; see §9 | Two-installation handshake wire; no propose/decide route |
| G3 Per-app pair permissions | Yes | Domain tests exist; see §9 | No composition caller for grant batches |
| G4 Per-field register | Yes, pilot field ids only | Projection + masking tests exist; see §9 | Masking transform unwired in production; seal never verified on receipt; retention columns absent per row |
| G5 Lock/range/delegate + freshness | Yes, evaluators | T1/T2 tests exist; see §9 | `fresh_until` optional; pair expiry unenforced after activation; freshness helpers have no live caller |
| G6 Cross-server transport + receipts | Yes, HTTP transport + destination | Unit tests with fake owners exist; see §9 | Production owner denies all; no live send/verify caller; runtime lookup unwired |
| G7 Offline queue + Inbox | Queue yes; Inbox adapter yes | Drain tests exist; see §9 | Inbox never invoked by drain/verify paths |
| G8 Revocation tombstones | Yes, incl. restore CLI | Revocation/restore unit tests exist; see §9 | Operator-run barrier only; no live-Postgres revocation integration test |

## 1. G1 — Installation identity and trust anchor

Implemented:

- `LocalInstallationIdentity` persists `installation-identity.json` beside the
  data home with `create_new` at mode `0600`, rejecting symlinks,
  group/world-readable files, oversize files, and tampered reloads
  ([private_development_api.rs:3378](../../../../platform/composition/src/private_development_api.rs),
  `:3402-3533`). Two data homes get distinct ids and fingerprints, covered by
  `local_installation_identity_tests`
  ([private_development_api.rs:3564](../../../../platform/composition/src/private_development_api.rs)).
- `PairInstallationIdentity::from_local` projects id/fingerprint/public key
  into sender headers
  ([pair_command_transport.rs:171-207](../../../../platform/composition/src/pair_command_transport.rs)),
  and `authenticate_sender` requires a peer sender's fingerprint to equal the
  pair's bound `peer_fingerprint`
  ([pair_command_transport.rs:531-533](../../../../platform/composition/src/pair_command_transport.rs)).

Missing:

- The keys are a derived-public skeleton, still unchanged from the G1+G2
  addendum: `public = SHA256(secret)`, `fingerprint = SHA256(public)`, with
  the secret stored as hex JSON
  ([private_development_api.rs:3402-3413](../../../../platform/composition/src/private_development_api.rs)).
  There is no signing capability bound to the installation identity.
  Ed25519 signing exists elsewhere (`platform/catalog` seal, detach-auth
  tests), and the envelope seal in G4 uses `RingSeal::from_seed`, but no
  production code derives either from `LocalInstallationIdentity`.
- No launcher display of the installation fingerprint for a pairing ceremony
  was found; launcher fingerprint code is the catalogue trust anchor, not
  pair identity ([catalog.rs:359](../../../../apps/launcher/src/catalog.rs)).
- The pair TLS pin (`PairPeerDestination.tls_fingerprint`) is separate env
  configuration, not the P04-LOCAL certificate-fingerprint ceremony G1 was
  meant to reuse.

## 2. G2 — Pair record and two-sided handshake

Implemented:

- Migration `1107_installation_pairs.sql` binds one verified company for both
  sides by CHECK, distinct installations, distinct approvers, a partial
  unique open-pair index, and a guard trigger making identity columns
  immutable, terminal states irreversible, and deletes refused
  ([1107_installation_pairs.sql:25-67](../../../../migrations/postgres/holding-write/1107_installation_pairs.sql)).
- Domain `propose_pair` refuses cross-company bonds and fingerprint mismatch
  ([field_sharing.rs:405-427](../../../../modules/identity-access/server/src/domain/field_sharing.rs));
  `activate` requires a distinct approver (person and user), matching
  fingerprint and grant revision, expected version, and an unexpired proposal
  ([field_sharing.rs:306-339](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
  Terminal `revoked`/`detached` refuse every transition
  ([field_sharing.rs:369-402](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
- Application propose/decide/suspend/resume/revoke functions operate over the
  repository port
  ([application/field_sharing.rs:128-188](../../../../modules/identity-access/server/src/application/field_sharing.rs)),
  with the Postgres adapter persisting pairs under a version guard.

Missing:

- There is no handshake wire ceremony. No propose/decide HTTP route exists;
  the only pair routes mounted are commands and detach
  ([pair_command_transport.rs:2535-2546](../../../../platform/composition/src/pair_command_transport.rs),
  [private_development_api.rs:18485-18500](../../../../platform/composition/src/private_development_api.rs)).
  Both sides therefore never independently record the same `grant_revision`
  over a transport, and H3 revision agreement is a single-row check, not a
  two-installation agreement.
- `confirmed_fingerprint` equality in `propose_pair` is a caller assertion
  over two supplied strings
  ([field_sharing.rs:425-427](../../../../modules/identity-access/server/src/domain/field_sharing.rs)),
  not proof the peer holds a key. The pair row stores only
  `peer_fingerprint`; an initiator sender's fingerprint is not checked
  against any bound value in `authenticate_sender` beyond hex shape and,
  when a public key header is present, `SHA256(public_key) == fingerprint`
  ([pair_command_transport.rs:511-548](../../../../platform/composition/src/pair_command_transport.rs)).

## 3. G3 — Per-app pair permissions

Implemented:

- `PairAppGrant` carries directions `send | receive_report | transact`,
  permission ids, grant revision, state, and version
  ([field_sharing.rs:1823-1901](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
  `validate_permission_refs` admits only `Live` catalogue definitions
  ([field_sharing.rs:1950-1964](../../../../modules/identity-access/server/src/domain/field_sharing.rs));
  `apply_app_grant_batch` enforces expected revision, per-grant expected
  version, and idempotency digest
  ([field_sharing.rs:2000-2063](../../../../modules/identity-access/server/src/domain/field_sharing.rs),
  `:2094` onward). `admits` fails closed on missing, revoked, ambiguous, or
  wrong-direction grants ([field_sharing.rs:2065-2092](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
- Migration `1109` persists grants and batch receipts
  ([1109_installation_pair_app_grants.sql](../../../../migrations/postgres/holding-write/1109_installation_pair_app_grants.sql)).
  The destination gate and the queue revalidation both call
  `admits(..., Transact)`
  ([pair_command_transport.rs:573-574](../../../../platform/composition/src/pair_command_transport.rs)).

Missing:

- No composition or HTTP caller for `apply_pair_app_grant_batch` was found
  outside identity-access tests; grant batches reach the store only through
  repository-level calls in tests today.
- `admits` checks direction only. Stored `permission_ids` are validated as
  Live at batch time but are not rechecked against the acting user at
  traffic time.

## 4. G4 — Per-field sharing register (and composition pair masking)

Implemented:

- The register row carries sharing disposition, purpose, approver, effective
  date, grant revision, and version
  ([field_sharing.rs:127-171](../../../../modules/identity-access/server/src/domain/field_sharing.rs),
  migration `1107`), extended by `field_class` and nullable `fresh_until`
  (migration `1109`) and by disposition columns (migration `1112`, see G5).
  `save_field_sharing_policies` writes rows under a version guard
  ([field_sharing_postgres.rs:515](../../../../modules/identity-access/server/src/adapters/field_sharing_postgres.rs)).
- The identity-access send filter is `project_publication`: default-deny,
  same-company enforced, core/private and not-shareable entries dropped,
  wrong-purpose and not-yet-effective entries dropped
  ([field_sharing.rs:1459-1523](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
- Composition masking now exists as a library:
  `mask_fields` / `mask_envelope` / `mask_intent` replace shareable-masked
  values with `MASKED_VALUE = 0` and recompute the payload hash
  ([pair_field_masking.rs:13-90](../../../../platform/composition/src/pair_field_masking.rs));
  `seal_envelope` signs the masked wire with `RingSeal` under domain
  `erpx-pair-envelope-v1`
  ([pair_field_masking.rs:106-155](../../../../platform/composition/src/pair_field_masking.rs)).
  Its unit tests assert raw values appear in no wire, queue row, log format,
  or error text ([pair_field_masking.rs:363-664](../../../../platform/composition/src/pair_field_masking.rs)).
- Owner field-id publication exists for exactly one pilot:
  `lead_field_publication()` declares `lead.contact_name`,
  `lead.contact_detail` (Normal) and `lead.brief` (Private)
  ([field_publication.rs:17-23](../../../../modules/crm/server/src/public/field_publication.rs)).
  The addendum in [p06-link.md](p06-link.md) already records that owner
  sign-off for these ids is still owed.

Missing — this is the largest new finding at this HEAD:

- `project_publication` flags masked fields but does not transform values:
  it clones the raw value and sets `masked: true`
  ([field_sharing.rs:1516-1520](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
  The identity-access send path therefore stores and hashes raw masked
  values in the intent `fields` JSON (migration `1113`) unless the
  composition sealant intervenes.
- The sealant is never constructed in production wiring.
  `PairEnvelopeSealant` and `with_seal` have no caller outside their own
  definitions ([pair_command_transport.rs:2312-2353](../../../../platform/composition/src/pair_command_transport.rs));
  `PairCommandBackend::transport()` and the replay batch both build
  `HttpPairCommandTransport` without `with_seal`
  ([pair_command_transport.rs:1578-1580](../../../../platform/composition/src/pair_command_transport.rs),
  `:1782-1796`). Without a sealant, `send` rejects any field with
  `masked && value != 0`
  ([pair_command_transport.rs:2396-2404](../../../../platform/composition/src/pair_command_transport.rs)),
  so in live wiring a shareable-masked field cannot cross at all — it is
  denied, not delivered masked. `mask_intent` likewise has no caller
  outside masking tests, so masked values are not scrubbed before queue
  storage by any production path.
- The destination never verifies the seal. `verify_sealed_envelope` and
  `verify_masked_envelope` have no production caller (tests only), and
  `envelope_from_wire` ignores `wire.seal` entirely
  ([pair_command_transport.rs:433-461](../../../../platform/composition/src/pair_command_transport.rs)).
  `execute_pair_command` checks only `masked && value != 0`
  ([pair_command_transport.rs:2498-2502](../../../../platform/composition/src/pair_command_transport.rs)).
  Field tampering is still caught downstream by the gate's payload-hash
  recomputation, but the signature itself buys nothing on receipt today.
- The register row has no central-copy retention rule and no on-detachment
  disposition column as [data.md](../contracts/data.md) section 2 requires.
  Retention is decided later on the revocation tombstone (migration `1116`,
  G8) and detachment disposition on detach work items (G8), not per field
  at registration time.
- No other app owner publishes field ids. The POS/PMS pilot hardcodes its
  key (`pos` / `room_charge.amount`) inside the PMS owner
  ([pair_pms_owner.rs:186-203](../../../../platform/composition/src/pair_pms_owner.rs)),
  and integration tests seed register rows directly.
- The Postgres registry loader is initiator-bound only (source is always
  the initiator installation) with synthetic freshness (`version: 1`,
  `fresh_until: i64::MAX` capped by the smallest row `fresh_until`; rows
  with `fresh_until: None` are skipped)
  ([field_sharing_postgres.rs:450-486](../../../../modules/identity-access/server/src/adapters/field_sharing_postgres.rs),
  `:1312-1340`). Reverse-direction projection equality at a destination
  therefore denies, as the handoff already recorded.

## 5. G5 — Lock/range/delegate disposition with freshness

Implemented:

- `FieldDisposition::{Locked, Ranged, Delegated}` with inclusive `contains`
  ([field_sharing.rs:179-203](../../../../modules/identity-access/server/src/domain/field_sharing.rs));
  `FieldAccess { disposition, can_read, can_write, can_export }` with
  independent flags ([field_sharing.rs:205-233](../../../../modules/identity-access/server/src/domain/field_sharing.rs)),
  persisted by migration `1112` with a CHECK constraint (locked ⇒ no range;
  ranged/delegated ⇒ both bounds, `min <= max`).
- `field_access_gate` enforces active pair, same company, revision equality,
  effective date, and exclusive `fresh_until` expiry before disposition
  checks ([field_sharing.rs:535-559](../../../../modules/identity-access/server/src/domain/field_sharing.rs));
  `admit_field_write` then applies `can_write`, locked, and range in that
  order with no provisional-approval branch
  ([field_sharing.rs:561-579](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
  `decide_field_sharing` applies the same freshness rule to sharing
  decisions ([field_sharing.rs:497-499](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
- The [access.md](../contracts/access.md) T1/T2 time cases exist as committed
  tests in the `field_sharing` suite (see §9).

Missing (all already recorded in [p06-off-evidence.md](p06-off-evidence.md)
section 1 and re-verified at this HEAD):

- `fresh_until` is `Option<i64>` on the policy
  ([field_sharing.rs:140-141](../../../../modules/identity-access/server/src/domain/field_sharing.rs)),
  nullable in migration `1109`, and validated only as `> 0` when present.
  `None` never expires in `decide_field_sharing` and `field_access_gate`.
- Pair `expires_at` bounds only activation (`now >= expiry` in `activate`,
  [field_sharing.rs:316-318](../../../../modules/identity-access/server/src/domain/field_sharing.rs));
  `require_active` checks state only
  ([field_sharing.rs:296-304](../../../../modules/identity-access/server/src/domain/field_sharing.rs)),
  so an active pair past `expires_at` still passes every evaluator.
- `assess_freshness` (snapshot accept/duplicate/conflict/regressed/stale) and
  `admit_field_write_most_recent_fresh` (most-recent-fresh delegated range
  selection) have no production caller; only unit tests call them
  ([field_sharing.rs:652-716](../../../../modules/identity-access/server/src/domain/field_sharing.rs),
  `:1288` onward). Live freshness is the inline registry/policy checks
  above, so no successor policy is ever fetched or refreshed on reconnect.
- There is no per-user offline grant entity. The gate signature takes pair,
  policy, revision, and time only
  ([field_sharing.rs:535-540](../../../../modules/identity-access/server/src/domain/field_sharing.rs));
  [access.md:11](../contracts/access.md)'s approved-unexpired-full-grant-per-user
  condition remains unimplemented as stated.

## 6. G6 — Cross-server command transport with receipt verification

Implemented:

- Domain command model with the six statuses (`not_yet_sent`,
  `awaiting_outcome`, `denied`, `partial`, `confirmed`, `conflicted`),
  receipt outcomes, and payload hashing
  ([field_sharing.rs:2263-2512](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
  `prepare_and_send_pair_command` stores the intent and stamps `sent_at`
  before calling transport, and reconciles same-id/different-payload as
  conflicted without sending
  ([application/field_sharing.rs:971-1062](../../../../modules/identity-access/server/src/application/field_sharing.rs)).
- `verify_pair_command` is lookup-only: it never creates a command, returns
  the stored receipt, stores a fetched peer receipt after identity checks,
  and otherwise reports `status_without_receipt`; a tombstoned intent is
  denied after the fetch, with no resend
  ([application/field_sharing.rs:1102-1160](../../../../modules/identity-access/server/src/application/field_sharing.rs)).
- Composition HTTP transport: `HttpPairCommandTransport::send` posts the
  envelope and `lookup_receipt` GETs by command id
  ([pair_command_transport.rs:2364-2470](../../../../platform/composition/src/pair_command_transport.rs)).
  Peer destinations require HTTPS with a pinned fingerprint or loopback
  HTTP; non-loopback HTTP and unpinned HTTPS fail closed
  ([pair_command_transport.rs:230-302](../../../../platform/composition/src/pair_command_transport.rs),
  `:2174-2227`).
- Destination `execute_pair_command_destination` authenticates the sender,
  returns an existing receipt on replay, writes a `Conflicted` receipt for
  same-id/different-payload when no receipt exists yet, persists the intent,
  runs the full gate, calls the owner, and persists the receipt first-wins
  ([pair_command_transport.rs:625-712](../../../../platform/composition/src/pair_command_transport.rs)).
  `lookup_pair_command_destination` authenticates and filters by pair; it
  creates nothing
  ([pair_command_transport.rs:714-731](../../../../platform/composition/src/pair_command_transport.rs)).
  Both routes are mounted in production wiring
  ([private_development_api.rs:18485-18487](../../../../platform/composition/src/private_development_api.rs)).
- A real pilot owner exists: `PmsPairCommandOwner` accepts only
  `charge_to_room` with one unmasked positive `room_charge.amount` field,
  derives PMS command key `pair-charge:<sha256(command_id)>`, posts under
  `SERIALIZABLE` with `source_key = command_id` deduplication
  ([pair_pms_owner.rs:56-184](../../../../platform/composition/src/pair_pms_owner.rs)).

Missing:

- The production destination owner is `DeniedPairCommandOwner`, always
  returning `Denied` / `PAIR_DESTINATION_OWNER_NOT_CONFIGURED`
  ([pair_command_transport.rs:498-509](../../../../platform/composition/src/pair_command_transport.rs),
  mounted at
  [private_development_api.rs:18471-18483](../../../../platform/composition/src/private_development_api.rs)).
  `PmsPairCommandOwner` is constructed only by its Postgres integration
  test (`rust-pms-pair-room-charge-postgres.test.rs`), so no live pair
  command can reach `Confirmed` through composition today. POS
  `sale_charge_to_room` still runs through the in-installation hospitality
  port and never calls the pair transport
  ([commands.rs:5199-5214](../../../../modules/pos/server/src/application/commands.rs)).
- There is no production initial-send or verify caller.
  `prepare_and_send_pair_command` and `verify_pair_command` appear in
  composition only in tests, and `PairCommandBackend::transport()` has no
  caller at all. Live composition can receive commands and replay
  pre-stored intents, but nothing in production creates an intent or asks
  for verification on demand.
- Sender-side `lookup_receipt` consults the in-memory `known` map and
  returns `Ok(None)` without contacting the peer for unknown ids
  ([pair_command_transport.rs:2426-2437](../../../../platform/composition/src/pair_command_transport.rs)).
  The replay batch seeds that map from the loaded intent, so the restart
  path does ask the peer
  ([pair_command_transport.rs:1793-1796](../../../../platform/composition/src/pair_command_transport.rs));
  a bare transport used through `verify_pair_command` would report
  `AwaitingOutcome` without a peer query.
- Destination replay returns an existing receipt without comparing payload
  hash ([pair_command_transport.rs:646-651](../../../../platform/composition/src/pair_command_transport.rs));
  conflict detection relies on the sender-side `receipt_matches` check.
- Runtime receipt lookup is a separate, unwired store (new finding,
  section 8).

## 7. G7 — Offline queue and unknown-outcome Inbox

Implemented:

- Durable intents and receipts in migration `1113`; queued means intent
  exists and no receipt row exists, loaded `FOR UPDATE OF c SKIP LOCKED` in
  `prepared_at` order
  ([field_sharing_postgres.rs:1541-1560](../../../../modules/identity-access/server/src/adapters/field_sharing_postgres.rs)).
- Drain (`reconcile_queued_pair_commands` / `drain_pair_command_queue`)
  returns a local receipt without resending, else looks the receipt up at
  the peer by the same command id before any resend, else fully
  revalidates the stored intent under current pair, revision, app grants,
  projection, payload hash, per-field decisions, tombstones, and write
  admission, and only then sends once
  ([application/field_sharing.rs:1216-1491](../../../../modules/identity-access/server/src/application/field_sharing.rs)).
  Failures are held outcomes with `resent: false`.
- Production reconnect is the poll worker `PairReplayWorkerHandle`, started
  only when peer destinations are configured from the environment
  ([private_development_api.rs:6202-6299](../../../../platform/composition/src/private_development_api.rs),
  `:7588`, `:18484`).
- The collaboration outcome-inbox adapter now exists:
  `open_case` inserts `ON CONFLICT (command_id) DO NOTHING` (exactly one
  case per command id), with tenant-scoped read/list and receipt recording
  ([pair_outcome_inbox.rs:35-42](../../../../modules/collaboration/server/src/adapters/pair_outcome_inbox.rs),
  `:240-362`), exported from collaboration's public surface and covered by
  `rust-pair-outcome-inbox-postgres.test.rs`.

Missing:

- The inbox adapter is never invoked by the live paths. No caller of
  `pair_outcome_inbox::` exists in composition or identity-access outside
  its own integration test, so `AwaitingOutcome` still terminates as stored
  status plus poll reports; G7's "exactly one Inbox case per unknown
  command ID" is implemented as a component but not wired
  ([p06-link.md](p06-link.md) G7).
- No automatic grant or policy refresh happens on reconnect (G5):
  `assess_freshness` has no live caller, and the poll only drains or holds
  stored work.
- The workflow `branch_offline` duplicate implementation (domain,
  simulation, and Postgres adapters emitting the same `FIELD_SHARING_*`
  codes) is still present at this HEAD
  ([branch_offline.rs](../../../../modules/workflow/server/src/domain/branch_offline.rs)).
  [p06-off-evidence.md](p06-off-evidence.md) section 5 already flagged that
  the lead must designate one authoritative offline owner; nothing in the
  tree records that decision yet.

## 8. Runtime receipt lookup (cross-cutting G6 evidence)

New at this HEAD (commit `9613e33251`): `platform/runtime` gained a generic
receipt lookup over the shared `command_receipts` table.

Implemented:

- `PgReceipts` / `Lookup` trait with read-only SQL by command id
  (`SELECT ... FROM command_receipts WHERE command_id=$1`, no writes)
  ([receipt_lookup.rs:6-98](../../../../platform/runtime/server/src/adapters/receipt_lookup.rs)),
  exported through `public::receipt_lookup`
  ([public/receipt_lookup.rs:1-3](../../../../platform/runtime/server/src/public/receipt_lookup.rs)).
- Pure `status()` derives the owning company from
  `authority_json`/`result_json`, denies forged-company and mismatched-id
  rows with `RECEIPT_COMPANY_FORBIDDEN`, rejects an empty company, and maps
  absence to `NotFound` without creating anything
  ([receipt_lookup.rs:45-59](../../../../platform/runtime/server/src/adapters/receipt_lookup.rs)).
  Five unit tests cover found/not-found/forged/mismatched/read-only-SQL
  ([receipt_lookup.rs:118-165](../../../../platform/runtime/server/src/adapters/receipt_lookup.rs)).

Missing:

- Zero production callers. `PgReceipts`, `RECEIPT_LOOKUP_SQL`, and `status`
  are referenced only by the public re-export and their own tests; no
  composition, pair-transport, or owner code calls them.
- It reads the generic single-database `command_receipts` store, not the
  pair store `installation_pair_command_receipts` (migration `1113`), and
  the pair lookup path (`lookup_pair_command_destination`,
  `HttpPairCommandTransport::lookup_receipt`) does not use it. A receipt
  whose company cannot be derived from its JSON (empty string) is denied
  rather than returned, which is fail-closed but means coverage depends on
  writers populating `companyId` in authority/result JSON.

## 9. G8 — Revocation and anti-resurrection tombstones

Implemented (re-verified at this HEAD; full audit in
[p06-revoke-evidence.md](p06-revoke-evidence.md)):

- Tombstone scopes `pair | app | field` with strict-successor replay rule
  (higher version and strictly later `effective_at`; equality stays revoked)
  ([field_sharing.rs:719-936](../../../../modules/identity-access/server/src/domain/field_sharing.rs)).
  Migration `1116` makes rows immutable by primary key plus an
  `UPDATE OR DELETE` guard trigger
  ([1116_installation_pair_field_revocations.sql](../../../../migrations/postgres/holding-write/1116_installation_pair_field_revocations.sql)).
  The Postgres adapter binds recording to stored terminal/policy evidence
  and refuses overwrites
  ([revocations.rs:240-443](../../../../modules/identity-access/server/src/adapters/field_sharing_postgres/revocations.rs)).
- Every traffic path loads tombstones first and fails closed when the
  register is unavailable: the three repository traits' default
  `load_revocation_tombstones` returns `FIELD_REVOCATION_UNSUPPORTED`
  ([application/field_sharing.rs:42-50](../../../../modules/identity-access/server/src/application/field_sharing.rs)),
  and the Postgres adapter overrides all three. Checks sit in the read
  decision, send path, queued revalidation, receipt verify/drain, and the
  destination gate.
- Restore barrier: `pending_tombstones_since` (strict `revoked_at >
  backup_at`), fail-closed scope/high-water/terminal checks, idempotent
  reapply, and an authoritative snapshot read from a separate database in a
  rolled-back `REPEATABLE READ` transaction
  ([application/field_sharing.rs:464-661](../../../../modules/identity-access/server/src/application/field_sharing.rs)).
  The operator CLI is wired in composition `main.rs`
  ([main.rs:19-45](../../../../platform/composition/src/main.rs),
  [restore_revocations.rs:435](../../../../platform/composition/src/restore_revocations.rs)).
- Detach machinery that G8 depends on is also live: successor proofs
  (migration `1115`), detach clearance in domain/application, and detach
  preflight/clearance routes mounted beside the command router
  ([private_development_api.rs:18488-18500](../../../../platform/composition/src/private_development_api.rs)).

Missing / conditions (unchanged from
[p06-revoke-evidence.md](p06-revoke-evidence.md)):

- The barrier is an operator CLI run per pair; no automatic startup gate
  was found, so a restored database must run `restore-revocations` before
  it serves traffic.
- `backup_at` is operator-supplied with strict-`>` semantics; supplying a
  later time than the true capture point would skip a revocation.
- No live-Postgres integration test covers revocation/restore: grep for
  `revoc|tombstone|restore` across the four
  `rust-field-sharing-*-postgres.test.rs` files is still empty at this
  HEAD. Postgres record/snapshot/barrier paths are proven by unit tests
  plus code reading only.
- In the peer-lookup branches, a fetched receipt is persisted before the
  revocation verdict returns `FIELD_SHARING_REVOKED` / held (no resend)
  ([application/field_sharing.rs:1141-1146](../../../../modules/identity-access/server/src/application/field_sharing.rs)).
- Central-copy removal is only a retention flag on the tombstone; no
  deletion/anonymization execution path was found in the inspected code.

## 10. Focused checks run in this lane

- `cargo test -p erpx-platform-runtime-server --lib receipt_lookup` —
  **5 passed, 0 failed** (214 filtered out). Covers found, not-found-never-creates,
  forged-company denied, mismatched-id/empty-company denied, and read-only SQL.
- `cargo test -p erpx-identity-access-server --lib field_sharing` —
  **did not finish in this lane**: still running (queued behind the
  container Cargo lock) when the exec wait limit stopped it, with no output
  captured. The suite's last recorded result stands from
  [p06-revoke-evidence.md](p06-revoke-evidence.md) at `6777bc0f`
  (177 passed) and [p06-off-evidence.md](p06-off-evidence.md) (177 passed);
  it was not re-proven here.
- `cargo test -p erpx-platform-composition --lib pair_field_masking` —
  **did not finish in this lane**: same wait-limit stop with no output
  captured. The masking tests exist in
  [pair_field_masking.rs:363-664](../../../../platform/composition/src/pair_field_masking.rs)
  but were not executed here; [p06-off-evidence.md](p06-off-evidence.md)
  also recorded the composition lib-test target failing to compile at
  `6777bc0f` for unrelated reasons, so composition-level claims in this
  file rest on code reading.

Deferred, per foundation policy: no broad workspace, database, E2E, or CI
sweep ran for this evidence lane. The Postgres integration suites cited
above (`rust-field-sharing-*-postgres`, `rust-pms-pair-room-charge-postgres`,
`rust-pair-outcome-inbox-postgres`) were verified by code reading and unit
tests only, not re-run against a live database in this lane. Prior database
proofs stand as recorded in [p06-link.md](p06-link.md) addenda 2–3,
[p06-revoke-evidence.md](p06-revoke-evidence.md), and [p06-retry.md](p06-retry.md).

## 11. Next executable step for the lead

Wire the last composition mile in dependency order, smallest first:

1. Construct `PairEnvelopeSealant` in production (registries from
   `load_publication_registry`, key from the installation identity once G1
   has a real signer) and pass it through `PairCommandBackend::transport()`
   and the replay batch; scrub masked values with `mask_intent` before
   intent storage, and verify seals (or drop the seal claim) on receipt.
2. Replace `DeniedPairCommandOwner` with a scoped owner registry keyed by
   pair/package, starting with the existing `PmsPairCommandOwner`, and add
   the missing production caller that creates intents
   (`prepare_and_send_pair_command`) and verifies on demand
   (`verify_pair_command`); until then G6 cannot reach `Confirmed` live.
3. Invoke the collaboration outcome inbox from `status_without_receipt`
   outcomes so each unknown command id opens exactly one case.
4. Decide the authoritative offline owner (identity-access per G7 vs
   workflow `branch_offline`), require `fresh_until` on offline-capable
   rows, and enforce pair `expires_at` in `require_active`.
5. Either wire runtime `receipt_lookup` into a real caller over
   `command_receipts` or record it as a standalone utility; it is not part
   of the pair receipt path today.
6. Add the missing live-Postgres revocation/restore integration cases and
   run the four field-sharing Postgres suites plus the PMS pair and inbox
   suites in the database lane.

Changed paths: this evidence file only. No code edits, no Git writes, no
queue edits.
