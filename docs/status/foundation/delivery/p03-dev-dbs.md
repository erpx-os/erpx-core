# P03-DEV · Development database discovery (sanitized summary)

Discovery evidence for operations-contract steps 1-2 (`docs/status/foundation/contracts/operations.md`, "ERPX development infrastructure migration"). Counts and purposes only: no tenant names, no credentials, no record data, no literal development database names. The private literal-name mapping is retained outside Git by the operator; this file is its sanitized summary.

- Date: 2026-12-16
- Tested checkout: `e901ca9bc7f24deee43b1141e4e6b13b8a7a9940`
- Method: enabled-entry-point trace in `scripts/local`, test-support harness naming, jobs runtime, and account/native profile key names (values not read); read-only catalog existence and size enumeration on the existing host development cluster. No table-data reads, no dumps, no database writes, no service changes.

## Counts by class

| Class | Count |
|---|---:|
| Required-with-state (allowlist-qualifying) | 0 |
| Recreatable by migrations + synthetic seed | 10 |
| Scratch-disposable (leased test databases) | 126 |
| Ambiguous | 0 |
| Total development-prefixed databases in catalog | 136 |
| Other non-template cluster databases, excluded unnamed (prefix rule) | 142 |

The 126 scratch-disposable databases split by naming pattern into 118 general native-test leases and 8 point-of-sale test leases. Lease sizes were not obtainable with the provision credential (separate lease ownership; connect denied), and classification does not depend on size. No beta-slot development databases exist in the catalog.

Provision-named databases total about 1197 MiB. By purpose: control write 793 MiB, control read 8 MiB; holding slot 1 write 149 MiB / read 23 MiB; slot 2 write 71 MiB / read 9 MiB; internal slot write 64 MiB / read 8 MiB; additional slot write 63 MiB / read 8 MiB. The control-write and slot-1-write sizes show accumulated activity beyond a fresh baseline; contents were not read under this grant.

## Workflow -> required database purposes

| Workflow | Required database purposes | Naming family |
|---|---|---|
| Host development gateway | Control pair + 4 holding slots, write and read (10) | Provision-named development |
| Native private API (host) | Control write + 4 holding slots, write and read (9; no control-read reference) | Provision-named development |
| Jobs runtime (host supervisor + native jobs) | Same 10 purposes via jobs-role manifest | Provision-named development |
| Development migrations | Same 10 purposes via migration-role manifest | Provision-named development |
| Provisioning (`--development`, development prefix) | Creates the same 10 purposes; one-slot addition helper exists for the additional slot | Provision-named development |
| Contributor container profile (destination) | Fresh provision of control pair + slots 1, internal slot (8), renamed to per-workspace native leases; additional slot absent (gap, see Risks) | Provision-named, then leased native-test pattern |
| TypeScript test harness | Disposable per-run suite databases + schema templates (8 slot patterns) | Test prefix, not development prefix; excluded |
| Rust native/POS integration tests | Newly created leased databases, dropped by owning fixture after use | Leased native-test pattern; scratch |
| Browser simulation / engineering cohort | Disposable per-run cohort databases cloned from owned templates | Browser-test prefix, not development prefix; excluded |
| Seed and fixture tools | Same purposes as gateway/jobs of the active profile | Provision-named or leased, by profile |

Account/native profile configuration keys select transports and routing only; database reachability resolves through the gateway manifest and native private-API document above. No additional literal databases were evidenced by those keys.

## Proposed allowlist (lead approval)

**Empty: 0 databases. Zero dumps.**

Qualification requires an active workflow to need existing state that migrations and synthetic seeds cannot provide. No database met that test on current evidence: every provision-named purpose has a from-empty recreation path (provision + migrate + seed), which is the contributor bootstrap's designed path, and every leased database is a disposable test fixture.

| Purpose | Why excluded | Synthetic alternative |
|---|---|---|
| Control write | Recreatable; account/identity state re-seedable | Control migration track (44 files) + local/identity seed steps; operator account via bootstrap-admin path |
| Control read | Recreatable; no native-API reference | Control-read migration track (2 files) on fresh empty database; projections rebuilt by jobs |
| Slot 1 write | Recreatable | Holding-write track (419 files) + local/commerce/staff seed steps + finance/pos contributor demos |
| Slot 1 read | Recreatable | Holding-read track (3 files); seed read path + projection rebuild |
| Slot 2 write | Recreatable | Holding-write track (419 files) + local/commerce/staff seed steps |
| Slot 2 read | Recreatable | Holding-read track (3 files); projection rebuild |
| Internal slot write | Recreatable | holding-write track (419 files) + provisioning binding insert + bootstrap-admin path |
| Internal slot read | Recreatable | Holding-read track (3 files); projection rebuild |
| Additional slot write | Recreatable, conditional | Holding-write track (419 files) + one-slot provisioning helper + normal onboarding grants + native additional-slot seed (requires pre-provisioned grants) |
| Additional slot read | Recreatable, conditional | Holding-read track (3 files); projection rebuild |
| Leased native-test databases (118) | Disposable test fixtures | Recreated per test run by owning fixtures; nothing to transfer |
| Leased POS-test databases (8) | Disposable test fixtures | Recreated per test run by owning fixtures; nothing to transfer |

Conditional note for the lead/operator (not evidenced-required): accumulated manual development records beyond the synthetic baseline cannot be inventoried under a catalog-only grant, concentrated in control write and slot-1 write by size. Discarding the source is acceptable only if the operator accepts a fresh start, or amends the allowlist with that assertion as evidence (per-database logical transfer only; read purposes last).

## Risks and lead decisions

- Fresh-start cutover loses manual records beyond synthetic seeds; retain the source untouched until the lead records acceptance or an amended allowlist (rollback readiness).
- Destination gap: the contributor bootstrap covers 8 purposes (control pair + slots 1, 2, internal) while the host active set has 10 (adds the additional slot, referenced by the native private-API document). Lead decision: provision the additional slot in the destination (helper + onboarding + native seed) or explicitly defer that workflow.
- Seed coverage is not uniform: the local seed step covers control and customer slots 1-2; the internal slot relies on provisioning binding plus bootstrap-admin; several contributor demo steps are disabled by default in the bootstrap and must be explicitly enabled if wanted.
- Recreated-empty read purposes depend on jobs/projection rebuild before read-dependent validation.
- Abandoned leased test databases accumulate on the shared cluster; any cleanup is a separate authorized step under each fixture's exact lease check, never part of migration transfer.

## Next step (lead)

Record the allowlist decision in the P03 checklist/register, retaining the source for rollback. With an empty allowlist there is no dump step; proceed to isolated destination provisioning: provision (development prefix, beta off) + migrations + seed steps (local, identity, commerce, staff, contributor finance/pos), plus the additional slot only if the lead so decides. Expected result: bootstrap-complete on fresh destination databases with the host source untouched.
