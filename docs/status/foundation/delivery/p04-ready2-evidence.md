# P04-READY follow-up evidence lane: every FAIL/UNVERIFIED criterion and its exact next proof

Lane: `P04-READY` follow-up, evidence only. No code, queue, shared manifest, or Git state was changed by this lane; the only file written is this one. Sources read first: [GOAL.md](../../../../GOAL.md), [AGENTS.md](../../../../AGENTS.md), and [p04-ready-evidence.md](p04-ready-evidence.md) (HEAD `6777bc0fd500ca4a67e1f903b378ca71992503be` at its container receipts, dirty tree snapshotted as recorded there). Criterion numbering and verdicts below are inherited unchanged from that file: **2 PASS, 1 FAIL, 8 UNVERIFIED of C1–C11**. This lane ran no Cargo command and claims no new receipt; it derives, per still-open criterion, the exact next proof that settlement requires and the lane type that owns it.

## Summary

| # | Criterion | Verdict in source | Exact next proof (short form) | Owner lane type |
| --- | --- | --- | --- | --- |
| G0 | Composition build gate (blocks C1, C9, C11) | build FAIL (receipts 5–7) | `erpx-platform-composition` lib + `erpx-server` bin compile `--locked`; `first_admin_local`/`lan_`/`local_` tests execute | implementation |
| C1 | First administrator bootstrap | UNVERIFIED | G0, then guard tests run, then development-shape leased CLI run (create / second-create / pre-existing-admin / missing-password / relative-path) | implementation → verification |
| C4 | Offline expiry | UNVERIFIED | Leased PostgreSQL expiry rerun, then true stop-server row on a real build | verification |
| C5 | Role Tiles + Inbox start page | UNVERIFIED | Real-build role matrix (holding-admin, company-admin, denied-area) on Blitz, DOM, native, with an opened product destination | verification |
| C6 | User-choice start pages | UNVERIFIED | Save → quit → relaunch → chosen-section-first receipt on a real gateway/Blitz/native build | verification |
| C7 | Isolated window contexts | UNVERIFIED | Loopback slug derivation in code, then live two-window/two-company proof with differing deliveries | implementation → verification |
| C8 | Deep links | UNVERIFIED | Thai IME cell in a real browser; valid and denied `?task=` rows on the real `/blitz/` and `/dom/` bundles | verification |
| C9 | macOS Local mode | UNVERIFIED | G0 + local tests run, then clean-Mac `--load` first-admin → sign-in → save → quit → relaunch → reopen round trip | implementation → verification |
| C10 | macOS Server mode | FAIL | Loopback slug + web-bundle mount in code, then native+web same-installation round trip and unsupported-schema refusal with zero acknowledged writes | implementation → verification |
| C11 | Free LAN sharing mode | UNVERIFIED | G0 + `lan_` tests run, then physical second-device pinned join; expiry, revocation, and LAN closure each deny the next request | implementation → verification (IPv6 disposition: review) |

Excluded from this list, per the source verdicts: **C2 (branch login) and C3 (organization login) are PASS** and are not FAIL/UNVERIFIED. Their recorded caveat — the PostgreSQL cases were not rerun in the evidence lane (receipt 10, no leased harness in the foundation compose service) — can be closed by the same leased-harness verification run named under C4 step 1.

Owner-type rubric. `implementation`: live code contradicts or lacks the required mechanism, so code must change before any proof can run. `verification`: mechanism present with passing sub-proofs, but a required runtime cell was never exercised; the next proof is running that cell and recording its observable outcome. `review`: a decision on recorded evidence, producing no code and no runtime cell. Every criterion also ends at the lead gate review (S10 in [p04-ready-plan.md](p04-ready-plan.md)) after its verification receipts return; that terminal review is not the owner type listed, because it cannot substitute for the missing proof.

## G0 — first unmet gate: composition does not compile

Verdict in source: build failure at receipts 5–7 — `error[E0432]: unresolved import erpx_identity_access_server::public::field_sharing::field_policy_not_effective`; `error[E0106]: missing lifetime specifier` at `platform/composition/src/pair_field_masking.rs:184` (present at committed HEAD `6777bc0f`, lines 179–184); second check `E0053` at `platform/composition/src/project_members.rs:122` and `platform/composition/src/project_read.rs:322`, `E0277` at `platform/composition/src/front_catchall.rs:582,594,610,626`, `E0308` mismatched types. The `erpx-server` binary hosting first-admin bootstrap (C1), Local mode (C9), and LAN sharing (C11) therefore could not be built or test-run in the evidence lane.

