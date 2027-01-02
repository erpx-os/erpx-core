# P02-APP · Installable Products and API Compatibility

Status: design contract with partial runtime. The catalog registry lifecycle and verify route exist in code and tests; opening an independently installed product from the running Shell is not yet proven (see Limitations).
All sample data is fictional, for testing contract reading only; not actual test results.

## Owner and Scope

- This contract's owner: App Catalog in `platform/catalog/` owns the manifest format and installation rules.
- Product owner: modules and `products/<id>/ui/` declare their own product ID, permissions, and opening routes.
- Shared context and command types live with their owners (for example `platform/client/`); the manifest types live in `platform/catalog/src/manifest.rs`. `platform/contracts/` holds TypeScript shared types and does not define the Rust manifest.
- This contract does not define SQL, Axum, Dioxus, data tables, or internal storage details.

## Manifest Required for Every Product

| Field | Meaning to verify |
| --- | --- |
| Product ID | Immutable constant; must not change after publication. Used to open and reference across versions. |
| Owner and publisher | Owning module, signer, and contact channel when problems are found. |
| Release version and digest | Product version number and package integrity value. |
| Opening surfaces | State explicitly which surfaces are supported: standalone, in Shell, and in a separate window. |
| APIs provided and required | The contract major version the product provides, and the minimum major version it requires from other owners. |
| Permissions and routes | Required permissions, primary routes, and deep links that reopen at the same place. |
| Dependent modules | Modules that must be installed first, and the minimum version of each. |
| Data migration | Migrations to run, whether they are reversible, and legacy data that must be preserved. The manifest carries migration id and reversibility only. |
| Schema | Must equal the supported schema version (1); unknown fields are rejected. |
| Entrypoint and companies | Entrypoint must appear in routes; companies list scopes where the product may open; an empty list means unrestricted. |

## Compatibility Rules for N and N−1

Assume the current API version is N, equal to 3. Products must always state the supported range in the manifest.

- Allowed example: the provider keeps API major 3 while letting a major 2 consumer use the original major 2 semantics.
- Allowed example: a major 3 consumer calls a major 3 provider with commands and results per the current contract.
- Denied example: a major 3 consumer requires a new field that a major 2 provider lacks; reject before enabling.
- Denied example: a major 1 consumer, equal to N−2, is outside the supported range; reject even if the package is correctly signed.
- Denied example: a major 4 provider, equal to N+1, is not yet supported; reject and keep the working existing version.

When a contract changes, test callers of both N and N−1 and state the adapter explicitly. Never duplicate DTOs into two sets.

## Allowed Cases

1. Build Core before the test product exists, then install and open an added product without rebuilding Core.
2. Package correctly signed, ID unique, dependent modules complete, and API range within N and N−1.
3. Installer holds install permission, end user holds use permission, and company matches the context that opened the product.
4. Opening from the same deep link yields the same page and state standalone, in Shell, and in a separate window.
5. Upgrade succeeds only after permission checks, digest checks, and complete migration runs; then switch the active version to the new one (requirement; not yet executed — see Limitations).

## Cases That Must Be Rejected

1. Product ID duplicates an existing product but digest or owner does not match the registered record.
2. Signature unknown, expired, revoked, or sample package has no signature for production work.
3. API major is N−2 or N+1, or a mandatory field required by the current consumer version is missing.
4. A dependent module is missing, below the version the manifest requires, or migration fails before the version switch.
5. The user lacks permission to use the product, or permission covers only some companies but opening occurs via another company's context.
6. Installation is interrupted midway and the outcome cannot be verified; keep the existing version and do not show the new version's menus.

Every rejected case must not open the rejected version's pages or menus, and must report a verifiable reason without disclosing secrets.

## Installation, Enabling, and Uninstalling

Installation, enabling, menu visibility, and user permission are four separate states; never merge them into one step.

- Successful installation means the package is on the machine; it does not yet mean users can open or use it.
- Enabling must pass signature, digest, dependent-module, API, and migration checks before switching versions (requirement; not yet executed — see Limitations).
- Disabling must block both menus and deep links immediately, even if users bookmarked the old route.
- Uninstalling must ask separately whether to keep or delete data; never delete data implicitly as part of package removal.
- Failed upgrade: keep the currently enabled existing version and its data, with a stated path to continue or roll back.

## Standalone, in Shell, and in Separate Windows

- Standalone, in Shell, and separate-window opening must use the same page set from `products/<id>/ui/` and opening point `apps/<id>/`.
- Shell is only an opening surface; it does not change the product's commands, permissions, or business rules.
- A separate window holds its own context, draft, and internal window state; closing one window does not delete another.
- Every surface calls owners through contracts and clients; never link server or database directly into WASM.
- If a surface lacks a machine-specific capability, record the limitation or an equivalent way to finish the task before releasing that version.

## Expected Evidence at the Next Stage

- P03-CAT: install an unknown product onto a previously built Core; verify the host hash is unchanged before and after.
- Open all three surfaces, write through an authorised API, and reopen from the deep link to reach the same work.
- P08-UPGRADE: test N and N−1, interrupted upgrade, retention of the existing version, and rollback on web and macOS.
- Verify all six rejection cases above, and verify that an unsigned sample package cannot pass production-level trust checks.
- Record actual commands, SHA, tool versions, and results per surface; never substitute stale build results for evidence of the new version.

## Limitations

- Do not claim full runtime support until P03 and P08 evidence exists. Proven in code/tests today: signed manifest validation, N/N-1 checks, install/enable/disable/rollback/uninstall/open grants, and the `/api/v1/catalog/verify` route (mounted only in the private-development composition behind the `existing-business` feature). Unproven: supply of live trust keys to a running host, opening a catalog-installed product from the running Dioxus Shell, and executed data migrations (enable stages and switches versions; it does not run migrations).
- Support covers only N and N−1. Extending to N−2 requires separate justification, maintenance cost, and test evidence.
- Package size figures, build times, and speed rates remain undetermined until measured against the criteria in the architecture.
- This document does not decide data-retention policy after uninstall, cross-company data migration, or Enterprise permissions.
- Enterprise extensions live in a private repo and, by installing this product, are not implicitly pulled into public CI.
