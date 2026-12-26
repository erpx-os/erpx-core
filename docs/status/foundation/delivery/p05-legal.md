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
- **Portal scope ambiguity — resolved by lead ruling.** J28–J30 are `owner=customer` in `it.csv`, not `owner=legal`. The queue family is `P05-LEGAL`, and the portal assembly (`products/legal-portal`, `apps/legal-portal`) is Legal-owned. This doc counts the portal in-family; `-02` must either include J28–J30 or record an explicit exclusion with a successor owner. Do not silently drop them. **Lead ruling (fleet594legaldocs, HEAD `dd9dec00e1`): J28–J30 are IN scope for `P05-LEGAL` and mounted at HEAD — see the lead-ruling update at the end of this file; the undecided text above is superseded there.**
- **Missing privacy list intent.** J17 has detail/section/workspace rows and a `privacy/page.tsx` list route, but no "Legal privacy list" intent row in `people.csv`. Treat the list route as file-traced only; do not invent a `case_id` for it.
- **No write/command intents.** Both CSVs cover GET open/list/entry only. Create/save/approve/sign/enroll-submit/upload commands (requests, contracts, portal uploads via `portal-command-client.ts` / `document-upload-client.ts`, enrollment continuation) have no intent rows; their behavior must be scoped from components and server adapters in `-02`, not from the CSVs. Viewing a record asserts only that viewing alone changes nothing (stated in several `allow` texts).
- **Permission is near-uniform internally.** 69 of 78 internal rows use the single authorised-for-legal permission. Finer splits are not in the intent map: presenters call `requireWorkContext` (holding work context) and `modules/legal/server/src/adapters/legal/access.ts` additionally gates preparation with `hasPermission(a, "legal.manage")`. `-02` must derive the denied-role matrix from those call sites before claiming denied coverage; portal denials (anonymous/uninvited/other-holding, expired invitation) are finer-grained and must be tested separately.
- **Dangling API export.** The `[[...path]]` route export in `modules/legal/ui/package.json` has no file and no app mount (see §1). Whether production mounts Legal reads elsewhere (native composition under `platform/composition/src/legal_*.rs` exists for the portal) must be verified live; this doc does not claim a REST contract the tree does not show.
- **J07/J04 naming.** "Legal workspace list" (`T-476a2de8392a`) maps by file to the `DestinationIndex` home at `services/legal/page.tsx`, and J04's two entry intents map to two files that both re-export the same workplace entry; map by route file, not by intent wording.

## 7. Release review submission (P05-LEGAL-05)

Submission for `P05-LEGAL-05` on `codex/erpx-dioxus-foundation` (checkout HEAD `6777bc0fd5` at verification). This section supersedes the former release-review text in this file (previously headed `## 5`), which described the early pattern slice: 21 tests, four read methods over 2 kinds, page-1-only lists, and 401/403 conflated into one sign-in message. Live code has moved past every one of those limits, so each claim below is re-derived from the current tree plus a fresh container run (§7.6). Submission for review is not certification: every claim is marked covered (slice), partial, absent, or unproven, and GOAL.md P05 still requires tracing real user journeys to legacy intent, testing allowed and denied roles, and verifying data round trips before any family release.

### 7.1 Pattern slice as it exists now

Crate `erpx-legal-product-ui` (`products/legal/ui/`): `src/port.rs` (1,955 lines), `src/screens.rs` (3,033 lines), `tests/screen_tests.rs` (3,115 lines). `KINDS` lists all 12 record kinds: request, matter, contract, obligation, compliance, license, corporate, ip, privacy, counsel, template, rule. `CONTRACT_FILTERS` offers All/active/expired/terminated; `RELATIONS` offers related/evidence/amends/obligation/derived.

`LegalPort` (`src/port.rs`) requires `list_kind`, `get_kind`, and `facts_kind`; provides `list_filtered` (state-filtered list, empty state delegates to `list_kind`), request/contract wrappers, and transition/assign/comment/link/doc/hold commands in `*_kind` and facts-gated `*_exact` forms (expected version/state plus an idempotency key). Trait defaults for facts and every command fail closed with `LegalError::Invalid("... unavailable")`. `HttpLegalPort` implements the full surface over GET `/api/v1/holdings/{slug}/legal/records?kind={kind}&page={page}` (plus `&state=` when filtered), GET `.../records/{id}` for detail and facts, and POST `.../legal/commands` for all writes. It sends the six `x-erpx-context-*` / workspace branch/department headers and validates kind, page bounds, text/state bounds, relation targets, and command keys locally before any transport call.

Screens (`src/screens.rs`): `LegalHome` (request/contract/matter tiles, a picker board over all 12 kinds, and `DeadlineList` + `MatterList` when no board is picked); `DeadlineList` (matter/contract/request boards merged by `deadline_rows`, each with a Previous/Next pager); generic `record_list` (contract renewal/expiry filters, due-only and soonest-first toggles, inline picked detail, Previous/Next pager) behind `RequestList`/`MatterList`/`ContractList`/`KindList`; generic `record_detail` (detail block plus Transition/Assign/Comment/Link/Doc/Hold forms, each fetching `facts_kind` and gating on `can_edit`/`can_hold`) behind `RequestRecord`/`MatterRecord`/`ContractRecord`/`KindRecord`. Errors are distinct: 401 → `Unauthorized` (sign-in-required block, retryable), 403 → `Forbidden` ("Access denied — your role does not include Legal…", not retryable), server `LEGAL_NOT_FOUND` → not-found, generic 404 → error, malformed bodies → `Unavailable`.

