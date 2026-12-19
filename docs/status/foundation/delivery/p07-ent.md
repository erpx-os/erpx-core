# P07-ENT · Central command authorization matrix over the real authorizer

Verification of `authorize_effective_work_tagged`
(`modules/identity-access/server/src/application/effective_authority.rs:208`)
by app (destination), module, permission, and scope, with a Core-isolation
assertion. Tests only: no production change was made, because no test proved
an authorization gap inside the authorizer's own contract. Checkout HEAD at
run time: `e002743ecc`.

## Matrix results

All rows are unit tests in
`modules/identity-access/server/src/application/effective_authority.rs`,
following the sealed-context construction pattern of
`modules/identity-access/server/src/adapters/authorized_work.rs:1517-1587`
(selection, role facts, request, access) against a small in-test
`PermissionCatalog` and `WorkModuleCatalog`.

| Dimension | Case | Verdict | Evidence |
| --- | --- | --- | --- |
| App / destination | Non-beta destination is never checked | Admitted for any destination string | `destination_unchecked_outside_beta` :946; destination gate exists only under beta at :234-240 |
| App / destination | Beta + non-beta destination | Denied `BETA_CAPABILITY_UNAVAILABLE` | `beta_empties_modules_and_blocks_non_beta_destination` :894; gate :234-240 |
| Module | Requested module not in effective modules, permission held | Denied `MODULE_UNAVAILABLE` | `module_not_granted_denied_despite_held_permission` :747; gate :241-251 |
| Module | `module: None` | Module gate skipped entirely | Beta module-free leg :894; gate is `is_some_and` at :241-245 |
| Module | `custom_` role derives modules from `module.*` permissions | Admitted only with the `module.*` grant | `custom_role_modules_derive_from_module_permissions` :1032; derivation `domain/work_admission.rs:46-50` |
| Permission | Held, Live in catalogue, module granted | Admitted (happy path) | `happy_path_holding_scope_admits_granted_module_and_permission` :734 |
| Permission | In catalogue, not held by role | Denied `PERMISSION_REQUIRED` (tagged `PermissionRequired`) | `permission_not_held_denied_as_permission_required` :758; check :266-273 |
| Permission | Held by role, absent from catalogue | Denied `PERMISSION_REQUIRED` | `permission_absent_from_catalogue_denied_despite_role_grant` :775; catalogue filter :260-265 |
| Permission | Held, catalogue entry `Preview` | Denied `PERMISSION_REQUIRED` | `preview_permission_denied_despite_role_grant` :793; Live gate `domain/permission_catalog.rs:94` |
| Permission | `AnyOf` with one held / none held | Admitted / denied `PERMISSION_REQUIRED` | `any_of_denied_when_none_held_and_admitted_when_one_held` :811 |
| Scope | `permitted_scopes` matches workspace kind (holding, branch, department) | Admitted | `permission_scope_matches_workspace_kind` :835 (6 legs); scope derived from workspace ids :252-258, matched at `domain/permission_catalog.rs:95-97` |
| Scope | `permitted_scopes` excludes workspace kind | Denied `PERMISSION_REQUIRED` | Same test :835; filter :260-265 |
| Scope | Assignment branch/department node mismatch | Denied before sealing, not rechecked in the authorizer | Gate `assignment_applies` at `application/work_context.rs:97`, selection built at :130; `domain/work_context.rs:156-172` |
| Role revision | Stale revision or role-id mismatch vs selection | Denied `ROLE_UNAVAILABLE` | `stale_role_revision_and_role_mismatch_denied` :868; check :216-220 |
| Beta | Beta empties effective modules | Any module request denied `MODULE_UNAVAILABLE`; module-free permission request admitted with empty modules | `beta_empties_modules_and_blocks_non_beta_destination` :894; emptying at `domain/work_admission.rs:44-45` |

Two independence facts the matrix makes explicit:

