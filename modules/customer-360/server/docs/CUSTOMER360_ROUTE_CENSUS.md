# Customer-360 route census: retained Next families vs native Rust routes

Owner-local census for `modules/customer-360/server`. Workplace families are
the native `/api/v1/holdings/{holdingSlug}/...` paths consumed directly by
Rust composition; portal-product families are the retained Next routes under
`products/portal/ui/src/routes/api/customer-portal/...` (mirrored in
`apps/portal`). No Next route was deleted.

| Next / native family | Native Rust route(s) | Status |
|---|---|---|
| `GET .../holdings/{slug}/customers` (directory) | `GET .../customers` (`customer_directory_http_router`) | Covered |
| `GET .../customers/activity` (Executive activity) | `GET .../customers/activity` (`customer_activity_http_router`, `executive_timeline` backend) | Covered |
| `GET .../customers/activity-metric` | `GET .../customers/activity-metric` (`customer_activity_metric_http_router`) | Covered |
| `GET .../customers/timeline-activity` | `GET .../customers/timeline-activity` (`customer_timeline_activity_http_router`) | Covered |
| `GET .../customers/{customerId}/timeline` | `GET .../customers/{customer_id}/timeline` (`customer_timeline_http_router`) | Covered |
| `GET,POST .../customer-notes` | `GET,POST .../customer-notes` (`customer_notes_http_router`) | Covered |
| `POST .../customer-360/read-plan` | `POST .../customer-360/read-plan` (`native_360_read_http::router_for_holdings`) | Covered |
| `POST .../customer-360/package-obligations` | `POST .../customer-360/package-obligations` (`package_obligations_http::router_for_holdings` over owner-local `PgPortalPackageObligationsBackend`: one Holding pool + registered Company, foreign Company fails closed before any pool touch, registered UNION executed on a pooled connection); the zero-consumer TS direct-facts client (`nativeC360PackageObligationsFacts`) was deleted — `package-obligations.ts` still executes the plan on its locked caller transaction until the settlement caller rewires, and composition mounting of the native router is lead-owned | Covered (owner backend closed; mount pending) |
| Portal product `GET,POST /api/customer-portal/{slug}` | Next route and the portal page projection forward to the exact path (`customer_portal_http_router` serves both `/api/customer-portal/{holding_slug}` and the v1 holdings path: projection + acknowledgement) | Covered |
| Portal product `GET,POST /api/customer-portal/{slug}/quick-access` | Exact path owned by `customer_portal_quick_access_http_router` over `PortalQuickAccessAuthority` / `PortalQuickAccessSource` / `PortalQuickAccessPreferences` ports. Pins derive as `order:{binding_id}` from the verified portal items; preference SQL stays with the existing preference owner. The TS route and the portal page SSR read now forward to this exact native path; the retired TS session-preferences client (`portal-quick-access-request.ts`) was deleted. | Closed by `portal_quick_access_http` |
| Portal product `GET .../attachments/shared/{linkId}/content` | Exact path now owned by `customer_portal_attachments_http_router` over the `CustomerPortalAttachmentsBackend` port (shared preview + sandboxed content framing). Files-owned `RD_FILES_PORTAL_PREVIEW_ROW` reads, source locks/audits and the file store stay with the files/composition backend; no files SQL is duplicated here. | Closed by `portal_attachments_http` |
| Portal product `GET .../attachments/attachment-sets`, `attachment-links/{id}/status|content` | Same router: purpose-literal sets read, link status, and preview-only (`variant=preview`) evidence content over the backend port. | Closed by `portal_attachments_http` |
| Portal product `POST .../attachments/attachment-sets`, `.../{setId}/files`, `attachment-links/{id}/withdraw`; `PUT .../attachments/uploads/{id}/content` | Same router: strict 32 KiB JSON bodies, command keys, optional-match origin, trimmed withdraw reason, derived `uploadUrl`, and the 10 MiB bounded upload (201/201/200/202). The files crate withdraw ingress remains the alternative native mount for composition; session/binding resolution stays composition glue behind the port. | Closed by `portal_attachments_http` |
| Portal product `POST /api/customer-portal/enroll` | Native `portal_enrollment_http_router` (customer-authority; composition `PortalEnrollmentService`) owns `POST .../enroll/reserve|release|accept`: token claims select the Holding, the Control session proof (identity-access `verify_portal_session` + email-verified re-proof) and binding/acceptance stay native. The TS route thin-forwards `accept` (token + session cookie; its former `currentSession` + `application.verify` gates are retired — an unverified signer now fails the native re-proof with 401 `CUSTOMER_PORTAL_SESSION_REQUIRED` and the transaction rolls back, instead of the former TS 403 `CUSTOMER_EMAIL_UNVERIFIED`). Native `portal_signup_http_router` owns `POST /api/customer-portal/enroll/signup` (composition `PgPortalSignupBackend` beside enrollment, same `existing-business` block, dev + production via `assemble_checked` delegation); TS route thin-forwards `signup` (token/name/password; guards+zod retained in route). | Closed by `portal_signup_http` (accept+signup closed) |
| Portal product `GET .../tickets/{bindingId}/files/{linkId}/content` | Files-owned sanitized preview: the TS route already thin-forwards to the exact path (`portal_attachment_preview_http_router` / `portal_attachment_http_router` in files, mounted by composition); no TS preview bytes logic remains in the route. The former TS support preview chain (`supportTicketPortalPreviewRequest` → `supportTicketPortalPreview`) has no route consumer left and is retained only as the parity oracle for the lead-owned `retire.support.ticket-portal-customer` retirement bundle. | Closed by `portal_attachment_http` (preview router) |

The one exact-path gap closable owner-locally was quick-access (composition
`account_r3` Gap 2). `customer_portal_quick_access_http_router` now owns
`GET,POST /api/customer-portal/{holding_slug}/quick-access` at the exact
retained path: host+slug targets, exact-origin and idempotency-key guards,
the strict 4096-byte `{pinnedIds, expectedVersion}` body, `order:` pin
derivation from verified portal items, and the retired 200-unit reply
re-validation. Composition still owns session verification, the Holding
binding resolution, the portal-item read and the preference store
transaction. Parity is pinned by the `portal_quick_access` unit tests in
`domain`, `application` and `adapters::portal_quick_access_http`.

The attachment families are closed the same way by
`customer_portal_attachments_http_router`: host+slug targets, retired 32 KiB-bounded strict bodies and command-key/origin guards, the
preview-only variant, sandboxed content framing, reserve `uploadUrl`
derivation and the bounded raw upload. Composition supplies the
verified session, binding scope, source locks and the files-owned
backend (including its `RD_FILES_*` SQL); this owner duplicates none of
it. Parity is pinned by the `portal_attachments` unit tests in
`domain::portal_attachments` and `adapters::portal_attachments_http`.