Standalone wiring (inspected, not executed in this run): `apps/launcher/src/legal.rs` defines `LegalStandalone` with seven tabs (Home, Deadlines, Requests, Matters, Contracts, Kinds, Record) over one `HttpLegalPort` built on `erpx_ui::live_transport()`, routed from `apps/launcher/src/main.rs` (`Product::Legal => legal::LegalStandalone`). Base, slug, and host come from `select::stand("LEGAL")` (`ERPX_LEGAL_SLUG` / `ERPX_LEGAL_BASE_URL` / `ERPX_LEGAL_HOST`, falling back to `ERPX_INBOX_COOKIE` and `http://127.0.0.1:3100` off-web); `select::context("LEGAL")` is attached when configured. Record lookup by typed id dispatches to the kind-specific record screen for any of the 12 kinds.

Shell wiring (inspected, not executed in this run): `platform/ui/src/foundation.rs` mounts `LegalPanel` only when `legal_active` holds (area `legal` plus a `legal` section or tile), rendering exactly `LegalHome`, `RequestList`, and `ContractList`. `live_legal_port()` builds `HttpLegalPort` from `live_config()`/`live_context()` with cookie/host headers and falls back to `blocked_transport` on config error. The Shell therefore exposes a subset of the standalone surface; deadline boards, the other nine kind lists, and standalone record screens are reachable only through `LegalHome`'s picker board and inline picked detail, not as Shell-mounted screens.

### 7.2 Journey-to-evidence table (§2 journeys J01–J30)

Verdicts: **Covered (slice)** means the port method and screen exist and recording-transport/mock tests prove found, not-found, malformed, denied, transport, and validation behavior at the port/helper level. No verdict here claims rendered-DOM or live-server proof (§7.4).

| Journey | Verdict | Port / screen evidence |
| --- | --- | --- |
| J01 sign-in | absent (in crate) | no auth screen; hosts own sign-in outside this crate |
| J02 account continuation | absent (in crate) | no route handler in crate |
| J03 launch | absent (in crate) | no launch screen in crate |
| J04 product/app entry | absent (in crate) | no entry screen in crate |
| J05 work-role picker | absent (in crate) | no picker in crate |
| J06 layouts | absent (in crate) | no shell/layout screen in crate |
| J07 legal home | covered (slice) | `LegalHome` tiles + all-kind picker board; `home_board_covers_every_kind` |
| J08 mine | absent | no mine method or screen (no `mine` surface in `port.rs`/`screens.rs`) |
| J09 deadlines | partial | `DeadlineList` merges matter/contract/request pages only (`deadline_rows`); other kinds' due dates unreachable |
| J10 requests list/detail (+ writes) | covered (slice, full-page + inline) | `list_kind("request")`/`get_kind`; `RequestList` inline detail, `RequestRecord`; every-kind request/error tests in §7.6; pane (`@record`) and section (`[recordSection]`) route variants absent |
| J11 contracts list/detail (+ writes) | covered (slice, full-page + inline) | as J10 plus server-state filters (`http_filtered_contracts_use_server_state`); pane/section route variants absent |
| J12 matter | covered (slice) | generic `KindList`/`KindRecord`; `MatterList`/`MatterRecord` wrappers |
| J13 compliance | covered (slice) | generic `KindList`/`KindRecord` over `KINDS` |
| J14 corporate | covered (slice) | generic `KindList`/`KindRecord` over `KINDS` |
| J15 counsel | covered (slice) | generic `KindList`/`KindRecord` over `KINDS` |
| J16 obligation | covered (slice) | generic `KindList`/`KindRecord` over `KINDS` |
| J17 privacy | covered (slice) | generic `KindList`/`KindRecord`; the missing privacy list intent row (§2 Gaps) still stands |
| J18 license | covered (slice) | generic `KindList`/`KindRecord` over `KINDS` |
| J19 template | covered (slice) | generic `KindList`/`KindRecord` over `KINDS` |
| J20 rule | covered (slice) | generic `KindList`/`KindRecord` over `KINDS` |
| J21 ip | covered (slice) | generic `KindList`/`KindRecord` over `KINDS` |
| J22 citations list/detail | absent | no citations method or screen in crate |
| J23 knowledge | absent | tool not in port |
| J24 laws | absent | tool not in port |
| J25 thailand | absent | tool not in port |
| J26 reports | absent | tool not in port |
| J27 releases | absent | tool not in port |
| J28 portal shell/entry/launch | absent | no portal surface in crate (portal remains `apps/legal-portal` + `products/legal-portal`) |
| J29 portal shared documents | absent | no portal snapshot screen in crate |
| J30 portal enrollment | absent | no enrollment screen in crate |

Write commands (transition, assign, comment, link, document, hold) exist for every kind on the record detail screen and are proven at the recording-transport level (§7.6). Creating a new record has no port method and no form, so create journeys remain absent for all kinds. Not-found/malformed/denied/transport behavior is proven for reads of every kind (`http_list_every_kind_request_shape`, `http_get_every_kind_by_id_and_errors`, `http_facts_every_kind_by_id_and_errors`) and for the request/contract paths in depth (missing `records`/`total`/`page`, malformed rows/items/collections → `Unavailable`, never empty data).

### 7.3 Allowed and denied roles

Server side (read from composition code, not live-proven here): register and detail targets require `legal.read` plus holding/company scope and the `legal` module (`platform/composition/src/legal.rs`); `legal.edit` gates write preparation and `legal.manage` gates governance there. Client side: the port sends holding context headers (`x-erpx-context-company`, `-assignment`, `-revision`, `-assignment-version`, optional branch/department) and local validation fails before any transport call (`http_validation_errors_stay_local`, `http_kind_read_validation_stays_local`, `http_context_department_present_and_absent_without_context`). Denied evidence at the port layer: 401 → `Unauthorized` (sign-in block with retry), 403 → `Forbidden` (access-denied copy, no retry) — the former 401/403 conflation is fixed (`error_lines_and_retry_flags`, `http_unauthorized_maps_to_error`, `http_get_denied_and_transport_stay_errors`, per-command `*_forbidden_and_server_validation` tests). Write gating is proven fail-closed: trait-default mock commands fail (`mock_default_*_fails_closed`), `can_edit = false` blocks every command without POST (`can_edit_false_blocks_all_commands_without_post` and per-command variants), `can_hold = false` blocks holds, non-draft state blocks documents, and bounds/key checks stay local. Allowed-role evidence is the successful parse/receipt paths in §7.6.

