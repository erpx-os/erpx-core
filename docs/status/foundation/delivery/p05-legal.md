# P05-LEGAL scope

Scope definition for `P05-LEGAL-01` on `codex/erpx-dioxus-foundation` (queue baseline `d1f9fee6ee`, checkout HEAD `032d25f17f` at discovery). The [queue](../queue.json) tracks `P05-LEGAL-01` through `-05` as `planned`. This document defines scope only; it cites no Dioxus screen, because none exists for Legal yet. Every journey below traces to a legacy intent row or to a Next.js file read in this checkout.

GOAL.md delivery sequence, P05 row: run all registered product families in parallel where independent; for each family complete its five tasks in order from scope through standalone use, Shell integration, correctness and release review; trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips; a scaffold or screenshot alone cannot close a product.

## 1. Family-to-owner mapping

The Legal family has two hosts, not one: the internal holding workspace (`apps/legal`) and the public invited portal (`apps/legal-portal` + `products/legal-portal`). Both tables below are in scope for `P05-LEGAL` until `-02` explicitly excludes one; excluding the portal would orphan J28–J30 (see Gaps).

| Layer | Path | Role |
| --- | --- | --- |
| App (internal) | `apps/legal/` (`@erpx/app-legal`) | Next.js host for the holding Legal workspace. 74 `page.tsx`, 2 `route.ts` (`launch/route.ts`, `account/continue/route.ts`), `layout.tsx`, `login/page.tsx`, `product-entry/page.tsx`, `choose-work-role/page.tsx`, `page.tsx`. Holding routes under `apps/legal/src/app/holdings/[holdingSlug]/...` are thin re-exports, e.g. `services/legal/contract/page.tsx` re-exports `@erpx/legal-ui/routes/holdings/[holdingSlug]/services/legal/contract/page`. |
| App (portal) | `apps/legal-portal/` (`@erpx/app-legal-portal`) | Public host. 5 `page.tsx` (`page.tsx`, `login/page.tsx`, `product-entry/page.tsx`, `legal-portal/enroll/page.tsx`, `legal-portal/[holdingSlug]/page.tsx`), 1 `route.ts` (`public/launch/route.ts`), `layout.tsx`, `native-port.ts` (fail-closed native-port classification), `proxy.ts`. The `[holdingSlug]` page delegates to the product page and renders "Shared documents unavailable" on port failure. |
| Owner UI (routes + components) | `modules/legal/ui/` (`@erpx/legal-ui`) | Canonical internal routes: `modules/legal/ui/src/routes/holdings/[holdingSlug]/services/legal/...` (70 `page.tsx` in total: 21 list/home pages, 24 record pages for 12 kinds, 1 `citations/[id]`, 24 `@record` drawer pages) plus 20 components under `src/components/` (`legal-workspace.tsx`, `legal-portal.tsx`, `legal-enrollment.tsx`, `legal-governance.tsx`, `legal-law-corpus.tsx`, `legal-retention.tsx`, `legal-deadlines.tsx`, `legal-work-queue.tsx`, `legal-reports.tsx`, `legal-features.tsx`, `legal-knowledge.tsx`, `legal-thailand.tsx`, `legal-review.tsx`, `legal-assignment.tsx`, `legal-executed-copies.tsx`, `legal-release-acceptance.tsx`, `legal-document-text-review.tsx`, `legal-portal-draft-boundary.tsx`, `legal-evidence-fields.tsx`, `legal-person-select.tsx`) and `src/lib/` (`portal-display.ts`, `portal-snapshot.ts`, `portal-command-client.ts`, `document-upload-client.ts`, `workspace-snapshot.ts`, `legal/features.ts`, `legal/features-domain.ts`, `legal/native-legal.ts` under `src/adapters/server/`). |
| Owner server (TS + Rust) | `modules/legal/server/` (`@erpx/legal-server`, crate `erpx-legal-server`) | 163 TS files, 242 Rust files under `src/` (`adapters/`, `application/`, `domain/`, `public/`; `lib.rs` exposes `adapters`, `application`, `domain`, `public`). Public entries include `src/public/legal/workspace.ts` (`legalWorkspaceView`), `src/public/presentation-queries.ts` (`legalPresentationQueries`), `src/public/legal/service.ts`, `portal.ts`, `access.ts`, `enrollment.ts`, `documents.ts`, `signing.ts`, `citations.ts`, `features.ts`, `retention.ts`, `governance.ts`, `law-corpus.ts`, `knowledge.ts`, `integrations.ts`, `executed-copies.ts`, `processing.ts`, `approvals` via `approval.ts`, `trust.ts`, `invitations.ts`, `assignees.ts`, `reports.ts`, `jobs.ts`, `reminders.ts`, `operations.ts`, `references.ts`, `body.ts`, `sources.ts`, `runtime-gate.ts`, `portal-attachments.ts`, `people-contract.ts`, and `src/public/enrollment-continuation.ts`, `src/public/native/client.ts`, `src/public/rules/model.ts` (`kinds`). |
| Presenters (shared workplace) | `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/legal/` | 2 `screen.tsx` files: `screen.tsx` (the single Legal workspace presenter behind almost every list/record route; calls `requireWorkContext`/`publicScope` from `@erpx/identity-access-server/public/authorization`, `legalPresentationQueries` from `@erpx/legal-server/public/presentation-queries`, `kinds` from `@erpx/legal-server/public/rules/model`) and `citations/[id]/screen.tsx`. Record drawer content resolves through `platform/workplace/src/routes/holdings/[holdingSlug]/services/legal/_record.tsx`. |
| Product assembly (portal) | `products/legal-portal/ui/` (`@erpx/product-legal-portal-ui`) | One route file: `src/routes/legal-portal/[holdingSlug]/page.tsx`. It is a strict fail-closed bridge to the native Legal portal snapshot (`GET /api/legal-portal/{holdingSlug}/presentation-snapshot?share=`, `ERPX_NATIVE_LEGAL_PORTAL_CONFIG`, host+slug target validation, `{data}` envelope, `signingEnabled:false` snapshot-detail check); it emits no SQL and has no TypeScript fallback. There is no `products/legal/` for the internal workspace; internal assembly is `apps/legal` + `modules/legal/ui` routes + workplace presenters, as with Finance. |
| Portal enroll entry | `platform/workplace/src/routes/legal-portal/enroll/page.tsx` | Workplace page re-exported by `apps/legal-portal/src/app/legal-portal/enroll/page.tsx`; renders `LegalEnrollment` from `@erpx/legal-ui/components/legal-enrollment` with a cross-origin Account enrollment link. Account-side continuation is `products/account/ui/src/routes/legal-portal/continue/route.ts` (`legalEnrollmentContinueRequest` from `@erpx/legal-server/public/enrollment-continuation`). |
| API route | *(dangling export — see Gaps)* | `modules/legal/ui/package.json` exports `./routes/api/v1/holdings/[holdingSlug]/legal/[[...path]]/route` → `./src/routes/api/v1/holdings/[holdingSlug]/legal/[[...path]]/route.ts`, but that file and directory do not exist in this checkout, and `apps/legal/src/app/api/` does not exist. No Legal `route.ts` handler was found under `apps/legal/`, `modules/legal/ui/src/routes/`, or `platform/workplace/src/routes/api/` for the internal workspace. Internal data currently flows server-side through presenters; the portal snapshot flows through the native Legal portal mount named in the product page. Verify the live mount before `-02`. |
| Contracts | `platform/contracts/src/legal-portal-upload.ts` | Portal upload fingerprint types (`LegalPortalUploadNotApplied`, `legalPortalUploadFingerprintInput`). There is no `contracts/next/` directory in this checkout (`contracts/` holds only `modules/` and `plugins/`); the brief's `contracts/next/` reference resolves to this generated contract plus owner `public/` modules and `contracts/modules/backend-modules.json` / `ui-modules.json`. Recorded as a gap, not guessed. |
| Cross-owner | `modules/files/`, `modules/collaboration/`, `modules/commercial/`, `modules/customer-360/`, `modules/identity-access/`, `modules/operations/`, `modules/pms/`, `modules/records/`, `modules/work-projection/`, `modules/workflow/`, `platform/runtime/` (consumers) | Import `@erpx/legal-server` / `@erpx/legal-ui` (see §4). |