Exact next proof:

1. In the foundation container (`DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace`, working directory `/workspace/erpx`, `ERPX_BUN_BIN=/usr/local/bin/bun`, `CARGO_BUILD_JOBS=1`): `cargo check --locked -p erpx-platform-composition` finishes with 0 errors, for both the lib and the `erpx-server` bin under default features.
2. `cargo test --locked -p erpx-platform-composition --bin erpx-server first_admin_local`, then `lan_`, then `local_` each execute tests and report pass counts (not a build failure), so the C1/C9/C11 composition tests named below actually run.

Owner lane type: **implementation**. Precedes C1, C9, and C11 in dependency order; no later remainder for those criteria counts until it passes.

## C1 — First administrator bootstrap (UNVERIFIED)

Why still open in source: mechanism present (`FirstAdmin::create`, `PostgresFirstAdmin`, local guards `first_admin_local_password`/`_identity`/`_configuration`, `run_first_admin_local_file`), but the guard unit tests at `platform/composition/src/private_development_api.rs:30628,30644,30667,30682` never ran because the composition crate does not compile (G0), and the carried leased CLI receipt in [p04-login.md](p04-login.md) used the test-mode database shape only; its own text records the development-shape CLI run as still confirmatory.

Exact next proof:

1. G0 passes.
2. Guard tests run: `cargo test --locked -p erpx-platform-composition --bin erpx-server first_admin_local` passes every `first_admin_local_*` case (password, identity, configuration, file).
3. Development-shape CLI run against a leased development database (not test-mode shape): create succeeds with exit 0 and JSON user/assignment ids; second create refused exit 1 `FIRST_ADMIN_EXISTS` with row counts unchanged; create against a database pre-seeded with one `platform_admin` assignment refused exit 1 `FIRST_ADMIN_EXISTS` with no new user created; `ERPX_FIRST_ADMIN_PASSWORD` unset refused exit 1 `FIRST_ADMIN_PASSWORD_REQUIRED`; relative config path refused exit 1 `PRIVATE_ABSOLUTE_API_CONFIGURATION_REQUIRED`. Record ids only, never secrets; leased databases dropped afterwards with a remaining count of 0.

Owner lane type: **implementation** (G0 gate) **→ verification** (steps 2–3).

## C4 — Offline expiry (UNVERIFIED)

Why still open in source: server pure expiry passes now (receipt 2: `expired_selection_or_assignment_never_passes_at_login_time_checks`, `expired_login_session_is_refused_without_a_snapshot`); client recovery code present and 236 `erpx-ui` tests pass (receipt 3); but the PostgreSQL expiry case was not rerun (receipt 10) and no true stop-server row exists on a real build.

Exact next proof:

1. Leased PostgreSQL rerun of the expiry case(s) in `modules/identity-access/server/tests/work_context_postgres_login.rs` through `PgWorkContextReader`: `expires_at == now`, `valid_until == now`, and `valid_from > now` deny; `valid_from == now` passes — receipted pass count on a leased database created and dropped by the harness.
2. True stop-server row on a real build: load the screen successfully, stop the server so static and API are both dead, reload while down — last successful rows stay visible with a "Last checked" line, expiry surfaces sign-in recovery (`SESSION_EXPIRED` / sign-in-required) rather than stale-as-confirmed, and no write is acknowledged; restart the server and retry — the same session rows recover. Record renderer, dimensions, and before/after captures.

Owner lane type: **verification**.

## C5 — Role Tiles + Inbox start page (UNVERIFIED)

Why still open in source: the audited blockers are gone from live code (no inert `More areas` / `Not available yet`, completion labelled `Mark read`, `area_tiles` permission-filtered, counts carry loaded-only/partial caption plus last-checked) and receipts 3 and 8 pass; but no real-build role matrix was exercised.

Exact next proof: on real Blitz web, DOM web, and native macOS builds, for each role row — holding administrator, company administrator, partial-permission with a denied area — record: permitted tiles/sections/panels only, counts labelled loaded-only/partial with last-checked, denied area rendering its denied/recovery state with no foreign rows, and one permitted product destination actually opened from the tile/panel and loading. Cover narrow, medium, and wide widths per the plan matrix (360/768/1440). "Screen opened" is not a pass for any cell.