Unproven: no test exercises a live signed-in, signed-out, wrong-holding, or under-privileged role against the real gateway, so holding isolation, the `legal.read` / `legal.edit` / `legal.manage` split end to end, expiry/revocation, and Shell-cache denial are all unproven for this slice.

### 7.4 Data round trips

Proven (recording transport and mock port only): exact request shapes (holding-scoped URLs with kind/page/state escaping, by-id detail and facts reads, context headers, fresh idempotency keys); strict parsing (`{data}` envelope, page scalars, detail item/collections, command receipts — unexpected receipts → `Unavailable`, unknown results and unexpected locks surface as errors); facts-then-POST exact-command round trips for transition/assign/comment/link/doc/hold (`http_*_kind_facts_then_post_round_trip`); fail-closed validation before transport. Paging beyond page 1 is implemented in lists and deadline boards (Previous/Next over `total`/`has_more`), closing the former page-1-only limit at the screen level.

Unproven and requiring live proof: every read and write against the real gateway and PostgreSQL (fixtures were authored to the expected wire shapes and cross-checked against server code by reading, not by a live call); server-side holding/company scoping of returned rows; live idempotency/replay safety, stale-version refusal, and denial-leaves-no-partial-write; any create-record round trip (no create surface exists). Rendered-DOM proof is also absent: `tests/screen_tests.rs` contains no `VirtualDom`/render tests, so no screen is proven as rendered output in Blitz or Dioxus Web, and no keyboard, screen-reader, narrow/medium/wide, or reduced-motion evidence exists for this crate.

### 7.5 Known server/client gaps

- Portal scope (J28–J30) is still undecided for this family: the crate has no portal surface, and the legacy portal (`apps/legal-portal`, `products/legal-portal/ui`) is untouched by this slice. `-05` must record an explicit include/exclude with a successor owner before family release.
- Citations (J22), the five tools (J23–J27), mine (J08), entry/shell journeys (J01–J06), pane/section route variants, and create-record commands have no port or screen surface.
- Shell parity: `LegalPanel` mounts only `LegalHome`/`RequestList`/`ContractList`; the remaining standalone surfaces are reachable only inline through `LegalHome`. Shell navigation, deep links, and drawer presentation for Legal records are unproven.
- The detail route has no server-side kind filter: the client fetches by id and scopes after fetch — a kind mismatch resolves to not-found (`http_get_contract_kind_mismatch_is_none`). The register route accepts `kind` (and contract `state`) server-side.
- The dangling TypeScript `[[...path]]` export noted in §1/§2 is unaffected by this slice; the Rust `/legal` mount the port calls is verified only by reading composition code in this submission, not by a live call.
- Deadlines cover three kinds only (J09 partial): records of the other nine kinds never appear on the deadline board even when they carry due dates.

No code defects were found in the slice during this refresh: the two defects recorded by the former text (403 sign-in copy, page-1-only lists) are fixed in live code as shown in §7.1/§7.3, and missing-kind coverage is closed except as listed above. Nothing was fixed here (docs-only task).

### 7.6 Test evidence (verbatim)

Command (Foundation container `erpx-foundation-checkout-arch-rust1991-workspace-1`, `DOCKER_CONTEXT=colima-erpx-foundation`, `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`):

```text
cargo test --locked -p erpx-legal-product-ui --test screen_tests
```

Result (compile time includes waiting on the shared build lock; only the `screen_tests` target was run):

