# P07-MENU G9 independent review record

Filed by the lead from lane 193 (independent reviewer, read-only) at HEAD `f265204faf`. Verdict: sound, no blockers; accepted as the tier-1 independent-review leg for the G9 MenuEditor UI portion of P07-MENU. Follow-ups listed in the record are non-blocking.

# P07-MENU G9 MenuEditor UI — Independent Review Record

Subject: `products/agent/ui-dioxus` (`src/port.rs`, `src/screens.rs`, `src/lib.rs`) at commit `0c375518ba`, plus mounts in `apps/launcher/src/agent.rs` and `platform/ui/src/foundation.rs`.
Method: read-only static review against the server contracts in `modules/agent/server/src/adapters/supplementary_menu_http.rs`, `modules/agent/server/src/adapters/menu_generation_http.rs`, domain validation in `modules/agent/server/src/domain/supplementary_menu.rs` / `modules/agent/server/src/application/supplementary_menu.rs`, and composition/gateway wiring in `platform/composition/src/agent_supplementary_menu.rs`, `agent_menu_generation.rs`, `private_development_api.rs`. No files were changed and no tests were executed in this lane (read-only constraint); the "21 green" status is the landed commit's record, and the 21-test count was verified by inspection (13 in `port.rs`, 8 in `screens.rs`).

## Verdict summary

| Area | Verdict |
|---|---|
| 1. Transport and server contracts | Sound — minor findings (native-loopback Origin, header passthrough hardening) |
| 2. Client vs domain validation parity | Sound — intentional server-only checks, no client-trust violation |
| 3. Screens / editor flows | Sound — minor UX/state findings, no contract defects |
| 4. Mounts (standalone + Shell) | Sound — gateway-stamped context verified; fail-closed slug handling |
| 5. Tests (21) | Adequate for tier-1 with coverage gaps on two endpoints and the error matrix |

No blockers. No client-side authority over actor, company scope, publish permission, money-write, approved fields, or gate outcome was found. Server-side P07-MENU verdicts recorded elsewhere (for example the Unknown-impact completion question in `p07-review-evidence.md`) are out of scope here and unchanged by this review.

## 1. `HttpMenuEditorPort` transport and contracts — Sound

Routes, methods, and bodies match the server routers exactly:

| Client call | Wire request | Server handler |
|---|---|---|
| `generate` (`port.rs:1026-1036`) | POST `…/agent/supplementary-menus/generate` | `menu_generation_http.rs:302-305` |
| `publish_initial` (`port.rs:1038-1047`) | POST `…/publish-initial` | `supplementary_menu_http.rs:953-956` |
| `publish` (`port.rs:1049-1058`) | POST `…/publish` | `supplementary_menu_http.rs:957-960` |
| `pending_review` (`port.rs:1060-1068`) | GET `…/{menuId}/pending-review` | `supplementary_menu_http.rs:961-964` |
| `review_decision` (`port.rs:1070-1084`) | POST `…/{menuId}/pending-review/decisions` | `supplementary_menu_http.rs:973-976` |
| `submit` (`port.rs:1086-1100`) | POST `…/{menuId}/submissions` | `supplementary_menu_http.rs:977-980` |
| `list_submissions` (`port.rs:1102-1123`) | GET `…/{menuId}/submissions?version={n}` | `supplementary_menu_http.rs:977-980`, `parse_read_version` at `:1303-1327` |

Request shapes are closed on both sides. Client bodies contain exactly `{source, instruction, syntheticRowCount?}` (`port.rs:507-530`), `{draft, decision, versionInUse?}` (`port.rs:532-556`), `{decision, versionInUse}` (`port.rs:558-573`), and `{expectedVersion, values}` (`port.rs:575-596`); the server parsers reject any other key set (`menu_generation_http.rs:202-233`, `supplementary_menu_http.rs:494-524`, `:593-622`, `:913-932`) and reject query strings on POSTs (`menu_generation_http.rs:311-320`, `supplementary_menu_http.rs:990-1002`), which the client never sends. Decision vocabularies match: `DECISIONS`/`REVIEW_DECISIONS` (`port.rs:15-21`) equal `MenuHumanDecision` (`domain/menu_impact.rs:118-136`) and the server's review subset check (`supplementary_menu_http.rs:605-610`).