Owner lane type: **verification**.

## C6 — User-choice start pages (UNVERIFIED)

Why still open in source: CAS preference fetch/save (`platform/client/src/http.rs:373` onward), `load_preference` on refresh, `ordered_sections` saved-choice-first with denied choices hidden, and `landing` honouring only a permitted saved choice are present and unit-tested (receipts 3 and 8); only synthetic-browser rows exist.

Exact next proof: on a real gateway/Blitz/native build, choose a permitted start page through the "Save start page" surface, quit completely, relaunch — the chosen section is first, a denied saved choice falls back instead of rendering, and the preference survives the relaunch (revision CAS, no stale-revision overwrite). Record section order before save, after save, and after relaunch.

Owner lane type: **verification**.

## C7 — Isolated window contexts (UNVERIFIED)

Why still open in source: sender half code-proven and unit-green (all-or-nothing context stamping with typed `WORK_CONTEXT_CHANGED`, `workspace_label` company · role · branch, receipt 3's 144 client tests); but no live two-window proof was exercised (the L5 cells in [p04-shell.md](p04-shell.md) §5 remain partial), and `slug_for_host` (`platform/ui/src/foundation.rs:2033-2044`) derives a slug only for four registered hosts, returning `None` for loopback/localhost, so a locally served bundle cannot yet run the two-window proof against a loopback origin.

Exact next proof:

1. Implementation: derive the holding slug for loopback/localhost at the `slug_for_host` site, with a unit test covering the loopback case passing. This is the same code site as C10 step 1 — one writer, sequenced once, not two parallel fixes.
2. Verification: live two-window gateway proof — window A under company/role/branch X and window B under company Y receive differing deliveries, counts, and context labels independent of each other; changing one window's context does not change the other's rows; a failed context stamp surfaces the typed `WORK_CONTEXT_CHANGED` failure instead of partially stamped reads.

Owner lane type: **implementation → verification** (implementation is the gating step).

## C8 — Deep links (UNVERIFIED)

Why still open in source: outbound `href` retained and rendered only through `safe_link`; inbound `UrlQuery`/`parse_query` parse `filter`, `q`, `task`, `tiles` with first-value wins and unknown values falling back to defaults; unknown/denied task renders "Task not found" recovery; search input is composition-safe; receipts 3 and 8 pass. Not exercised: the Thai IME cell in a real browser and denied/valid deep-link rows on the real `/blitz/` and `/dom/` bundles.

Exact next proof:

1. Real-browser Thai IME cell: composing Thai text in the search input does not commit or filter on intermediate composition events (`oncompositionstart`/`oncompositionend`, `composing` guard); the committed text then searches correctly.
2. Real `/blitz/` and `/dom/` bundles: a valid `?task=` opens that item and selection is reflected back into the URL; an unknown or denied `?task=` renders the "Task not found" recovery with reset to all tasks and no foreign rows; `?q=`/`?filter=` first-value wins and unknown values fall back to defaults without error.

Owner lane type: **verification**.

## C9 — macOS Local mode (UNVERIFIED)

Why still open in source: `run_local_api_file` binds and serves the owner routers (no `LOCAL_API_NOT_READY` remains), installer and plist artifacts exist, and the installer `--dry-run` passes in-container with zero writes (receipt 9); but the composition local-config/first-admin unit tests did not run (G0) and no clean-Mac `--load` round trip was exercised — the native receipts in [p04-local.md](p04-local.md) leave readiness degraded (`503`, scanner/preview unconfigured) and explicitly do not close C9.

Exact next proof:

1. G0 passes and the composition `local_` / `first_admin_local` tests run green.
2. Clean-Mac `--load` round trip on native macOS (not a direct binary run in a Linux container): on a Mac with no ERPX data home, `ops/macos/install-local-api.sh --load` creates the owned data home and private config (`0600`), starts owned PostgreSQL + server under launchd bound to loopback only (listener listing shows no LAN bind and no bind on 3000/3001/3100/3101/8080); then first-admin → sign-in → save one record → quit app and server → relaunch → reopen the same record id. Any still-degraded readiness path (scanner/preview) is recorded explicitly rather than silently excluded.

Owner lane type: **implementation** (G0 gate) **→ verification** (step 2).

## C10 — macOS Server mode (FAIL)

Why FAIL in source: the checked client config, `writes_allowed` probe gate, and native fingerprint pinning are present and tested (receipts 3 and 8), but one required leg is code-absent — `slug_for_host` returns `None` for loopback/localhost so a web bundle served from a Local installation cannot derive its holding slug, and `run_local_api_file` serves the API router with no web-bundle mount inspected in that path. The Server-mode matrix in [p04-local.md](p04-local.md) §4 (native and web clients against the same installation, native→web write/read round trip, unsupported-schema refusal with zero acknowledged writes) was not exercised either.

Exact next proof:

1. Implementation: loopback slug derivation at `slug_for_host` (`platform/ui/src/foundation.rs:2033-2044`, shared single-writer fix with C7 step 1) and a web-bundle mount (loader plus `/blitz/` and `/dom/` on one origin) on the Local serving path, each covered by a passing test.
2. Verification: native and web clients connect to the same existing installation through the checked configuration; authorized sign-in succeeds and unauthorized role/company is denied at the owner boundary with no cross-company rows; a record written via the native client reads back via the web client and vice versa (wire ids agree); against an unsupported schema/API range the client shows latest status, refuses writes with zero acknowledged writes, and existing data is unchanged.

Owner lane type: **implementation → verification** (implementation primary; the FAIL is a code-absent leg).

## C11 — Free LAN sharing mode (UNVERIFIED)

Why still open in source: `validate_lan_address` accepts only RFC1918 private IPv4 on non-reserved ports and receipt 4 passes both validator tests; TLS listener, per-request expiry gate, and fingerprint pinning are in code; but the composition LAN tests (`lan_sharing_requires_complete_private_configuration`, `lan_expiry_gate_denies_at_and_after_the_deadline`) did not run (G0), no physical second-device join was exercised, and every IPv6 address is refused by code (`IpAddr::V6(_) => false`, `platform/runtime/server/src/adapters/cli.rs:24-27`).

Exact next proof:

1. G0 passes and `cargo test --locked -p erpx-platform-composition --bin erpx-server lan_` runs green, including the complete-configuration refusal and the at/after-deadline expiry denial cases.
2. Physical second device on the same network joins by host-confirmed pinned fingerprint with independent Account sign-in (no shared device password), reaches only its authorized scope, and a record saved on the host appears on the second device and vice versa; a direct PostgreSQL-port probe from the second device fails (database port unreachable from the LAN).
3. Each of expiry, device revocation, and LAN closure denies the very next request from the existing device session, with host Local use unaffected — three separately recorded denials.
4. Review disposition: the lead records whether IPv4-only LAN is the accepted P04-READY scope (IPv6 refused by code) or opens an implementation lane for an IPv6 leg; until recorded, any C11 proof must state the IPv4-only limit explicitly.

Owner lane type: **implementation** (G0 gate) **→ verification** (steps 2–3); step 4 is **review**.

## Settlement order

1. **G0** (implementation) — unblocks C1, C9, C11 proofs.
2. **Shared `slug_for_host` loopback fix** (implementation, one writer) — unblocks C7 step 2 and C10 step 1; the C10 web-bundle mount follows in the same implementation lane type.
3. **Verification cells**, parallelizable once their gates pass: C1 leased CLI run (with the C4 step 1 leased PostgreSQL rerun, which also closes the C2/C3 caveat), C4 stop-server row, C5 role matrix, C6 relaunch receipt, C7 two-window proof, C8 Thai IME + real-bundle rows, C9 clean-Mac `--load` round trip, C10 cross-client round trip + schema refusal, C11 physical-device join + three denials.
4. **Review**: IPv6-scope disposition for C11, then the lead gate review re-scores C1–C11 at one recorded HEAD. `P04-READY` stays `review` in [queue.json](../queue.json) and no P05 `-02` dispatch is granted by this file.

## What this lane did not do

No Cargo command was run in this lane, so no receipt above is new — every verdict, command count, and line reference is carried from [p04-ready-evidence.md](p04-ready-evidence.md) and its named sources. No code, queue, shared manifest, or Git state was touched; no delegation; no nested workers. Deferred broad suites and CI remain deferred to the final P08 gate per [GOAL.md](../../../../GOAL.md); nothing unverified above is marked passed.