```text
    Finished `test` profile [unoptimized] target(s) in 11m 16s
     Running tests/screen_tests.rs (target/debug/deps/screen_tests-f1cd5cdf6a6c3294)

running 85 tests
test can_edit_false_blocks_all_commands_without_post ... ok
test can_hold_false_blocks_hold_without_post ... ok
test can_edit_false_blocks_link_without_post ... ok
test can_edit_false_blocks_doc_without_post ... ok
test css_fallbacks_match_canonical_horizon_pulse_tokens ... ok
test command_keys_are_fresh_and_fail_closed ... ok
test doc_keys_are_fresh_and_fail_closed ... ok
test empty_pages_have_no_rows ... ok
test hold_keys_are_fresh_and_fail_closed ... ok
test home_board_covers_every_kind ... ok
test http_assign_exact_forbidden_and_server_validation ... ok
test http_assign_exact_request_and_receipt ... ok
test http_assign_exact_result_unknown_and_unexpected_lock ... ok
test error_lines_and_retry_flags ... ok
test doc_name_and_text_bounds ... ok
test http_assign_exact_validation_stays_local ... ok
test http_by_id_detail_is_not_bounded_list ... ok
test http_assign_kind_validation_stays_local ... ok
test http_command_carries_context_and_key ... ok
test http_assign_kind_facts_then_post_round_trip ... ok
test http_comment_exact_request_and_receipt ... ok
test http_comment_exact_forbidden_and_server_validation ... ok
test http_comment_exact_result_unknown_and_unexpected_lock ... ok
test http_comment_exact_validation_stays_local ... ok
test http_comment_kind_validation_stays_local ... ok
test http_context_department_present_and_absent_without_context ... ok
test http_doc_exact_forbidden_and_server_validation ... ok
test http_doc_exact_result_unknown_and_unexpected_lock ... ok
test http_doc_exact_validation_stays_local ... ok
test http_doc_kind_facts_then_post_round_trip ... ok
test http_doc_unexpected_receipt_is_unavailable ... ok
test http_doc_exact_request_and_receipt ... ok
test http_filtered_contracts_use_server_state ... ok
test http_get_contract_kind_mismatch_is_none ... ok
test http_comment_kind_facts_then_post_round_trip ... ok
test http_get_denied_and_transport_stay_errors ... ok
test http_facts_every_kind_by_id_and_errors ... ok
test http_get_every_kind_by_id_and_errors ... ok
test http_get_generic_not_found_is_error_not_none ... ok
test http_get_malformed_item_is_unavailable_not_none ... ok
test http_get_missing_item_is_unavailable_not_none ... ok
test http_get_missing_collections_is_unavailable_not_zero ... ok
test http_hold_exact_forbidden_and_server_validation ... ok
test http_get_request_parse_detail ... ok
test http_hold_exact_request_and_receipt ... ok
test http_hold_exact_validation_stays_local ... ok
test http_kind_read_validation_stays_local ... ok
test http_link_exact_forbidden_and_server_validation ... ok
test http_hold_kind_facts_then_post_round_trip ... ok
test http_link_exact_request_and_receipt ... ok
test http_link_exact_validation_stays_local ... ok
test http_link_kind_facts_then_post_round_trip ... ok
test http_link_unexpected_receipt_is_unavailable ... ok
test http_list_contracts_parse_page ... ok
test http_link_exact_result_unknown_and_unexpected_lock ... ok
test http_hold_unexpected_receipt_is_unavailable ... ok
test http_list_malformed_rows_are_unavailable ... ok
test http_list_missing_records_is_unavailable_not_empty ... ok
test http_list_requests_request_shape ... ok
test http_list_missing_scalars_is_unavailable_not_defaulted ... ok
test http_not_found_detail_is_none ... ok
test http_transition_exact_result_unknown_and_unexpected_lock ... ok
test http_transition_exact_validation_stays_local ... ok
test http_transition_exact_forbidden_and_server_validation ... ok
test http_transition_kind_facts_then_post_round_trip ... ok
test http_list_every_kind_request_shape ... ok
test http_unavailable_on_transport_and_server_errors ... ok
test http_validation_errors_stay_local ... ok
test link_keys_are_fresh_and_fail_closed ... ok
test http_transition_kind_validation_stays_local ... ok
test link_relations_and_target_bounds ... ok
test http_unauthorized_maps_to_error ... ok
test mock_contract_list_then_by_id_record ... ok
test mock_default_comment_fails_closed ... ok
test mock_default_doc_fails_closed ... ok
test mock_default_assign_fails_closed ... ok
test mock_default_link_fails_closed ... ok
test mock_default_transition_fails_closed ... ok
test mock_failure_surfaces_error ... ok
test mock_request_list_then_by_id_record ... ok
test mock_default_hold_fails_closed ... ok
test text_bounds_use_unicode_scalars_not_bytes ... ok
test non_draft_blocks_doc_without_post ... ok
test state_bounds_use_unicode_scalars_not_bytes ... ok

test result: ok. 85 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
```

The launcher unit tests in `apps/launcher/src/legal.rs` (screen keys/labels, record lookup readiness) and the Shell `legal_active` tests in `platform/ui/src/foundation.rs` were inspected but not executed in this run; no count is claimed for them here.

### 7.7 Recommendation

**GO for release review of the pattern slice; NO-GO for Legal family release or certification.** The slice now proves a complete generic record pattern at the port layer — all 12 kinds, filtered contract lists, paging, distinct 401/403 handling, and six facts-gated write commands with fail-closed defaults — and is a sound template for the remaining surfaces. Blockers before family release: execute the live server/PostgreSQL round trip for reads and writes (allowed, denied, and other-holding cases; replay and stale-version refusals); produce rendered-DOM evidence (Blitz and Web, narrow/medium/wide, keyboard and reduced motion); decide the portal scope for J28–J30 explicitly; add citations, the five tools, mine, entry/shell screens, pane/section variants, and create-record commands; and bring the Shell panel to parity with the standalone tabs. Until the live round trip and rendered proof exist, no Legal journey may be retired on this evidence.


## 2026-12-17 lead acceptance update

REV-LEGAL-04 fixed token, motion, and focus gaps (committed 25ae74a3ce) and REV-LEGAL-05 independently passed every acceptance criterion at the port and screen layer: 27 passed, 0 failed (erpx-legal-product-ui, container, CARGO_BUILD_JOBS=2). P05-LEGAL-04 (Verify correctness) is therefore done for the implemented slice. P05-LEGAL-05 stays in review: the blockers above (remaining kinds, portal scope decision, page-2+ navigation, live server/PostgreSQL round trip) remain open and no write-path claim is made.

Container verification: 35 passed, 0 failed across 3 targets.

### 7.8 Verification refresh — executed evidence only (2026-12-18, second refresh)

This subsection supersedes the count and wiring claims in §7.1, §7.2, §7.6, the 2026-12-17 update, and the first §7.8 refresh above where they conflict. Every count below comes from an executed container run recorded in `.scratch/dev/managed-fleet/logs/` (receipts in `.scratch/dev/managed-fleet/receipts/`); anything inspected but not executed is marked PENDING with the exact missing lane or command. This lane ran no cargo, docker, or build. Checkout HEAD `0cf0ba8da6a53b6fc1b61956082c04e3669c0b2c` equals `origin/codex/erpx-dioxus-foundation` at refresh time (verified by `git ls-remote`). Latest pushed commits, both verified ancestors of HEAD by `git merge-base --is-ancestor`: internal Legal `a4dbf7179b624a0362e4bce666157a4ee377fae6` (2026-12-18, "legal ui: journey implementation [skip ci]", `git log -- products/legal`) and legal-portal `4d590801d8720732ff0dd4a3b8f553745a551464` (2026-12-18, "legal-portal ui: dioxus updates [skip ci]", `git log -- products/legal-portal`). The newest internal run (`IMPL-LEGAL-JOURNEY-66.log`, § below) executed against uncommitted working-tree changes in `products/legal/ui/src` (`register_law_source_*` is present in the worktree and absent at HEAD); its counts are cited as executed, and committing that code remains a lead step.