Transport details verified:

- Base/slug come from the mount-supplied `base_url`/`holding_slug` (`port.rs:692-705`); every call re-checks the slug (`port.rs:707-722`) with the same predicate the server uses for target registration (`supplementary_menu_http.rs:434-440`). Empty slug fails closed as `Invalid` before any network call.
- `send_headers` (`port.rs:733-754`) strips caller-supplied `Origin`, `Content-Type`, and `Idempotency-Key` (case-insensitive), re-derives Origin from the base (`origin_of_base`, `port.rs:663-683`, which rejects userinfo and malformed schemes), and defaults `Accept: application/json`. POSTs add JSON content type and a validated deterministic command key (`port.rs:776-782`, keys at `:598-619` via `platform/client/src/wire.rs:11-35`); GETs send neither, matching the server, which requires `CommandKey` only on POST handlers.
- Server target resolution requires `Host` + slug registration and exact Origin equality (`supplementary_menu_http.rs:475-492`, `menu_generation_http.rs:183-200`). The mounts supply `Host` (see §4); the browser path relies on the XHR-supplied Origin (base is empty on wasm, so no manual Origin is pushed) with credentials enabled (`platform/client/src/http.rs:60-84`).
- Responses are bounded at 1,000,000 bytes (`port.rs:756-761`) and must use the server's `{"data": {…}}` envelope (`port.rs:806-813`; server wraps at `menu_generation_http.rs:355`, `supplementary_menu_http.rs:1026,1057,1087-1090,1227,1294,1348`).
- Response parsers re-validate server payloads rather than trusting them: generated draft identity must match the source id/company and top-level funding/provider/model must equal provenance (`port.rs:833-871`); gate enums are closed lists (`port.rs:23-59` vs `domain/menu_impact.rs:5-60` and `application/supplementary_menu.rs:38-83`); submission receipts and rows are cross-checked against requested menu/version with duplicate-id and row-count guards (`port.rs:944-1023`). The 50-row client cap matches the server's `MENU_SUBMISSION_READ_LIMIT` (`application/supplementary_menu.rs:970,1029`).
- Error mapping (`port.rs:638-657`) mirrors the server status table (`supplementary_menu_http.rs:442-451`): 401→Unauthorized, 403→Forbidden, 404→NotFound, 409→Conflict, 400/422→Invalid, else Unavailable. Server `code`+`message` are preserved for 403/409/422 as `CODE: message`; 401/404 codes are deliberately collapsed into canned panel text, consistent with the server's anti-enumeration 404s (`MENU_NOT_VISIBLE`, `supplementary_menu_http.rs:275-281`).

Findings:

- **Medium (operational, shared pattern): native loopback Origin.** Origin is derived from the base URL (`port.rs:744-745`), but registered target origins are `https://{holding.host}` (`private_development_api.rs:10789-10793`) and the routers only accept https origins (`supplementary_menu_http.rs:416-432`). A native client configured with the default loopback base (`apps/launcher/src/select.rs:837`) therefore sends `Origin: http://127.0.0.1:3100` and receives 403 `ORIGIN_FORBIDDEN` on every call. The browser/https-base paths are unaffected. This pattern is shared with sibling ports; the lead should confirm the intended native topology (https base + Host header) in the smoke record.
- **Low: gate identity not cross-checked client-side.** `gate_of` (`port.rs:873-931`) does not verify `assessment.menuId`/`companyId`, and `pending_of` checks only `definition.id` (`port.rs:933-942`). Display-only risk since the server computes the gate; checking the assessment identity against the request would fail closed on a server bug.
- **Low: provenance fields partially unvalidated.** `snapshotId`/`revision`/`settingsVersion` are only presence-checked via deserialization (`port.rs:845-853`); negative revisions would be accepted and are display-inert.