- Module gate and permission gate are independent. The authorizer never
  cross-checks `PermissionMetadata.module` against the requested module
  (`module_and_permission_gates_do_not_cross_check_catalogue_module` :1062;
  gates at :241-251 and :260-273 are separate). Pairing a permission with
  its module is owned by the trusted router that builds
  `WorkAuthorizationRequest` (`domain/effective_authority.rs:39-45`: the
  destination is "the router's matched owner route; not a forwarded browser
  header"). No production change: the authorizer input is not attacker
  controlled.
- Assignment scope-node (`scope_kind`/`scope_node_id` vs workspace branch
  or department) is enforced once, when the sealed `CurrentWorkSelection`
  is constructed (`application/work_context.rs:97`, :130-139), and is not
  rechecked inside `authorize_effective_work_tagged`. Within the crate the
  only production constructor is that sealing function; the other literal
  construction is test-only (`adapters/selected_command_authority.rs:319`
  under `#[cfg(test)]` at :284). Permission scope (`permitted_scopes`) is
  the scope dimension the authorizer itself enforces, and it is denied on
  mismatch (:252-265).

## Core isolation (I8)

Literal definition, `docs/status/foundation/delivery/p07-menu.md:355-362`:

> **I8 Protected Core.** Generating, publishing, disabling, and
> uninstalling a supplementary menu leaves the Core manifest, the Core
> command catalogue, Core screens, and Core tables byte-identical, and
> writes extension rows only to the separate collection.

The same boundary in contract form: supplementary menus "never replace main
screens or change core system commands"
(`docs/status/foundation/contracts/extensions.md:7`) and "may touch only
separately stored data and approved fields; never access core tables or
commands directly" (`extensions.md:73`).

Verdict, capped: the literal I8 lifecycle test is **unproven and not
executable today**, because the supplementary-menu runtime does not exist
(P07-MENU gaps G1-G12, `p07-menu.md` section 2; `extensions.md:71`:
"Runtime, menu builder ... are not yet built"). No manifest/catalogue hash
or Core-table count can be taken across a lifecycle that has no runtime.

Closest literal invariant asserted at the authorizer today
(`extension_grant_cannot_satisfy_core_permission` :993): an
extension-granted module and permission (`extension.custom.read` in role
permissions, `extension` in assigned modules) admit only the extension
permission on the extension module, and can never satisfy a Core
`Exact("inventory.read")` requirement — denied `MODULE_UNAVAILABLE` with
the Core module requested and `PERMISSION_REQUIRED` with no module
requested. The authorizer has no path from an extension grant to a Core
permission: admission requires the exact permission to survive the
catalogue filter (:260-265) and the module to survive effective-module
derivation (`domain/work_admission.rs:37-70`).

## Edition / field verdict

**No edition runtime exists; the Enterprise/Community boundary is
unproven at runtime.** The boundary is repo- and document-level today:
Enterprise extensions live in a private repo and are not pulled into public
CI by installing a product (`docs/status/foundation/contracts/app.md:89`);
`erpx-enterprise/` "calls only the public Community API and must not create
a reverse dependency" (`docs/status/foundation/delivery/community.md:17`).
Case-insensitive search for `enterprise`/`edition` over the authorizer
files (`application/effective_authority.rs`, `domain/work_admission.rs`,
`domain/permission_catalog.rs`, `domain/effective_authority.rs`) returns no
hits: nothing in `authorize_effective_work_tagged` branches on edition,
and `PermissionMetadata` carries module, namespace (`Customer|Platform`),
scopes, and `Live|Preview` availability only
(`domain/permission_catalog.rs:18-31`). Installation, enabling, menu
visibility, and user permission are four separate states in contract
(`app.md:59`), and installer/use permission plus company match are required
before opening (`app.md:42-43`); none of that is an edition check in the
authorizer. Treat any edition-gated authorization claim as unproven until
a runtime gate and its tests exist.

## SelectedAssignment caveat

`WorkPermissionRequirement::SelectedAssignment` is satisfied by any
permission set, including the empty set
(`domain/effective_authority.rs:18-26`, auto-satisfy at :20). The variant's
own contract delegates the real check: "A resource dispatcher using this
variant must authorize the selected resource in its owner unit"
(`domain/effective_authority.rs:13-15`).

Observed behavior, asserted at :957
(`selected_assignment_auto_satisfies_but_module_gate_still_applies`): with
no role permissions at all, the authorizer seals a context with empty
`permissions` when the requirement is `SelectedAssignment` and the module
gate passes (or no module is requested); the module gate still denies an
ungranted module. Callers follow the delegation pattern: composition
dispatchers pass `SelectedAssignment` with `module: None` and enforce
resource visibility inside the owner unit (for example
`platform/composition/src/leave_r3.rs:602-610`, `files.rs:1637-1645`).

Assessment: no widening beyond contract proven, and no production change
made. Inside this authorizer the variant is a deliberate delegation, not a
grant: the sealed context still carries only catalogue-filtered
permissions, and record-level policy remains with the owner unit
(`domain/effective_authority.rs:158-159`). The residual risk is
caller-side — a future dispatcher that uses `SelectedAssignment` without
its owner-unit check would admit any selected assignment. That risk is a
review obligation on new callers, recorded here; it is not a defect in
`authorize_effective_work_tagged` under its stated contract.

## Checks

Run in the Foundation container after syncing the edited file into the
dest named-volume copy.

```text
$ cargo test --locked -p erpx-identity-access-server effective_authority
running 20 tests
test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 685 filtered out
```

The same filter also selects one Postgres integration test
(`effective_authority_requires_all_owner_fences_in_same_unit`), which
fails in this environment before any assertion with
`ERPX_TEST_ADMIN_URL required for isolated native Postgres tests:
NotPresent`. That is a pre-existing environment precondition, unrelated to
this change.

```text
$ cargo test --locked -p erpx-identity-access-server --lib effective_authority
test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 685 filtered out

$ cargo test --locked -p erpx-identity-access-server --lib
test result: FAILED. 697 passed; 1 failed; 7 ignored
failures:
    adapters::account_profile_postgres::postgres_tests::reads_profile_and_missing_preference_defaults
```

The single lib failure is the same missing `ERPX_TEST_ADMIN_URL`
precondition (`tests/support/rust-postgres.rs:14`), reproduced in
isolation; it is not caused by this test-only change. Of the 20 filtered
unit tests, 14 are new matrix tests and 6 are the pre-existing
`evaluate_current_iam_authority` tests, all green.

## Verdict

Proven by execution: module, permission (held/catalogue/Live/AnyOf),
permission-scope, role-revision, beta destination, and beta module-emptying
dimensions of `authorize_effective_work_tagged`, plus the authorizer-level
Core-isolation assertion. Explicitly unproven: literal I8 byte-identical
Core lifecycle (no menu runtime), and any Enterprise/Community edition
gate (no edition runtime). No production authorization gap was proven; no
production code was changed.

## Correction at 7e4d46f940 (append-only)

Writer completion pass at checkout HEAD `7e4d46f940`, scope
`modules/identity-access/server/**` plus this file. No cargo was run by
the writer (lead verifies); nothing below claims an executed pass until
the lead runs the commands listed under Lead verification.

### Leg A · Central commands by app, module, and field — already implemented

Verdict (b), proven by the pre-existing matrix plus the new edition
tests below. `authorize_effective_work_tagged`
(`application/effective_authority.rs:209`) gates, in order: beta
destination/app (`BETA_CAPABILITY_UNAVAILABLE` :237, allowlist
`beta_destination_allowed` in `domain/work_admission.rs:81`), effective
module (`MODULE_UNAVAILABLE` :248, derivation
`effective_modules` in `domain/work_admission.rs:37`), then the
catalogue-filtered permission set (`PERMISSION_REQUIRED` :278). Field
granularity in this authorizer is permission-id granularity: a distinct
field-level permission id (for example `inventory.cost_price.read` in
the new tests) is checked exactly like any other permission, and no
destination string or module-free leg can substitute for it. The
recorded non-cross-check of `PermissionMetadata.module` against the
requested module is unchanged by design (trusted router owns pairing,
see the independence note above); this pass did not add a cross-check,
because auditing every composition pairing blind would risk retained
callers for a contract the router already owns.

### Leg B · Enterprise vs Community separation — gate implemented, entitlement source is a lead leg

Verdict (a) for the check, STOP for production entitlement wiring.
`PermissionMetadata` now carries `edition`
(`domain/permission_catalog.rs:51`) of the new `PermissionEdition`
(`Community|Enterprise`, :18), serde-defaulted to `Community` so the
shipped catalogue (201 entries, no `edition` key in
`resources/permissions.v1.json`) and its exported JSON are unchanged.
`allows_current_permissions_in_edition` (:122) admits a definition only
when `edition.admits(deployment)` (:132): a Community deployment admits
Community definitions only; an Enterprise deployment admits both. The
legacy `allows_current_permissions` signature is preserved and delegates
with `Community` (:107), so existing callers fail closed and compile
unchanged. `EffectiveAuthorityFacts.edition`
(`domain/effective_authority.rs:110`) carries the deployment edition
into the sealed authorizer filter
(`application/effective_authority.rs:265-270`), and the queued
re-check mirrors it fail-closed
(`has_queued_permission_in_edition` in
`domain/queued_iam_authority.rs:227`, check :241; legacy
`has_queued_permission`/`require_queued_permission` delegate with
`Community`). `same_selected_work` now also compares edition
(`application/effective_authority.rs:110`).

Production entitlement is deliberately not invented here: the
Postgres facts loader sets `PermissionEdition::Community`
(`adapters/postgres_effective_authority.rs:106`), which is the
fail-closed default and matches today's all-Community catalogue. Where
a real deployment/holding edition entitlement must be read, and which
queued callers should pass `Enterprise` to the new `_in_edition`
variants, is a composition/owner decision for the lead (below).

### Tests added (not yet executed by writer)

- `permission_catalog::enterprise_permission_denied_in_community_and_admitted_in_enterprise`
  (`domain/permission_catalog.rs:219`)
- `permission_catalog::missing_edition_deserializes_as_community`
  (`domain/permission_catalog.rs:259`)
- `effective_authority::community_denies_enterprise_field_permission_per_app_module_and_field`
  (`application/effective_authority.rs:1106`) — Enterprise field
  permission denied across destination (app) and module-present /
  module-free legs in Community; Community field permission admitted.
- `effective_authority::enterprise_admits_enterprise_and_community_field_permissions`
  (`application/effective_authority.rs:1140`)
- `effective_authority::enterprise_permission_still_requires_granted_module`
  (`application/effective_authority.rs:1170`) — edition never bypasses
  the module gate; Community denies despite the granted module.
- `queued_iam_authority::step7_enterprise_permission_denied_in_community_admitted_in_enterprise`
  (`domain/queued_iam_authority.rs:711`)

### Lead diffs required (outside writer scope, not edited)

1. Three external `PermissionMetadata` literals must gain one line
   each (`edition: PermissionEdition::Community,` after
   `identity_based: false,`) plus `PermissionEdition` in their
   `public::permission_catalog` import: `tests/integration/identity_access/rust-field-sharing-postgres.test.rs:69`,
   `tests/integration/identity_access/rust-field-sharing-command-postgres.test.rs:70`,
   `tests/integration/pms/rust-pms-pair-room-charge-postgres.test.rs:75`.
   Until applied, those test targets will not compile.
2. Entitlement wiring: replace the fail-closed `Community` at
   `adapters/postgres_effective_authority.rs:106` with the reviewed
   deployment-edition source, and pass that edition to
   `*_in_edition` queued variants where Enterprise queued execution is
   intended. No other production change is needed: the shipped
   catalogue has no Enterprise definitions to admit or deny today.

### Retained callers and risks

`WorkAuthorizationRequest` is untouched (every composition and module
construction site compiles unchanged); `allows_current_permissions` and
`has/require_queued_permission` keep their signatures and Community
semantics; `EffectiveAuthorityFacts` is `pub(crate)` with all literal
sites inside this crate updated. Presentation reads (IAM console,
front authority, people snapshot) do not apply the edition filter —
they are not the sealed authorizer. Risks: the three external literals
above break compilation until the lead applies diff 1; Enterprise
entitlement remains unwired (safe direction: denied); exported
permission JSON must stay byte-identical for Community entries via
`skip_serializing_if` — verify in the lead run.

### Lead verification

```text
cargo test --locked -p erpx-identity-access-server --lib effective_authority
cargo test --locked -p erpx-identity-access-server --lib permission_catalog
cargo test --locked -p erpx-identity-access-server --lib queued_iam_authority
cargo test --locked -p erpx-identity-access-server --test permission_catalog
cargo test --locked -p erpx-identity-access-server --lib
```

Plus lead diff 1, then the three affected integration targets, and a
no-diff check on the permission-contracts export.