| Leg | Verdict | Executed evidence | Missing lane / command |
| --- | --- | --- | --- |
| Screen tests, `erpx-legal-product-ui --test screen_tests` | EXECUTED GREEN — 145 passed, 0 failed | `IMPL-LEGAL-JOURNEY-66.log` (newest full-crate run); corroborated by `FIX-LEGAL-REV-46.log`, `VFY-LEGAL-CRATE-46.log`, `IMPL-LEGAL-JOURNEY-54.log`, `IMPL-LEGAL-JOURNEY-56.log`, `IMPL-LEGAL-JOURNEY-61.log` (145 in each) | none for this target |
| Rendered tests (internal Legal), `--test rendered_tests` (VirtualDom, fake port) | EXECUTED GREEN — 35 passed, 0 failed | same runs as above (35 in each, including `IMPL-LEGAL-JOURNEY-66.log`) | Browser-level proof still missing: no Blitz/Web render, keyboard, viewport, or reduced-motion run exists; Thailand, Releases, and create still lack rendered tests (`IMPL-LEGAL-JOURNEY-54.log`) |
| Lib unit tests (internal Legal), `--lib` | EXECUTED GREEN — newest run 57 passed, 237 total | `IMPL-LEGAL-JOURNEY-66.log`: `57 lib + 35 rendered + 145 screen = 237 passed, 0 failed`, including 6 new law-source tests; this supersedes the 51 lib / 231 total in `IMPL-LEGAL-JOURNEY-61.log`. Executed against uncommitted worktree code (see intro), not yet in `a4dbf7179b` | Lead commits the `products/legal/ui/src` worktree changes, then reruns `cargo test --locked -p erpx-legal-product-ui` in the Foundation container |
| Screen/rendered/lib tests (legal-portal), `erpx-legal-portal-product-ui` | EXECUTED GREEN — 55 screen, 22 rendered, 4 lib | `IMPL-LEGALPORTAL-JOURNEY-53.log` (15:32, newest executed portal run): screen 55 passed, rendered 22 passed, lib 4 passed; log states the lead integrated the work as `4d590801d8`. This supersedes the earlier screen-only 52 in `VFY-LPORTAL-RENDER-46.log` / `IMPL-LEGALPORTAL-JOURNEY7-47.log`, whose rendered attempts never reached the tests (build lock) | Browser-level proof and host mounting still missing (see Shell leg below); static findings in `REV-LPORTAL-55.log` (no cargo run: enroll/preference idempotency-key clearing, continue-target share binding, dot-segment share ids) remain unfixed in that log |
| Server lib tests, `erpx-legal-server --lib` | PENDING — last executed run was red, fix committed, rerun not executed | `INT-LEGAL-14.log` and `VFYS-LEGAL-05.log`: 576 passed, 1 failed, 1 ignored; failure `catchall_paths_parse_to_the_ported_reads`. Fix `6d3f1da1dcfb8035d087d244680abc9ecbf8fb90` committed after those runs; the post-fix rerun `VFYS-LEGAL-SRV-46.log` never finished, so no green server-lib count may be claimed | `cargo test --locked -p erpx-legal-server --lib` in the Foundation container |
| Live PostgreSQL HTTP round trip, internal Legal (allowed, denied, replay) | PENDING — pilot coded, never executed | `IMPL-LEGAL-LIVE-20.log`: `tests/integration/legal/rust-legal-http-postgres.test.rs` created over a real TCP listener with leased Postgres, but the focused cargo run stayed queued on the shared target lock and never finished; no `RUN-LEGAL` receipt exists. `REV-SRV-LEGAL-51.log` is a static-only review (no tests run) reporting Critical header-trust findings on mounted native routers — inspected risk, not executed proof either way | Lead registers the `legal_http_postgres` test target in the shared composition manifest, then runs it with `ERPX_TEST_ADMIN_URL` set in the Foundation container |
| Live PostgreSQL / gateway round trip, legal-portal | PENDING — no executed run | `IMPL-LEGALPORTAL-JOURNEY-53.log`: "No live gateway/Postgres round-trip was run (focused crate tests only, per grant)"; `IMPL-LEGALPORTAL-JOURNEY6-45.log` likewise records live-server proof as a remaining gap | Run the legal-portal crate against the live gateway/Postgres with `ERPX_TEST_ADMIN_URL` set in the Foundation container (exact target to be registered by the lead) |
| Shell wiring, internal Legal, `platform/ui/src/foundation.rs` at HEAD | WIRED at HEAD (inspected); executed compile/test PENDING | Committed HEAD read (`git show HEAD:platform/ui/src/foundation.rs`; worktree file is dirty, so HEAD line numbers are used): `legal_active` gate (line 503), `live_legal_port()` (line 6075), `LegalScreen` enum with 16 destinations (line 6112), 19 view wrappers `LegalHomeView`…`LegalKindRecordView` (lines 6147–6237), navigated `LegalPanel` (line 6242), tests `legal_id_trims_and_rejects_blank_control_or_overlong_text` (line 6137) and `legal_active_*` (lines 10890, 10903). This supersedes §7.1's three-screen Shell text. Only executed attempt, `IMPL-SHELL-LEGAL-11.log`, failed compiling the `erpx-pms-product-ui` dependency before `erpx-ui` was reached; no later green `erpx-ui` run exists in the legal logs | `cargo test --locked -p erpx-ui` in the Foundation container |
| Shell wiring, legal-portal, `platform/ui/src/foundation.rs` at HEAD | WIRED at HEAD (inspected); executed compile/test PENDING — supersedes the former "no legal-portal mount at HEAD" text in this row | Lead ruling (fleet594legaldocs, HEAD `dd9dec00e1`): HEAD lines (verified by `git show HEAD:…`) — `legal_portal_active` gate (line 538), `live_legal_portal_port()` (line 9687), `LegalPortalScreen` enum Home/Continue/Enroll (line 9967), `LegalPortalPanel` (line 10001) over `LegalPortalHomeView`/`LegalPortalContinueView`/`LegalPortalEnrollView`, mount `if legal_portal_on { LegalPortalPanel … }` (lines 19945–19946), `legal_portal_active_*` test (line 21414). `Screen::LegalPortal` in the ruling names this panel/screen set; the crate's `LegalPortalEntry`/`LegalPortalLaunch` screens (`products/legal-portal/ui-dioxus/src/screens.rs`) are not the mounted Shell views. Worktree `foundation.rs` carries unrelated CRM-rebind WIP that shifts later lines; HEAD numbers are used here, as in the internal row above | `cargo test --locked -p erpx-ui` in the Foundation container; live gateway/PostgreSQL portal round trip remains PENDING (see row above) |
| Launcher standalone tests, `apps/launcher/src/legal.rs` | PENDING — inspected only, no executed count | `REV2-LEGAL-25.log` and `DOC-LEGAL-S7-43.log` inspected the 7-tab `LegalStandalone` wiring; no legal log records an executed launcher test run (static inventory only) | `cargo test --locked -p erpx-launcher` legal tests in the Foundation container |
| Journey coverage correction (§7.2) | §7.2 "absent" verdicts superseded at port/screen level only | Internal crate: Mine, Citations, Knowledge, Laws, Thailand, Reports, Releases, and create surfaces exist (`IMPL-LEGAL-JOURNEY-54.log`, `IMPL-LEGAL-JOURNEY-56.log` revision.create, `IMPL-LEGAL-JOURNEY-61.log` retention); the Laws write side (`register_law_source_*`) exists only in the uncommitted worktree run `IMPL-LEGAL-JOURNEY-66.log`; `LegalHome` still lacks board entries for Knowledge, Thailand, and Releases. Legal-portal crate: J28 entry/launch screens and validator exist (`IMPL-LEGALPORTAL-JOURNEY-53.log`, integrated in `4d590801d8`), but live round trip and the `REV-LPORTAL-55.log` findings remain open; Shell mounting is WIRED at HEAD (see the row above) and J28–J30 are IN scope for `P05-LEGAL` by lead ruling at HEAD `dd9dec00e1` (end-of-file update) | Commit the JOURNEY-66 worktree code; mount portal entry/launch; rendered tests for Thailand/Releases/create; live round trips above; explicit J28–J30 disposition. No journey is retired on fake-port evidence alone |