## 2. Validation parity — Sound, with intentional asymmetry

Client `validate_definition` (`port.rs:387-482`) is a faithful copy of domain `MenuDefinition::validate` (`domain/supplementary_menu.rs:211-324`) for every check the client can legitimately perform. Constants and predicates are identical (`port.rs:11-71,325-385` vs `domain/supplementary_menu.rs:6-71`): bounded id/company/title, version ≥ 1, binding shape, core-reference rejection (`port.rs:353-355,405,431-433` vs domain `:61-63,231-233,260-262`), 1–100 fields, identifier + unique field names, labels, kind list (`port.rs:60,426-430` vs domain enum `:89-95`), distinct extension bindings, audience bounds/uniqueness, validation-rule bounds, and default-kind matching. `deny_unknown_fields` is present on both sides' definition types, and the empty-state→`draft` mapping (`port.rs:484-490`) mirrors the server's serde default (`domain/supplementary_menu.rs:196-197`).

| Check | Domain (`domain/supplementary_menu.rs`) | Client (`port.rs`) | Assessment |
|---|---|---|---|
| id/company/title bounded | `:215-222` | `:389-396` | Parity |
| version ≥ 1 | `:223-227` | `:397-401` | Parity |
| state draft/published | enum `:109-124` | `:402-404` | Parity (string + list vs enum) |
| collection binding shape / non-core | `:228-233` | `:405-407` | Parity (messages merged) |
| field count, name identifier + unique, label | `:234-254` | `:408-425` | Parity |
| kind supported | enum | `:426-430` | Parity |
| extension binding shape / non-core / distinct | `:255-270` | `:431-438` | Parity |
| **extension binding in approved set** | **`:263-265`** | **absent** | **Server-only by design (see below)** |
| audience ≤8, bounded, unique per list | `:271-290` | `:378-385,439-446` | Parity |
| validation bounds non-negative, not inverted | `:291-314` | `:447-472` | Parity |
| default matches kind | `:315-321` | `:473-479` | Parity |
| company == stamped context company | HTTP layer (`supplementary_menu_http.rs:556-558,572-574`; `menu_generation_http.rs:265-267`) | absent (no context on client) | Server-only, correct |
| money-write permission | HTTP layer (`supplementary_menu_http.rs:559-561,575-580`) | absent | Server-only, correct |

The approved-set check (`domain/supplementary_menu.rs:263-265`) cannot exist client-side: the approved set is server configuration scoped by `(holding_slug, company_id)` (`platform/composition/src/agent_supplementary_menu.rs:113-139`), and the client substitutes shape + distinct + non-core. This is correct — the server re-parses every definition with its approved set at generate/publish/review time (`application/supplementary_menu.rs:22-29`) and rejects unapproved bindings with 422. Two consequences are worth recording:

- **Low:** the client error copy says "distinct approved extension field" (`port.rs:436`) although approval is not (and cannot be) checked client-side. Rewording plus a pinning test that a well-shaped but unapproved binding passes the client and is rejected by the server would document the intentional asymmetry.
- Submission pre-validation (`port.rs:575-596`: object, ≤100 keys, identifier keys) is a subset of server-side `validate_menu_submission` (published-version match, known/permitted fields, types, required, money) — correct layering; the client never claims a submission is valid, only well-formed.

No client-trust violation was found. Bodies are closed and contain no actor, permission, funding, or gate claims (asserted in tests, §5); `companyId` inside the pasted/generated definition is treated by the server as an untrusted claim and compared to the stamped context. The client-sent `decision` and `versionInUse` are likewise re-derived server-side: actor and publish permission come from the gateway-stamped context (`supplementary_menu_http.rs:538-547`; `gate_menu_publish` checks permission/actor/identity at `application/supplementary_menu.rs:109-163`).