## 2. User-journey inventory

Counts from the legacy intent maps: there is no `legal.csv`. The internal Legal family is 78 rows with `owner=legal` inside [people.csv](../intents/people.csv) (237 rows total; other owners `people` 111, `recruit` 23, `learn` 25): 20 list intents, 25 detail intents (12 of them "in the record pane"), 24 requested-section intents, 8 entry/shell intents, and 1 workspace-privacy detail variant (`T-35ee9d463916`, counted separately below). The public portal is 6 further rows with `owner=customer` inside [it.csv](../intents/it.csv), all naming the legal portal. Total legal-family intent rows: 84.

Permission for 69 of the 78 internal rows is `signed-in member of the target holding authorised for legal`; allow means the authorised holding member sees only that holding's Legal data, deny means signed-out or other-holding actors see none of it, and failure means load failure or unknown item shows an error state without partial data. Exceptions are the entry/shell rows (anonymous sign-in, shell-only visitor, work-role picker, account-switcher continuation, launch, product entry, app root, holding layout) and `mine` (member viewing their own work). Portal permissions are anonymous (shell/entry/launch), invitation-holder (enroll) and signed-in invited user (shared documents).

Record-open rows repeat one record noun across presentation variants — full page, record pane/drawer (`@record`), and requested section (`[recordSection]`) — so one journey below groups those variants per record kind. The 12 record kinds with `[id]` routes are: compliance, contract, corporate, counsel, ip, license, matter, obligation, privacy, request, rule, template. Citations has `[id]` only (no section, no `@record`).