Net state: both product crates are executed-green at screen/rendered/lib level (internal Legal newest 57+35+145=237, on uncommitted worktree code; legal-portal 55+22+4, integrated in `4d590801d8`). The server lib, both live Postgres legs, the Shell `erpx-ui` compile/test (which also covers the now-WIRED-at-HEAD legal-portal Shell mount, inspected only), and the launcher test legs remain PENDING for the exact commands above. Family release stays NO-GO until those legs execute.

### -04 Verify correctness evidence (lane 257, 2026-12-19)

Harness-B style lane topology (exact-pid teardown verified; baseline pids unchanged). PASS: health 480; stamped API 12 kinds + Mine/Knowledge/Laws/Reports 200-empty; bogus record/citation 404; standalone `?product=legal` all 7 tabs; denied leg (fresh profile) API 401 everywhere + UI sign-in blocks, no leak; sanctioned write PASS (Shell start-page preference set to Legal via UI, re-read `sectionId:"legal"`); Shell 16 tiles 15/16 (one labelled harness seeding). BLOCKED legs are binary skew, not findings: HEAD production-api rebuild currently fails `E0616 field finance_journal_reads is private` in lane 233's in-flight `private_development_api.rs` edits — lane ran the Dec-18 server binary with HEAD+WIP UI bundle (wasm `12b8e7c8…`); Shell bootstrap 409 `COMPANY_REQUIRED` without `x-erpx-requested-company` and Releases UI `missing data envelope` x2 (unwrapped Dec-18 vs HEAD `{data,context}` wrap) both need re-run once a HEAD server binary compiles. Not attempted: Legal Create submission, Thailand preview/commit. Evidence: `.scratch/dev/ember-native/lane257/REPORT.md` (84 logs, 38 screenshots).

## Release review submission pack (P05-LEGAL-05, lane 330, 2026-12-19)

Submission pack assembled docs-only (lane 330; no code, no new test claims) for `P05-LEGAL-05` ("Submit for release review") on `codex/erpx-dioxus-foundation`, checkout HEAD `3a6a6ab39c` at assembly. It appends to §7, §7.8, and the lane 257 `-04` evidence above and supersedes them only where they predate the lane 257 receipt and the lane 296 standalone gate landing; §7's journey-to-evidence table, allowed/denied roles, data round-trip statement, and earlier counts keep their recorded scope and lanes, and no locked number in §7 may be quoted without its lane and SHA. Submission for review is not certification and not release authorization (§7.7): anything marked unproven, blocked, or pending below is unproven/blocked/pending for the reviewer. Queue at assembly (read, not edited): `P05-LEGAL-01` done, `-02` review (integrated), `-03` review (integrated), `-04` review, `-05` review.

### `-02`/`-03`/`-04` verdicts packed (recorded evidence only)