## 3. Screens and editor flows — Sound, minor UX findings

`MenuEditor` (`screens.rs:922-935`) composes three panels over the `MenuEditorPort` trait; the default trait implementations fail closed with `Unavailable` (`port.rs:255-323`), so an unbound mount shows an honest unavailable state rather than a fake editor.

- Definition editing is raw JSON paste for the source definition (`screens.rs:429-439`) plus read-only rendering of the generated draft's fields (`screens.rs:64-115,472-476`). There is no structured per-field editor and no way to edit the generated draft before publishing; the publish payload is the server-returned draft definition re-serialized (`screens.rs:350-356,385-391`), and the server enforces stored-draft/content-hash equality on the diff path (`application/supplementary_menu.rs:653-676`), so client-side tampering cannot bypass review. Scope limitation, not a defect.
- Generation flow: client-side readiness mirrors server bounds (instruction ≤4000, count 0–100; `screens.rs:157-189` vs `application/supplementary_menu.rs:473-474` and `domain/synthetic_rows.rs:135-137`), duplicate submits are guarded (`screens.rs:313-316`), and results/errors route through `problem` state (`screens.rs:262-279`). Funding/provider/model displayed come only from the response (`screens.rs:117-122`).
- Publish gate wiring is display-only: both publish buttons send `{draft, decision, versionInUse}` and render the returned gate line verbatim (`screens.rs:124-138,345-410,520-522`). The UI never interprets `allowed` itself and never enables follow-on actions based on the gate — correct.
- Pending review: load errors surface through `fail_block` with retry (`screens.rs:199-225,657-661`); the version field is synced once from `gate.published_version` (`screens.rs:547-552`), matching the server's identity-match rule.

Findings (all low):

- **Stale success state on rejection.** Error effects set `problem` but do not clear prior results: a failed re-generation leaves the previous draft publishable beside the error (`screens.rs:274-277`), a failed publish leaves the previous gate displayed (`:307-310`), a failed review decision leaves the previous `decided` gate (`:579-583`), and submission errors retain prior receipt/rows (`:745-777`). Recommend clearing the retained result when a new intent is submitted (generate already clears `gate` at `:340` but not `generated`).
- **Publish callbacks lack the in-flight guard** used by generate/submit/list (`screens.rs:345-410` vs `:314,779,821`); buttons rely on `pub_busy` derived from resource state. Narrow synchronous window plus deterministic idempotency keys and full server re-validation keep this cosmetic.
- **Initial-publish decision options are mostly dead.** The shared decision select (`screens.rs:484-486`) offers `pending`/`sent-for-review`/`publish-denied` for "Publish initially", but the server rejects everything except `publish-approved` there with 403 (`application/supplementary_menu.rs:773-802`). Only approved can succeed on the initial path.
- **Version default after generation is `provenance.source_version`** (`screens.rs:264`), not the published version the diff-path gate checks (`application/supplementary_menu.rs:97-100`). It is ignored for initial publish (gate records version 0, `:818`) and often coincidentally correct, but otherwise yields a displayed identity-mismatch denial until the user edits the field. `PendingReviewPanel`'s sync from `published_version` (`screens.rs:550`) is the correct pattern.
- Retry affordance: `Unavailable` covers both transport failure and malformed-response contract mismatch (`port.rs:641,659-661`), and `retryable` (`screens.rs:57-62`) offers "Try again" for both; retrying a malformed response cannot help. The Unauthorized retry button in `fail_block` (`screens.rs:200-210`) likewise retries with the same expired session.
- After a successful review decision the pending definition/gate are not refreshed (`screens.rs:568-584`), so the panel shows the pre-decision gate alongside the new one until manual reload. Menu IDs and versions are free-typed (`screens.rs:640-647,862-882`) because the port exposes no published-menu discovery, although server routes for published list/single and submission export exist (`supplementary_menu_http.rs:965-984`) and are intentionally unused. Decision values are shown to users as raw kebab-case wire strings (`screens.rs:485,676`).