| # | Journey | Legacy intent source | Current Next.js implementation |
| --- | --- | --- | --- |
| J01 | Sign-in form for this app host; anonymous visitor authenticates | `T-d1aa2abf1047` ([people.csv](../intents/people.csv), `owner=legal`) | `apps/legal/src/app/login/page.tsx` (re-exports `@erpx/platform-workplace/routes/login/page`) |
| J02 | Continue signed-in user after account-switcher handoff into the chosen workspace | `T-711b2fd25641` | `apps/legal/src/app/account/continue/route.ts` (`accountContinueRequest` from `@erpx/work-projection-server/public/account-switcher`) |
| J03 | Launch routes a signed-in browser to its workspace or work-role recovery page (GET/POST) | `T-7b71d242f317` | `apps/legal/src/app/launch/route.ts` (re-exports `@erpx/platform-workplace/routes/launch/route`) |
| J04 | Product entry and app-root workspace entry open this app for the user's workspace and holding | `T-f735a381be0e`, `T-594d9fa49bda` | `apps/legal/src/app/product-entry/page.tsx` and `apps/legal/src/app/page.tsx` (both re-export `@erpx/platform-workplace/entries/workspace`) |
| J05 | Work-role picker lets the user choose the work role and product surface to enter | `T-040cccea8f78` | `apps/legal/src/app/choose-work-role/page.tsx` (re-exports `@erpx/platform-workplace/routes/choose-work-role/page`) |
| J06 | App root layout shell (metadata/providers, no business data) and holding layout shell (frames holding pages for the target holding only) | `T-02783042a600`, `T-a63581fff32e` | `apps/legal/src/app/layout.tsx` (delegates to `@erpx/platform-workplace/routes/layout`); `apps/legal/src/app/holdings/[holdingSlug]/layout.tsx` (delegates to `@erpx/platform-workplace/routes/holdings/[holdingSlug]/layout`) |
| J07 | Legal home / workspace list (destination index for `path="services/legal"`) | `T-476a2de8392a` | `modules/legal/ui/src/routes/holdings/[holdingSlug]/services/legal/page.tsx` → `DestinationIndex` from `@erpx/platform-workplace/components/destination-index` |
| J08 | My legal work list (signed-in member's own work) | `T-73c90f250fdd` | `modules/legal/ui/src/routes/holdings/[holdingSlug]/services/legal/mine/page.tsx` (presenter `_presenters/legal/screen.tsx` with `workView=mine`) |
| J09 | Legal deadlines list | `T-824b058a6d83` | `modules/legal/ui/src/routes/holdings/[holdingSlug]/services/legal/deadlines/page.tsx` (presenter with `workView=deadlines`; component `legal-deadlines.tsx`) |
| J10 | Legal requests: list, detail, detail in record pane, requested section, section in record pane | list `T-b42d60949a15`; detail `T-e4f6f46b9f7a`, `T-df0d92289b7b`; section `T-0e01e8d4e562`, `T-2c6971ae48ea` | `.../services/legal/request/page.tsx`, `request/[id]/page.tsx`, `request/[id]/[recordSection]/page.tsx`, `@record/services/legal/request/[id]/page.tsx` (+ section); presenter `_presenters/legal/screen.tsx` with `kind=request` |
| J11 | Legal contracts: list, detail, detail in record pane, requested section (full page and pane) | list `T-11785c918a14`; detail `T-8533c04a40d4`, `T-86ea55bab72c`; section `T-7ec4b5f017ff`, `T-bc21c54d57e6` | `.../services/legal/contract/page.tsx`, `contract/[id]/page.tsx`, `contract/[id]/[recordSection]/page.tsx`, `@record/.../contract/...` mirrors; presenter with `kind=contract` |
| J12 | Legal matters: list, detail (full page and pane), requested section (full page and pane) | list `T-cad3ca336bd5`; detail `T-90587485b32e`, `T-40f2e7710fd3`; section `T-c68e256eb6af`, `T-d9e7d0e17cf3` | `.../services/legal/matter/...` (+ `@record` mirrors); presenter with `kind=matter` |
| J13 | Legal compliance: list, detail (full page and pane), requested section (full page and pane) | list `T-434084ffb5f5`; detail `T-b2402729e376`, `T-5e2050b1cd3c`; section `T-3c068094c8d2`, `T-88ab5a14ce30` | `.../services/legal/compliance/...` (+ `@record` mirrors) |
| J14 | Corporate legal records: list, detail (full page and pane), requested section (full page and pane) | list `T-866912cbe91f`; detail `T-ab7fee674be8`, `T-8ff981c32b93`; section `T-e4c9569d133e`, `T-08a1bb2926dd` | `.../services/legal/corporate/...` (+ `@record` mirrors) |
| J15 | Legal counsel: list, detail (full page and pane), requested section (full page and pane) | list `T-9bb3f48073e5`; detail `T-4edbc81351d3`, `T-6e98d5f0285a`; section `T-15a631c37b0d`, `T-d6836081b0da` | `.../services/legal/counsel/...` (+ `@record` mirrors) |
| J16 | Legal obligations: list, detail (full page and pane), requested section (full page and pane) | list `T-ccb997d349d8`; detail `T-156b513f6ab3`, `T-01e8b8f316c5`; section `T-01fb2831d323`, `T-3e4adce00c91` | `.../services/legal/obligation/...` (+ `@record` mirrors) |
| J17 | Legal privacy: list, detail (full page and pane), requested section (full page and pane), workspace privacy detail | list — see Gaps (no list intent row); detail `T-04b83ae1b05d`, `T-96d955ffb4ac`; section `T-7fea42f78031`, `T-11b4e8c9f953`; workspace `T-35ee9d463916` | `.../services/legal/privacy/...` (+ `@record` mirrors); presenter with `kind=privacy` |
| J18 | Licenses: list, detail (full page and pane), requested section (full page and pane) | list `T-09d367f38036`; detail `T-4fba17750cea`, `T-e3293584cfa3`; section `T-941481a1ceb5`, `T-faa3acf02195` | `.../services/legal/license/...` (+ `@record` mirrors) |
| J19 | Legal templates: list, detail (full page and pane), requested section (full page and pane) | list `T-a20c53b65ec9`; detail `T-22991833b64f`, `T-58cce62063a1`; section `T-bec09f423f12`, `T-fc77776102b0` | `.../services/legal/template/...` (+ `@record` mirrors) |
| J20 | Legal rules: list, detail (full page and pane), requested section (full page and pane) | list `T-8be8ca541307`; detail `T-ecda7349666e`, `T-c525a810206b`; section `T-123e8d38862f`, `T-a3c7fe16d412` | `.../services/legal/rule/...` (+ `@record` mirrors) |
| J21 | Intellectual property: list, detail (full page and pane), requested section (full page and pane) | list `T-f6e47702765f`; detail `T-635f891149a5`, `T-8ed7978c53e6`; section `T-6a052179c4b6`, `T-17a413ed7c79` | `.../services/legal/ip/...` (+ `@record` mirrors) |
| J22 | Legal citations: list and citation detail (no section/pane variants) | list `T-dcff2fe5e980`; detail `T-cd405fe07b78` | `.../services/legal/citations/page.tsx` (`DestinationIndex` path `services/legal/citations`); `citations/[id]/page.tsx` → presenter `_presenters/legal/citations/[id]/screen.tsx` (`legalCitation`, `requireWorkContext`) |
| J23 | Legal knowledge list | `T-facc5984a3a8` | `.../services/legal/knowledge/page.tsx` (presenter with `tool=knowledge`; component `legal-knowledge.tsx`) |
| J24 | Laws list | `T-c1fa59c1ab33` | `.../services/legal/laws/page.tsx` (presenter with `tool=laws`) |
| J25 | Thailand legal resources list | `T-e1241c31e10d` | `.../services/legal/thailand/page.tsx` (presenter with `tool=thailand`; component `legal-thailand.tsx`) |
| J26 | Legal reports list | `T-1677dfea98fa` | `.../services/legal/reports/page.tsx` (presenter with `tool=reports`; component `legal-reports.tsx`) |
| J27 | Legal releases list | `T-b8835a17ad88` | `.../services/legal/release/page.tsx` (presenter with `tool=release`; component `legal-release-acceptance.tsx`) |
| J28 | Public legal portal shell, home entry, product entry and launch for an anonymous visitor (no private data; unknown host rejected) | `T-35c641fcbe58`, `T-6eb0ad5d213b`, `T-8eeb563c300e`, `T-b9efe70890cd` ([it.csv](../intents/it.csv), `owner=customer`) | `apps/legal-portal/src/app/layout.tsx`, `page.tsx`, `product-entry/page.tsx` (both delegate to `@erpx/platform-workplace/entries/public`), `public/launch/route.ts` (re-exports `@erpx/platform-workplace/routes/public/launch/route`) |
| J29 | Legal portal shared documents for the path holding (signed-in invited user; anonymous/uninvited/other-holding denied; native dependency failure shows "Shared documents unavailable") | `T-5ff4ced7a0ce` | `apps/legal-portal/src/app/legal-portal/[holdingSlug]/page.tsx` → `products/legal-portal/ui/src/routes/legal-portal/[holdingSlug]/page.tsx` (native snapshot bridge, `LegalPortal` component, `legalPortalQuickAccess`) |
| J30 | Legal portal enrollment page for an invited visitor (missing/expired/mismatched invitation rejected; failure creates no access) | `T-9492ea13edb9` | `apps/legal-portal/src/app/legal-portal/enroll/page.tsx` → `platform/workplace/src/routes/legal-portal/enroll/page.tsx` (`LegalEnrollment`); continuation `products/account/ui/src/routes/legal-portal/continue/route.ts` |

No journey above is invented: each cites an intent `case_id` read from [people.csv](../intents/people.csv) or [it.csv](../intents/it.csv) and a route/presenter file present in this checkout. The remaining intent rows are presentation variants (full page vs record pane vs requested section) of J10–J21 already grouped. Path prefix `.../services/legal/...` expands to `modules/legal/ui/src/routes/holdings/[holdingSlug]/services/legal/...`, mirrored by thin re-exports under `apps/legal/src/app/holdings/[holdingSlug]/services/legal/...` and `@record/...`.

### Gaps and conflicts in intent sources

- **No `legal.csv`; split ownership.** Internal Legal rows live in `people.csv` under `owner=legal` and portal rows live in `it.csv` under `owner=customer`. Any `-02` inventory generated per-CSV or per-owner alone will miss one half. Family coverage must union both files (84 rows).
- **Portal scope ambiguity.** J28–J30 are `owner=customer` in `it.csv`, not `owner=legal`. The queue family is `P05-LEGAL`, and the portal assembly (`products/legal-portal`, `apps/legal-portal`) is Legal-owned. This doc counts the portal in-family; `-02` must either include J28–J30 or record an explicit exclusion with a successor owner. Do not silently drop them.
- **Missing privacy list intent.** J17 has detail/section/workspace rows and a `privacy/page.tsx` list route, but no "Legal privacy list" intent row in `people.csv`. Treat the list route as file-traced only; do not invent a `case_id` for it.
- **No write/command intents.** Both CSVs cover GET open/list/entry only. Create/save/approve/sign/enroll-submit/upload commands (requests, contracts, portal uploads via `portal-command-client.ts` / `document-upload-client.ts`, enrollment continuation) have no intent rows; their behavior must be scoped from components and server adapters in `-02`, not from the CSVs. Viewing a record asserts only that viewing alone changes nothing (stated in several `allow` texts).
- **Permission is near-uniform internally.** 69 of 78 internal rows use the single authorised-for-legal permission. Finer splits are not in the intent map: presenters call `requireWorkContext` (holding work context) and `modules/legal/server/src/adapters/legal/access.ts` additionally gates preparation with `hasPermission(a, "legal.manage")`. `-02` must derive the denied-role matrix from those call sites before claiming denied coverage; portal denials (anonymous/uninvited/other-holding, expired invitation) are finer-grained and must be tested separately.
- **Dangling API export.** The `[[...path]]` route export in `modules/legal/ui/package.json` has no file and no app mount (see §1). Whether production mounts Legal reads elsewhere (native composition under `platform/composition/src/legal_*.rs` exists for the portal) must be verified live; this doc does not claim a REST contract the tree does not show.
- **J07/J04 naming.** "Legal workspace list" (`T-476a2de8392a`) maps by file to the `DestinationIndex` home at `services/legal/page.tsx`, and J04's two entry intents map to two files that both re-export the same workplace entry; map by route file, not by intent wording.

## 5. Release review submission

Submission for `P05-LEGAL-05` on `codex/erpx-dioxus-foundation` (checkout HEAD `80ccc6dfbf`). This section compiles the release-review evidence for the Legal family pattern slice in `products/legal/ui` (`erpx-legal-product-ui`, swept at `dc48117f49`): the `LegalPort` trait and `HttpLegalPort` in `src/port.rs`, the five screens in `src/screens.rs` (`LegalHome`, `RequestList`, `RequestRecord`, `ContractList`, `ContractRecord`), and the 21 tests in `tests/screen_tests.rs`. Submission for review is not certification: every claim below is marked covered, partial, absent, or unproven, and GOAL.md P05 still requires tracing real user journeys to legacy intent, testing allowed and denied roles, and verifying data round trips before any family release.

### 5.1 Journey-to-evidence table

The port exposes exactly four read methods — `list_requests`, `get_request`, `list_contracts`, `get_contract` — covering 2 of the 12 record kinds (`request`, `contract`). Screens fetch page 1 only (`PAGE_SIZE` 30; `has_more` is shown as a caption, never followed). Record-pane (`@record`) and requested-section (`[recordSection]`) presentation variants have no screen or port surface.

| Journey | Coverage | Port / screen evidence | Test evidence |
| --- | --- | --- | --- |
| J01 sign-in | absent | no auth screen in crate | — |
| J02 account continuation | absent | no route handler in crate | — |
| J03 launch | absent | no launch screen in crate | — |
| J04 product/app entry | absent | no entry screen in crate | — |
| J05 work-role picker | absent | no picker in crate | — |
| J06 layouts | absent | no shell/layout in crate | — |
| J07 legal home | partial | `LegalHome` tiles call `list_requests(1)` + `list_contracts(1)`; no destination index for other kinds/tools | `http_list_requests_request_shape`, `http_list_contracts_parse_page` |
| J08 mine | absent | no `mine` method or screen | — |
| J09 deadlines | absent | no deadlines method or screen | — |
| J10 requests (list/detail) | covered (full-page variants) | `list_requests`, `get_request`; `RequestList`, `RequestRecord`; found, not-found (`LEGAL_NOT_FOUND` → `None`), kind-mismatch → `None`, generic 404 → error, malformed rows/items/collections → `Unavailable`, 401/403 → `Unauthorized`, transport failure → `Unavailable` | `mock_request_list_then_record_selection`, `http_list_requests_request_shape`, `http_get_request_parse_detail`, `http_not_found_detail_is_none`, `http_get_generic_not_found_is_error_not_none`, `http_list_malformed_rows_are_unavailable`, `http_get_missing_item_is_unavailable_not_none`, `http_get_malformed_item_is_unavailable_not_none`, `http_get_missing_collections_is_unavailable_not_zero`, `http_unauthorized_maps_to_error`, `http_get_denied_and_transport_stay_errors`, `http_unavailable_on_transport_and_server_errors`, `http_validation_errors_stay_local` |
| J10 requests (pane/section variants) | absent | no pane or section screen | — |
| J11 contracts (list/detail) | covered (full-page variants) | `list_contracts`, `get_contract`; `ContractList`, `ContractRecord`; same found/not-found/malformed/denied/transport proof as J10 | `mock_contract_list_then_record_selection`, `http_list_contracts_parse_page`, `http_get_contract_kind_mismatch_is_none`, plus the shared error tests cited for J10 |
| J11 contracts (pane/section variants) | absent | no pane or section screen | — |
| J12 matter | absent | kind not in port | — |
| J13 compliance | absent | kind not in port | — |
| J14 corporate | absent | kind not in port | — |
| J15 counsel | absent | kind not in port | — |
| J16 obligation | absent | kind not in port | — |
| J17 privacy | absent | kind not in port; list intent row still missing (see §2 Gaps) | — |
| J18 license | absent | kind not in port | — |
| J19 template | absent | kind not in port | — |
| J20 rule | absent | kind not in port | — |
| J21 ip | absent | kind not in port | — |
| J22 citations | absent | no citations method or screen | — |
| J23 knowledge | absent | tool not in port | — |
| J24 laws | absent | tool not in port | — |
| J25 thailand | absent | tool not in port | — |
| J26 reports | absent | tool not in port | — |
| J27 releases | absent | tool not in port | — |
| J28 portal shell/entry/launch | absent | no portal screen in crate | — |
| J29 portal shared documents | absent | no portal snapshot screen in crate | — |
| J30 portal enrollment | absent | no enrollment screen in crate | — |

Not-found, malformed, denied, and transport states are proven at the port layer for both covered kinds: a missing `records` array, missing `total`/`page` scalars, wrong-kind or malformed rows, a missing detail `item`, and missing detail collections all fail as `Unavailable` rather than rendering as empty data (`http_list_missing_records_is_unavailable_not_empty`, `http_list_missing_scalars_is_unavailable_not_defaulted`); only the server `LEGAL_NOT_FOUND` code (and a cross-kind detail hit) resolves to the not-found screen, while a generic or codeless 404 stays an error. Empty-but-valid pages render the empty state (`empty_pages_have_no_rows`).

### 5.2 Allowed and denied roles

Server side, the composition register and detail reads both require `legal.read` plus holding/company scope match (`platform/composition/src/legal.rs`). `legal.edit` gates write preparation and `legal.manage` gates governance there; neither has any port surface — `LegalPort` is read-only and the recording transport rejects POST — so create/save/approve/sign/upload commands are entirely absent from this slice, not proven denied. Denied evidence at the port layer: HTTP 401 and 403 (including `PERMISSION_REQUIRED`) map to `LegalError::Unauthorized`, which screens render as the sign-in-required block with retry, and transport/5xx failures map to `Unavailable` with retry (`error_lines_and_retry_flags`, `http_unauthorized_maps_to_error`, `http_get_denied_and_transport_stay_errors`, `http_unavailable_on_transport_and_server_errors`). Allowed-role evidence is the successful parse paths in §5.1. Other-holding denial is proven only as far as the server scope check exists in composition code; no live cross-holding request was executed for this submission, so that claim is unproven here.

### 5.3 Data round trips

Proven: recording-transport round trips only. `HttpLegalPort` builds `GET /api/v1/holdings/{slug}/legal/records?kind={kind}&page={page}` and `GET /api/v1/holdings/{slug}/legal/records/{id}` with context and accept headers, and the tests assert the exact URL, headers, and parsed page/detail values against canned `{data}` envelopes matching the server register/detail reply shapes. Still owed and unproven: a live round trip against the running server and PostgreSQL (register → detail for a seeded request and contract, other-holding actor sees none, denied role sees the sign-in block), and any page-2+ fetch (screens never request beyond page 1, so records past the first 30 are unreachable in the UI even though `has_more` is computed).

### 5.4 Known server gaps

- The detail route has no server-side kind filter: `LegalService::detail` takes an id only, so the client scopes after fetch — a kind mismatch resolves to not-found and an id mismatch fails as unavailable (`http_get_contract_kind_mismatch_is_none`, `http_get_missing_collections_is_unavailable_not_zero`). The register route does accept a `kind` query server-side.
- 10 of 12 kinds, all five tools (J23–J27), citations (J22), mine/deadlines (J08–J09), entry/shell journeys (J01–J06), pane/section variants, writes, and the portal (J28–J30) have no port or screen surface.
- The dangling TypeScript `[[...path]]` export noted in §1/§2 is unaffected by this slice; the Rust HTTP mount in composition is the path the port uses, but live-host verification of that mount is unproven in this submission.

### 5.5 Test evidence (verbatim)

Command (Foundation container `erpx-foundation-erpx-3595247530-arm64-workspace-1`, `DOCKER_CONTEXT=colima-erpx-foundation`):

```text
cargo test --locked -p erpx-legal-product-ui
```

Result:

```text
    Finished `test` profile [unoptimized] target(s) in 0.15s
     Running unittests src/lib.rs (target/debug/deps/erpx_legal_product_ui-9e7a8de2e412f6e7)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/screen_tests.rs (target/debug/deps/screen_tests-3267a505c5d9cd24)

running 21 tests
test empty_pages_have_no_rows ... ok
test error_lines_and_retry_flags ... ok
test http_get_contract_kind_mismatch_is_none ... ok
test http_get_denied_and_transport_stay_errors ... ok
test http_get_generic_not_found_is_error_not_none ... ok
test http_get_malformed_item_is_unavailable_not_none ... ok
test http_get_missing_item_is_unavailable_not_none ... ok
test http_get_request_parse_detail ... ok
test http_get_missing_collections_is_unavailable_not_zero ... ok
test http_list_contracts_parse_page ... ok
test http_list_missing_records_is_unavailable_not_empty ... ok
test http_list_malformed_rows_are_unavailable ... ok
test http_list_missing_scalars_is_unavailable_not_defaulted ... ok
test http_not_found_detail_is_none ... ok
test http_list_requests_request_shape ... ok
test http_unauthorized_maps_to_error ... ok
test http_validation_errors_stay_local ... ok
test mock_contract_list_then_record_selection ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test mock_failure_surfaces_error ... ok
test mock_request_list_then_record_selection ... ok

test result: ok. 21 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

   Doc-tests erpx_legal_product_ui

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

Code issues found, not fixed (docs-only task): HTTP 403 maps to the same "session has expired" sign-in copy as 401, so a user denied for lack of `legal.read` is told to sign in again rather than that access is refused; and screens fetch page 1 only, leaving records beyond the first 30 unreachable despite the computed `has_more` flag.

### 5.6 Recommendation

**Go for release review of the pattern slice; no-go for Legal family release or certification.** The request/contract read pattern is proven end to end at the port layer (found, not-found, malformed, denied, transport, and validation states) and is a sound template for the remaining kinds. Blockers before family release: extend the port and screens to the other 10 kinds, citations, the five tools, mine/deadlines, entry/shell, and pane/section variants; decide the portal scope for J28–J30 explicitly; add page-2+ navigation; fix the 403 sign-in copy; and execute the live server/PostgreSQL round trip (allowed and denied roles, other-holding denial) that this submission leaves unproven. No write-path claim is made anywhere in this section.


## 2026-12-17 lead acceptance update

REV-LEGAL-04 fixed token, motion, and focus gaps (committed 25ae74a3ce) and REV-LEGAL-05 independently passed every acceptance criterion at the port and screen layer: 27 passed, 0 failed (erpx-legal-product-ui, container, CARGO_BUILD_JOBS=2). P05-LEGAL-04 (Verify correctness) is therefore done for the implemented slice. P05-LEGAL-05 stays in review: the blockers above (remaining kinds, portal scope decision, page-2+ navigation, live server/PostgreSQL round trip) remain open and no write-path claim is made.

Container verification: 35 passed, 0 failed across 3 targets.