| Task | Recorded verdict | Lane / commit pointers |
| --- | --- | --- |
| `-02` Standalone use | Review, integrated (queue). Standalone fail-closed gate landed in lane 296 (sign-in card before any Legal fetch, four context stamps on the signed-in path; launcher legal tests executed 7 passed, 0 failed). Live standalone drive PASS in lane 257 (`?product=legal`, all 7 tabs rendering empty/form states, no `holding slug is required`; bogus record lands on not-found). | Gate `fb2fffc352`; `.scratch/dev/ember-native/lane296/REPORT.md`; `.scratch/dev/ember-native/lane257/REPORT.md` |
| `-03` Open in ERPX (Shell integration) | Review, integrated (queue). Shell destination committed behind `legal_active`; §7.8 records the mounted wiring at HEAD (16 destinations, 19 view wrappers, `live_legal_port()`) by inspection. Live Shell drive PASS with seeding caveat in lane 257 (held context, 15/16 tiles render; Releases BLOCKED on binary skew; unseeded bootstrap BLOCKED). Executed `erpx-ui` Shell test still PENDING per §7.8 (`IMPL-SHELL-LEGAL-11` failed compiling the `erpx-pms-product-ui` dependency before `erpx-ui` was reached). | `4a9685db0d`; §7.8 Shell rows; `.scratch/dev/ember-native/lane257/REPORT.md` |
| `-04` Verify correctness | PASS legs in lane 257: health 480 sustained; stamped API 12 kinds + Mine/Knowledge/Laws/Reports 200-empty (`can_edit:true`); bogus record/citation 404 `LEGAL_NOT_FOUND`; standalone 7 tabs PASS; denied leg API 401 everywhere + UI sign-in blocks, no leak; sanctioned write PASS (Shell start-page preference set to Legal via UI, re-read `sectionId:"legal"`); Shell 16 tiles 15/16. BLOCKED legs are binary skew, not findings (residuals below), and Create/Thailand submission legs were not attempted. | Lane 257 at HEAD `148c38b085`; receipt recorded in `d81e1016ce`; `.scratch/dev/ember-native/lane257/REPORT.md` |

Supporting crate evidence already recorded in §7.8 (not re-run in this lane, counts bound to their lane/SHA): internal Legal newest executed run 57 lib + 35 rendered + 145 screen = 237 passed (`IMPL-LEGAL-JOURNEY-66`, against uncommitted worktree code; integrated internal commit `a4dbf7179b`), and legal-portal 55 screen + 22 rendered + 4 lib (`IMPL-LEGALPORTAL-JOURNEY-53`, integrated in `4d590801d8`). The earlier `REV-LEGAL-04` fix (`25ae74a3ce`) and `REV-LEGAL-05` 27-passed acceptance describe the superseded slice per §7.8 and are not cited as current counts here.

### Known residuals (not closed by this pack)

1. **Binary skew blocks a HEAD-binary verdict (lane 257, verbatim substance).** "HEAD production-api rebuild currently fails `E0616 field finance_journal_reads is private` in lane 233's in-flight `private_development_api.rs` edits"; the lane ran the Dec-18 server binary with the HEAD+WIP UI bundle (wasm `12b8e7c8…`). The Shell bootstrap 409 `COMPANY_REQUIRED` without `x-erpx-requested-company` and the Releases UI `missing data envelope` x2 (unwrapped Dec-18 vs HEAD `{data,context}` wrap) "both need re-run once a HEAD server binary compiles" (lane 257 summary, recorded above).
2. **Not-attempted legs (lane 257 blocker 5).** Legal record Create submission, Thailand preview/commit POSTs, and the Kinds generic-kind UI switch (driver label miss) were not attempted; no seeded Legal record row existed, so "record-found detail paths are therefore API-contract + not-found proven only, not live-row proven." Observed `enabled:false, can_edit:true, can_hold:false` on every list response is recorded as a product question for the lead, "not assumed a defect" (lane 257).
3. **Still pending from §7.8, not superseded by lanes 257/296:** server lib rerun after fix `6d3f1da1dc` (last executed run 576 passed, 1 failed `catchall_paths_parse_to_the_ported_reads`, 1 ignored; post-fix rerun never finished); both live PostgreSQL round trips (internal pilot coded, never executed; legal-portal none executed); legal-portal Shell mount executed proof (mount is WIRED at HEAD `dd9dec00e1` per the lead-ruling update at the end of this file — inspected, not yet executed); executed `erpx-ui` compile/test; and browser-level proof (no Blitz/Web render, keyboard, viewport, or reduced-motion run). J28–J30 portal include/exclude is decided IN scope for `P05-LEGAL` by that ruling (§7.8 journey correction row, as updated).
4. **Tier-2 acceptance stays at the P08 gate per the two-tier policy.** This pack does not claim tier-2 done. Per §7.7, readiness and approval are recorded separately and release authorization is never inferred from submission.

### Recommendation: go / no-go for release review

**GO to release review. NO-GO for release of the Legal product, for route retirement, and for any certification claim.**

Grounds, strictly from the records above: `-02` and `-03` are integrated, the lane 296 standalone gate has landed committed, and `-04` passed its live health, stamped-API, standalone, denied, sanctioned-write, and 15/16 Shell legs — enough to submit the slice for release review. The binary-skew BLOCKED legs, not-attempted Create/Thailand legs, tier-2 acceptance held at the P08 gate, and the pending executions in residual 3 keep Legal itself out of release and keep every legacy Legal route retained (§7.7). Reviewer next action: land a compiling HEAD production-api binary, rerun the skew-blocked Shell bootstrap and Releases legs plus the §7.8 pending commands, and confirm residuals 1–3 before any readiness status changes.

## Lead ruling update — portal J28–J30 IN scope, mounted at HEAD (fleet594/630 docs, HEAD `dd9dec00e1`)

Docs-only lane (no code, board, or commit by this lane). This update is the one promised in §2 Gaps ("Lead ruling (fleet594legaldocs, HEAD `dd9dec00e1`)") and supersedes, for the portal only: the §7.2 J28–J30 "absent" rows read as family verdicts (they remain accurate for the internal crate `erpx-legal-product-ui`, which still has no portal surface); the §7.5 "Portal scope (J28–J30) is still undecided" bullet; the §7.7 "decide the portal scope for J28–J30 explicitly" blocker; and the former §7.8 Shell-wiring row text "no legal-portal mount at HEAD" (row corrected in place above).