## 4. Mounts — Sound

Standalone: `AgentStandalone` (`apps/launcher/src/agent.rs:21-33`, dispatched at `apps/launcher/src/main.rs:251`) builds the port from `select::stand("AGENT")` — slug/base/headers from `ERPX_AGENT_*` settings or the wasm hostname map, cookie+host headers on native, empty headers on wasm (`apps/launcher/src/select.rs:809-863`) — with `live_transport()` (pinned native transport or browser XHR). The same slug value feeds both the port and the display string (`agent.rs:25,29`).

Shell: `live_agent_port` (`platform/ui/src/foundation.rs:15195-15227`) takes base/slug/transport from `live_config()` (`:2195-2218`), adds the session cookie and the trust-anchor `Host` header on native, and is constructed once via `use_signal` (`:15324`). The panel is entitlement-gated by `agent_active` (`:602-606`, mounted at `:16101-16103`), consistent with sibling panels.

Context-source finding (positive): neither mount sends `x-erpx-context-*` headers, and none are needed. For every supplementary-menu path the gateway's `supplementary_menu_gate` strips any client-supplied context headers and stamps verified ones from the session before the backend reads them (`private_development_api.rs:6459-6483` path gate, `:6518-6558` stamp, `:6564-6589` middleware, layered at `:18721-18735` and `:18821-18826`); the composition backend then derives actor/company/permissions/roles/approved-fields from those stamped headers (`agent_supplementary_menu.rs:30-41,439-458`; `agent_menu_generation.rs:262-285`). Without the gateway feature flag the backend receives no actor and fails closed with 401 — unavailable, never privileged. Client-supplied context headers would be removed by the gateway in any case.

Minor notes: on client-config error the Shell mount substitutes an empty slug with a blocked transport (`foundation.rs:15207-15212`), so the user sees "holding slug is required" instead of the configuration error — fail-closed but poorly diagnosed (low). The Shell display slug comes from inbox state (`foundation.rs:15671-15672,16102`) while the port slug comes from `live_config()`; both resolve the same configuration in practice, but the standalone mount's single-source pattern is cleaner (informational).

## 5. Tests — Adequate for tier-1, with gaps

Inventory (21): `port.rs` — closed/trimmed generate body with no claim leakage (`:1247`), instruction/count bounds (`:1280`), closed publish/review bodies incl. initial-vs-diff version rules (`:1322`), closed submission body (`:1408`), deterministic/separated idempotency keys (`:1443`), generate POST through a recording stub transport asserting URL/Origin/key and receipt cross-checks (`:1489`), 403 denial surfacing the real server code `MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED` (`:1526`), gate parsing + unknown-outcome rejection (`:1550`), pending-review GET parsing with no idempotency key (`:1585`), submission receipt + version-mismatch rejection (`:1603`), submission rows + version checks (`:1646`), core-binding/kind/duplicate rejection (`:1671`), default-port unavailable (2 of 7 methods sampled, `:1692`). `screens.rs` — error lines/retryability (`:987`), draft rows rendered only from returned fields with no fabricated claims (`:1003,1025`), funding/gate lines from responses (`:1049`), readiness/count/version bounds (`:1096,1111`), decision-option split (`:1126`), submission lines from rows only (`:1137`).

Strengths: exact key-set equality on every request body, no-claim-leakage assertions naming `actorId`/`companyId`/`hasPublishPermission`/`funding`, a real recording `Transport` fake (`port.rs:1146-1207`), and receipt cross-checks (funding≡provenance, version≡requested) exercised on both happy and mismatch paths.

Gaps (medium-low as a set; recommend for the next UI touch, not as a tier-1 blocker):

