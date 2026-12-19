# Brand route census vs Rust

| Route family | Methods | Rust owner | Status |
| --- | --- | --- | --- |
| `/api/v1/holdings/{holding_slug}/branding` | GET, POST | `branding_http.rs` + `PgBranding` (`branding.rs`) | Covered; router now rejects empty targets fail-closed like sibling routers (pinned by owner-local `branding_http_local`); publication-only media binds now derive and validate the source attachment in `attach_brand_media` instead of failing before commit |
| `/api/v1/holdings/{holding_slug}/branding/presentation` | GET (kind=workspace/document/profiles/storefront/evidence/record-branch) | `branding_http.rs` + `PgBranding` | Covered |
| `/api/v1/holdings/{holding_slug}/branding-browser[/{*path}]` | GET, PATCH (storefront/holding/branches/{id}) | `branding_http.rs` browser patch + composition backend | Covered |
| `/api/v1/holdings/{holding_slug}/branding/executive-metric` | POST | `native_brand_metric` | Covered |
| `/api/v1/holdings/{holding_slug}/branding/lane39-workspace-choice` | POST | `native_lane_39` | Covered |
| `/api/v1/holdings/{holding_slug}/branding/lane39-evidence-search` | POST | `native_lane_39` evidence | Covered |
| `/api/v1/holdings/{holding_slug}/branding/lane40-management-branch` | POST | `native_lane_40` | Covered |
| `/api/v1/holdings/{holding_slug}/branding/lane40-management-company` | POST | `native_lane_40` | Covered |
| `/api/v1/holdings/{holding_slug}/brand` | GET, POST (save/publish/cancel/rollback/category-lock) | SQL/domain in `identity.rs`/`identity_read.rs`; ingress was composition-only | **Added owner-local `brand_identity_http.rs` + `PgBrandIdentityHttpBackend` (`brand_identity_backend.rs`)**: session port resolves the verified `BrandActor` (composition implements it from the Account proof; `DenyBrandIdentitySession` fails closed until then), tx port runs `PgBrandIdentity`/`PgBrandIdentityRead` commands and the workspace read on `PgUnitOfWork`, and the registered Company must equal the actor Company before any transaction opens. Composition keeps its parallel router/service mount unchanged; mounting the owner backend is a lead action |
| TS read bridges (`native-brand-read-ports`, lane39 client/evidence, workspace-choice, lane40 management) | `executeBrandMetric`, `nativeWorkspaceChoiceBrands`, `nativeBrandEvidence`, `workspaceChoiceBrands`, `nativeBrandManagement*` | `native_brand_metric`, `native_lane_39`, `native_lane_40` routers above (lead mounts them in the private lane; TS config is `ERPX_NATIVE_BRAND_READ_CONFIG` / `ERPX_NATIVE_BRAND_LANE39_CONFIG`) | Covered; every bridge has a production or test consumer, so no TS file was deleted |
| Owner read use-cases (`branding_use_cases` reads, `identity_read_use_cases`, `domain/branding` rendering) | `workspace`/`document`/`profiles`/`storefront`/`evidence`/`record-branch`, branding workspace, identity workspace | `BrandingPresentationPorts` / `BrandingPorts` / `BrandIdentityReadPorts` + `brand_presentation`/`storefront_presentation` | **Pinned owner-local**: fake-backend unit tests incl. error paths (branch/company/authorize/record-kind, history gating, published-table absence) plus live `branding_http` ingress tests; `BrandRecordKind` and `BrandingBrowserPatch` now exported in the public facades for the lead mount. Branch profile detail is Company-scoped in both the adapter SQL (`profile_inner`, expected-version guard) and the use cases, so a foreign-company profile row stays unprofiled on workspace, document, profiles, admin-workspace and profile-update reads (fixture tests in `branding_use_cases`) |

TS bridges in `adapters/*.ts` are transport-only clients of the Rust routes
above and emit no SQL. Next catch-all routes were retired earlier and are not
restored. Composition mounting of the new owner router is out of scope here.