**Ruling: J28–J30 are IN scope for `P05-LEGAL` and mounted at HEAD `dd9dec00e1`.** Inspected at HEAD (`git show HEAD:platform/ui/src/foundation.rs`): `legal_portal_active` gate (line 538), `legal_portal_port` signal from `live_legal_portal_port()` (lines 19133, 9687), `legal_portal_on` (line 19481), `LegalPortalScreen` Home/Continue/Enroll (line 9967), `LegalPortalPanel` (line 10001) rendering `LegalPortalHomeView`/`LegalPortalContinueView`/`LegalPortalEnrollView` (lines 9986–9998), mount `if legal_portal_on { LegalPortalPanel … }` (lines 19945–19946), and the `legal_portal_active_*` test (line 21414). The ruling's `Screen::LegalPortal` names this panel/screen set. The portal crate's `LegalPortalEntry`/`LegalPortalLaunch` screens exist (`products/legal-portal/ui-dioxus/src/screens.rs:1162,1178`) but are not the views the Shell panel mounts; J28 entry/launch is therefore present in the crate and reachable in Shell only as the panel's Home entry, not as mounted Entry/Launch screens.

Not closed by this ruling: executed `erpx-ui` compile/test for the mount, the live gateway/PostgreSQL legal-portal round trip, browser-level proof, and the `REV-LPORTAL-55.log` static findings all remain PENDING exactly as recorded in §7.8. No journey is retired on inspected wiring alone, and family release stays NO-GO per §7.7 and the pack recommendation above.

#### Rebuilt-bundle browser drive (lane 535, 2026-12-21)

Lane 535 drove Legal on the lane 524 bundles: Shell tile and standalone home PASS with data (`legal/records` `200`, live row "Verification — fictional legal request" renders; Matters/Contracts honest-empty `200`), signed-out denied with zero `legal/*` calls, 0 pageerrors. Legal Portal tile remains absent from the Shell Legal section (lead to name the J28–J30 entry). `-04` witnessed: Shell + standalone allowed reads (J10 live row, J12/J11 lists) and signed-out denied. Still owed: remaining kinds/detail journeys, writes + replay, denied matrix, portal J28–J30, Blitz/widths, PG round trip. Evidence: `.scratch/dev/ember-native/lane535/REPORT.md`.

#### Write round-trip for kind=request (lane 583, 2026-12-21)

Lane 583 proved the J10 write family end-to-end via the real UI on live dev: create Request `200` (v1) → independent re-read PASS → transition to `review` `200` (v2) → same-key replays PASS (no duplicate) → stale `expectedVersion` refused `409 LEGAL_VERSION_CONFLICT`. `-04` witnessed now includes the full request-kind write round-trip; the other 11 kinds, portal J28–J30 (needs post-576 bundle), and the denied matrix remain owed. Evidence: `.scratch/dev/ember-native/lane583/REPORT.md`.
## P05-LEGAL-02 standalone evidence refresh (evidence577)

Evidence refresh for P05-LEGAL-02 at HEAD 546ce93270e5a2faeba2d95060724414f94755bc. Doc base SHA-256 e732d48cc70a872d766e703cb137578c80c2face15cc73c9eb9784d3b8451cdb (blob 8b0642e44efaefef458921b43f7fa7284f6f30ac). Live card snapshot reads Verification, implementation Implemented, verification In Review, checkpoints .01 to .04 unchecked. Results below come from executed candidate logs read against current test sources in this lane. Simulated legs drive the real port and screens over in-process test transports. Real legs run inside the cert candidate harness against leased PostgreSQL over a real TCP listener or direct owner calls. No leg is an authenticated standalone drive of the HEAD binary on a seeded holding, so this refresh closes no checkpoint.

| Checkpoint | Executed candidate result | What the source proves | Remaining gap |
| --- | --- | --- | --- |
| .01 tabs | review571 tabs log: 2 passed (missing_tabs_render_authorized_screens_behind_the_gate, standalone_tabs_render_their_product_screens) | Seven view functions rendered directly over the TabsFake in-memory port in apps/launcher/src/legal.rs tests; real screens, simulated port, no mount drive. HEAD holds the gate test only; the render test sits in live WIP and the cert candidate. | Authenticated standalone drive of each tab on a seeded holding |
| .02 Thailand | render572 screen log: 1 passed (http_thailand_preview_exact_commit_then_relist_counts_match, count 10 preview, 10 committed, 10 relist over a Pair stub) plus cert546 legal-owner571 log: 1 passed (thailand_pack_preview_commit_reread_counts_match on leased PostgreSQL with register re-read) | The port chain over canned replies proves count plumbing only; the owner leg proves draft persistence for 6 rule and 4 template rows. No ThailandList button click-through exists in either file. | Live ThailandList preview, commit and re-read through the component on a seeded holding |
| .03 matter create | render572 rendered log: kind_create_matter_create_then_v1_reread passed over a MatterStore stub plus cert546 test575 log: 1 passed (legal_http_round_trip_persists_document_and_rejects_denied_role, create HTTP 200 version 1, detail and list re-read, SQL rows, denied create refused with zero rows) | The UI leg is simulated persistence with state active; the server leg is a harness router over TCP and PostgreSQL with state draft and no UI. The HEAD http test lacks the matter block. | Standalone KindCreate submit against the HEAD binary on a seeded holding joining UI, HTTP 200 and re-read in one drive |
| .04 Releases | review571 release log: 2 passed (wrapped and plain bodies) repeated in render572 with no missing-envelope text over a WrappedReleases stub plus cert546 test576 log: 1 passed (release_read_seeded_allowed_denied_and_reread on PostgreSQL, allowed, denied roles, isolated foreign holding, identical re-read) | The render leg proves envelope tolerance into the real ReleasesList over a stub; the owner leg proves seeded authority without HTTP or render. The HEAD port auxiliary unwrap already tolerates the wrap. | HEAD binary HTTP replies rendered end to end on a seeded holding |

The lead still owes hash-gated reruns of the named tests on the integrated tree, the owner PostgreSQL commands with the test administrator URL set in the lead environment, and the four live drives: standalone tabs on a seeded holding, ThailandList preview-commit-reread through the component, standalone Create kind matter with HTTP 200 and independent version 1 re-read, and Releases rows rendered from served HEAD binary replies after the data-context wrap. Until those drives pass, every checkpoint stays open and family release stays NO-GO.