- No transport-level tests for `publish_initial` or `review_decision` (URL, method, key namespace verified here by code reading only; their body builders are tested).
- Error mapping is tested only for 403. 401/404/409/422/503, transport failure, oversize body, and malformed envelope paths in `fetch`/`data_of` have no direct test.
- Validation coverage is thin beyond core bindings: no cases for duplicate extension binding, duplicate/>8 audience tags, inverted/negative rule bounds, default-kind mismatch, bad identifier, empty/>100 fields, version 0, or bad state; and no pinning test for the intentional unapproved-binding asymmetry (§2).
- Header filtering (caller Origin/Content-Type/Idempotency-Key stripping, cookie/Host passthrough) and `check_slug` fail-closed behavior are untested.
- No component-level tests for the intent/effect state machines in `screens.rs` (consistent with sibling crates, but §3's stale-state findings are exactly the class this would catch).
- Response fixtures are hand-written JSON (`port.rs:1479,1484`) rather than server-serialized output; enum lists are duplicated constants. Drift fails closed (malformed→Unavailable), so this is a maintenance risk, not a safety one.

## Security notes

- No secrets in the crate: no hardcoded credentials, tokens, or endpoints; the session cookie is supplied by the existing mount plumbing (`ERPX_INBOX_COOKIE`, native only) and is skipped by the browser transport in favor of credentialed XHR (`platform/client/src/http.rs:71-73`). The port logs nothing; error text passed to the UI comes from server `code`/`message` fields whose menu-path messages are static literals, and transport error strings are the only non-server text that can reach the panel via `Unavailable` (`port.rs:641`, `screens.rs:52`) — worth keeping transport errors generic (low).
- No client-side authority: bodies are closed (above); actor, company, publish/money permissions, approved fields, and gate outcome are all derived server-side from gateway-stamped context and server configuration. The client cannot mint `publish-approved` effect without server-side permission + actor + identity match (`application/supplementary_menu.rs:138-153`).
- **Low hardening:** `send_headers` passes through caller-supplied `x-erpx-context-*` headers (`port.rs:733-743` filters only Origin/Content-Type/Idempotency-Key). No current mount supplies them and the gateway strips+restamps them for menu paths, so there is no live exposure; stripping them in the port would add defense-in-depth for any future non-gateway mount.
- Path safety: slug and menu IDs are percent-escaped (`port.rs:724-731,1063,1079,1095,1115`); response sizes are bounded; unknown response fields/enums fail closed. Panel rendering interpolates values as Dioxus text nodes (escaped), including submission values JSON (`screens.rs:912-917`).

## Residual risks

1. Native-loopback Origin mismatch (§1) may make the standalone native editor unusable against a loopback base; confirm topology in smoke evidence.
2. Duplicated ward vocabularies (gate reasons, impact reasons, decisions, limits) between client and server can drift; failure mode is fail-closed Unavailable, not unsafe acceptance.
3. Deterministic idempotency keys are body-derived with no actor/session component (menu-scoped for review/submit only, `port.rs:598-619`); intentional identical re-submits reuse the key, consistent with the platform command-key pattern and server key recording.
4. Hand-written test fixtures may drift from server serialization without detection until a live call (§5).
5. The editor offers no published-menu discovery or structured field editing; operators must know menu IDs/versions and paste JSON. Acceptable for the G9 editor scope as landed.

## Recommendation on the tier-1 review leg (P07-MENU, G9 portion)

Accept this record as the independent review leg for the G9 MenuEditor UI portion (`products/agent/ui-dioxus` plus its two mounts). The transport contracts, validation layering, and no-client-authority property all hold under code inspection, and every finding above is low severity except the operational native-Origin note and the test-coverage gaps, neither of which blocks tier-1. Requested follow-ups for the next UI touch (non-blocking): transport tests for `publish_initial`/`review_decision` and the error matrix; a pinning test + copy fix for the unapproved-binding asymmetry; clearing stale results on new intents in `screens.rs`; stripping `x-erpx-context-*` in `send_headers`. The lead should ensure the focused crate test run is evidenced at integration, since this read-only lane verified the 21 tests by inspection only and did not execute them.