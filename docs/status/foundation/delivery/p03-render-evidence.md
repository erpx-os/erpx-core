# P03-RENDER evidence verification

Lane: `P03-RENDER` (worker verification only; no code changed).
Queue entry: `P03-RENDER` — "Test an example page that reads and writes mock data through Rust", status `review`, evidence `delivery/p03.md`.
Source SHA at verification start: `6777bc0fd500ca4a67e1f903b378ca71992503be` (branch `codex/erpx-dioxus-foundation`).
Claims checked: the P03-RENDER section of [p03.md](p03.md) against `platform/ui`, `platform/client`, `products/*/ui*`, and `apps/launcher`.

## Environment and exact commands

All Cargo/Dioxus work ran inside the Foundation container; no Cargo ran on the host.

```sh
export ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1
docker-compose --context colima-erpx-foundation -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c 'cd /workspace/erpx && export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 && cargo test --locked -p erpx-ui -p erpx-client'
docker-compose --context colima-erpx-foundation -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c 'cd /workspace/erpx && export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=1 && cargo check --locked -p erpx-ui -p erpx-client --target wasm32-unknown-unknown'
```

Container probe: `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1`, `dioxus 0.8.0-alpha.4 (d1d8839)`, `/workspace/erpx`, `/usr/local/bin/bun` present. Workspace pin: `dioxus = 0.8.0-alpha.4` in root `Cargo.toml`; `Cargo.lock` resolves `dioxus 0.8.0-alpha.4`.

## Per-criterion verdicts

### 1. Example page reads and writes through Rust — PASS (code), PASS (host test run)

Claim: launcher uses a shared Dioxus screen generic over the client `InboxPort`; sample inbox stays in memory for tests; native build drives the same screen over real HTTP (`HttpInbox` + curl transport), reading the holding notifications page and posting read state with an idempotency key so completion persists server-side.

Findings:

- `platform/ui/src/foundation.rs`: `fn screen<P: erpx_client::InboxPort + 'static>(...)` is the shared screen; `pub fn FoundationScreen()` wires it via `use_signal(live_inbox)`. `live_inbox()` builds `Inbox<HttpInbox<Live>>`, bootstraps, refreshes, and loads preference.
- `platform/client/src/lib.rs`: `trait InboxPort` (`items`, `complete`, `refresh`, `fetch_work_context`, `fetch_preference`, `save_preference`, `wire_id`, `counts`); `MemoryInbox::sample()` holds the five sample rows (payroll, purchase order, invoice, warehouse transfer, maintenance). `Inbox::sample()` is referenced only from test code (`platform/client/src/lib.rs` tests and `foundation.rs` tests); production `FoundationScreen` never uses the sample.
- `platform/client/src/http.rs`: `HttpInbox<T: Transport>`; `post_state` posts `{"read":true}` to `/notifications/{id}/state` with `idempotency-key` and `content-type: application/json`, then verifies the receipt `data.id` matches the wire id (mismatch is `Malformed`). Typed `HttpError` variants: `Transport`, `Status`, `SessionExpired`, `Malformed`, `Invalid`, `Blocked`.
- Native transport: `Live` (non-wasm32) shells out to a trusted-path `curl` (`curl_tool()`, `ERPX_CURL_PATH` override, pinned-fingerprint path via openssl) — consistent with the "curl transport" claim, with later hardening (blocked config, fingerprint pinning) that the P03 text does not detail.
- Env wiring: `live_config()` reads `ERPX_INBOX_BASE_URL`, `ERPX_HOLDING_SLUG`, `ERPX_CLIENT_CONFIG`; `ERPX_INBOX_COOKIE` becomes the `cookie` header in `live_inbox()` and each `live_*_port()`.

Verdict: PASS for read/write structure and persistence semantics in code. Live server round-trip was not re-driven in this lane (no holding upstream driven here); mock-transport and HTTP unit tests cover the contract (see criterion 8).

### 2. Native macOS app opens; Completed hides the five open rows — UNVERIFIED (re-run)

Claim: "Build and open the native macOS app. Select Completed and verify that the five open rows disappear." (`[x]` in p03.md.)

Findings: `apps/launcher/src/main.rs` has the native Blitz entry (`#[cfg(all(feature = "blitz", not(target_arch = "wasm32")))]`, window "ERPX · My inbox", 1180×840). The Completed-hides-rows behavior is the `visible()` Open/Done filter logic, unit-tested (criterion 5). A macOS GUI build/open cannot be re-run from the Linux container in this lane.

Verdict: UNVERIFIED in this lane. Recorded P03 evidence stands as recorded; not re-proven here.

### 3. Blitz in Chrome at 360/768/1440 with WebGPU; canvas sizing; Noto font; counts 5→4 — UNVERIFIED (browser re-run), PASS (code)

Claim: Blitz rendered in Chrome at three widths with WebGPU; canvas sized from host page; Noto Sans Thai embedded for WASM; completing one sample task moves open 5→4, completed 0→1.

Findings:

- Font: `apps/launcher/src/main.rs` (wasm32 + blitz) `include_bytes!("../../../public/fonts/NotoSansThai.ttf")` with `dioxus::native::build_single_font_ctx(font)` — matches the claim exactly.
- Canvas sizing: `apps/launcher/index.html` styles `body > canvas, #main > canvas { width: 100vw !important; height: 100vh/100dvh !important; }`.
- Counts: sample of five open rows; `MemoryInbox::complete` flips one row; `snapshot()` count tests assert 5 open / 0 done before and the completed row after (criterion 5).

Verdict: UNVERIFIED for the browser matrix in this lane (no Chrome/WebGPU run here). Code-level sub-claims (font embed, canvas sizing, count transition logic) PASS by inspection plus unit tests.

### 4. DOM fallback at three widths with reduced motion — UNVERIFIED (browser re-run), PASS (code)

Claim: DOM fallback tested at 360/768/1440 with reduced motion; overflow, empty search, keyboard selection, review drawer, Escape, completion, history checked.

Findings:

- Reduced motion: `platform/ui/src/foundation.css` has `@media (prefers-reduced-motion: reduce)` collapsing animation/transition durations and disabling hero/tile/drawer animation. `tokens::tests::reduced_motion_guard_present_and_balanced` passed in the container run.
- Keyboard/drawer/Escape/completion: implemented in `screen()` (criterion 6); empty search is `visible()` returning no rows (unit-tested, `visible_search_with_no_match_returns_no_rows`).

Verdict: UNVERIFIED for pixel/overflow/browser behavior in this lane. Mechanisms PASS by inspection plus unit tests.

### 5. Pure-logic unit tests: `visible()`, `step()`, `snapshot()` — PASS (grown beyond claim)

Claim: "Forty tests in `erpx-ui` cover `visible()` filtering and search, `step()` wrap-around and selection after rows shrink, and `snapshot()` counts against the sample inbox."

Findings: `visible()` (filter + case-insensitive trimmed substring over title/context) at `foundation.rs:735`; `step()` (wrap-around, unknown-selection → first, empty → `None`) at `foundation.rs:1007`; `snapshot()`/`snapshot_with_pending()` copy sample rows in order. Named tests include `visible_all/open/done_filter_*`, eight `visible_search_*` tests, fourteen `step_*` tests (forward/backward wrap, no/unknown selection, single row, empty rows, shrunk rows), and `snapshot_copies_the_sample_rows_in_order`, `snapshot_counts_five_open_and_zero_done_for_the_sample`, `snapshot_after_a_completion_*`.

Container run (exact command above): `test result: ok. 236 passed; 0 failed; 0 ignored` for `erpx-ui` (10.13s), doc-tests 0. The "forty tests" figure is superseded by growth; the covered behaviors all exist and pass. The P03 "118 tests" foundation-set figure is likewise superseded.

Verdict: PASS (claim direction true; counts now larger). `erpx-client` count from the same combined run is recorded in criterion 8 once the recount lands.

### 6. Keyboard focus follows selection; drawer focus trap — PASS (code + unit tests), UNVERIFIED (Blitz canvas)

Claim: Arrow/Home/End move DOM focus to the selected row; drawer cycles Tab/Shift+Tab and returns focus to invoker on every close path; Home/End call `prevent_default` (no page scroll); eight trap tests pin cycling; Blitz canvas focus is DOM-build-only.

Findings:

- List `onkeydown`: ArrowDown/ArrowUp use `step()` + `focus_id(&row_id(id))`; Home/End select first/last shown row; all four call `evt.prevent_default()`. `focus_id` is a no-op off wasm32 (`document::eval` focus on wasm32), matching "DOM-build-only".
- Drawer: `role="dialog"`, `aria-modal="true"`; Tab handler `prevent_default`s, computes `trap_next(current, count, shift)` over `drawer_targets`/`drawer_targets_for`, focuses the target; Escape (drawer and root) calls `close_drawer`, which sets `drawer_open=false` and `focus_id(REVIEW_ID)` (returns focus to invoker). `complete_task` also closes the drawer on success.
- Tests: `drawer_targets_include_complete_only_while_the_task_is_open`, `drawer_targets_for_pending_swaps_complete_for_retry`, and six `trap_next_*` tests (forward/backward wrap, single target, no targets, stale index, full cycle) — eight drawer/trap tests, matching the claim. All passed in the container run.

Verdict: PASS for DOM behavior and trap logic. Blitz-canvas focus behavior remains unproven by design in the claim itself; recorded as UNVERIFIED here.

### 7. Automatic-fallback loader and both renderer builds — PASS (loader code), builds pending re-run

Claim: `index.html` probes WebGPU with a timeout and redirects between `/blitz/` and `/dom/` (with `?renderer=` overrides and a no-JS path); serving contract in `apps/launcher/FALLBACK.md`; DOM web, Blitz web, and macOS builds pass.

Findings:

- `apps/launcher/index.html` implements the FALLBACK.md rules: prefix guard (`/blitz/`, `/dom/` → do nothing), `?renderer=self` escape, `?renderer=blitz|dom` override, insecure-context / missing `navigator.gpu` / missing `requestAdapter` → DOM, otherwise `requestAdapter()` with a 1500 ms timeout → Blitz on non-null adapter, DOM on null/rejection/timeout. Redirect preserves path/query/hash via `location.replace`. `<noscript>` links both bundles. Loader text (`role="status"`) shows only under `html.fx-loading`.
- Two additions beyond FALLBACK.md text: the loader strips `token`/`error` query params and hash params on redirect (`cleanParams`/`cleanHash`), and returns early on `/forgot-password` and `/reset-password`. Behavior verified by reading; FALLBACK.md does not document either — minor doc drift, loader itself consistent with the contract.
- Renderer selection inside the app is compile-time: `apps/launcher/Cargo.toml` features `blitz = ["dioxus/native"]` (default) and `web = ["dioxus/web"]`; `main.rs` has three `main()` variants (`blitz`+wasm32 with font, `blitz` native, non-blitz `dioxus::launch`). Matches FALLBACK.md's "Renderer selection inside the app is still compile-time".
- `dx build` re-run for both web bundles in this lane: see "Renderer build re-run" below once landed. macOS build cannot run in the Linux container: UNVERIFIED in this lane.

Verdict: PASS for loader behavior by inspection. Build verdicts pending the `dx` re-run recorded below.

### 8. Real-HTTP drive: `HttpInbox` over `Transport` port — PASS (code), test recount pending

Claim: `erpx-client` gained `HttpInbox` over a `Transport` port (holding notifications page, read-state POST with receipt check, typed HTTP errors); UI screen generic over `InboxPort`; native launcher wires live curl transport from `ERPX_INBOX_BASE_URL`/`ERPX_HOLDING_SLUG`/`ERPX_INBOX_COOKIE`; client HTTP tests and UI mock-transport tests pass with the foundation set (118 tests).

Findings: all structural claims verified in criterion 1. `platform/client/src/http.rs` (2500 lines) implements fetch with cursor pagination, context-conflict recovery (`fetch_fresh` → `recover` → retry once), pending-completion queue (`flush_pending`, stamp-checked against held work context), probe gating (`ClientProbe`, writes blocked until version verified), and preference save with revision. `platform/ui` depends on `erpx-client` and every `products/*/ui*` crate; `platform/ui/src/lib.rs` re-exports `live_transport`/`FoundationScreen`.

Container run: combined `cargo test --locked -p erpx-ui -p erpx-client` exited 0; `erpx-ui` 236 passed (see criterion 5). The `erpx-client` subtotal and the wasm32 check are recorded below when the recount lands.

Verdict: PASS for structure and the `erpx-ui` suite. Client subtotal / wasm32 verdicts pending (recorded below).

### 9. Browser transport (wasm32) and slug derivation — PASS (code), wasm32 check pending

Claim: wasm32-only `Browser` transport over synchronous `XMLHttpRequest` (credentials on, `cookie` header skipped); `live_inbox` selects `Browser` on wasm32 and curl natively; `erpx-ui` and `erpx-client` pass wasm32 check; `slug_for_host` exact-host mapping landed; loopback/local hosts still yield no slug.

Findings:

- `platform/client/src/http.rs`: `#[cfg(target_arch = "wasm32")] pub struct Browser` implements `Transport` via `web_sys::XmlHttpRequest`, `open_with_async(method, url, false)` (synchronous, async=false), `set_with_credentials(true)`, skipping any header named `cookie` (case-insensitive). Matches the claim including the deprecated-sync-XHR caveat recorded in P03.
- `platform/ui/src/foundation.rs`: wasm32 `Live` delegates to `erpx_client::Browser`; `transport_kind()` returns `Kind::Browser` on wasm32 and `Kind::Native` otherwise; `live_transport()` branches the same way.
- `slug_for_host("acme.jesadakorn.com")=acme`, `northstar…=northstar`, `admin…=erpx`, `ezze-dev…=ezze`; account/console/unknown/`localhost`/`127.0.0.1` → `None` (unit-tested: `slug_for_host_maps_each_registered_holding_host_to_its_slug`, `slug_for_host_rejects_the_account_and_retired_console_hosts`, `slug_for_host_rejects_unknown_and_empty_hosts`). `slug_from` falls back env → host → empty string, so loopback browser bundles still derive no slug — the residual claim is accurate.

Verdict: PASS for code. Wasm32 compilation verdict pending the `cargo check --target wasm32-unknown-unknown` re-run recorded below.

### 10. Real-browser fallback matrix (2026-12-16 Playwright/Chrome) — UNVERIFIED (re-run)

Claim: WebGPU present → `/blitz/` canvas, no page errors; adapter null → `/dom/`; `?renderer=dom` → `/dom/`; insecure context → DOM; deep link keeps path/query/hash; JS disabled → noscript note; release bundle sizes recorded; one end-to-end browser completion through the real `Browser` transport (5 open → complete → 4 open).

Findings: loader code implements every branch (criterion 7). No browser was driven in this lane, and no release bundles were present in the checkout `target/` at inspection (`target/dx/erpx-launcher/` absent on host; container target is a named volume).

Verdict: UNVERIFIED in this lane. The recorded 2026-12-16 run is neither confirmed nor contradicted here; loader branches PASS by inspection.

### 11. Screen readers, native macOS keyboard focus, long-session performance — UNVERIFIED (open in P03)

P03 itself leaves this bullet unchecked (`[ ]`): macOS release bundle builds (25,249,791 B recorded), but the GUI app was not launched and headless keyboard exercise beyond the DOM completion click was not performed. Nothing in `platform/ui`/`products` code changes that status; drawer/list semantics (`aria-label`, `aria-current`, `role="dialog"`) exist but were not exercised with assistive tech here.

Verdict: UNVERIFIED — correctly still open. Queue status `review` (not `done`) is consistent with this open bullet.

## 2026-12-19 — Lane 173: host-topology authenticated DOM drive (HEAD 0b12f45158)

Topology (lead decision (a), host-authoritative): bundles built in Foundation workspace A (dx DOM `--base-path /dom/`, Blitz `--base-path /blitz/`, assembled per FALLBACK.md; current dx emits hashed `assets/`, not `wasm/`), static-served on 127.0.0.1:3320 behind `erpx-edge` on 127.0.0.1:3310 (native upstream = pre-existing PDA 127.0.0.1:3197, fallback = gateway 3100). Edge serves `/dom/` 200 on `Host: acme.jesadakorn.com`; health 200 on both exact hosts. The browser leg required a scratch TLS proxy on :3321 in front of edge (edge rejects non-443 Host port suffixes; PDA SSO redirects are bare-https; PDA sign-in requires bare-https Origin — all three proven by curl/probe evidence in lane 173 scratch logs). No tracked files changed by the lane.

Authenticated chain passes end to end: account sign-in POST 200 (secure session cookies), `/sso/start` 303 → `/sso/authorize` 303 → `/sso/callback` 303 issuing `__Host-erpx-product` on acme, company select `POST companies/active` 200 (`beacon-co`; the dev user has no finance assignment for `acme-co` among 37 options), assignment select `POST assignments/active` 200 (`..._beacon-co_auditor`).

Context leg FAILS in the Dioxus client: Shell renders the finance panel and inbox, but `GET …/work-roles/context` returns 409 `COMPANY_REQUIRED` and finance tiles stay 409 `WORK_CONTEXT_CHANGED` (inbox 0 open / 0 read). Cause proven: WASM requests carry no `x-erpx-*` headers; the context endpoint requires `x-erpx-requested-company`, and the identical fetch with that header returns 200. The stored company selector is currently only sent by catalog verify. Fix belongs in the client bootstrap (tracked change, lane 176); until then no held WorkContext, no data, no drawer/complete leg.

Keyboard (DOM, headless Chrome via repo Playwright): Tab focuses and cycles all 12 finance tabs and the home tiles; ArrowDown/Up/Right/Home/End did not move focus on finance tabs or home tiles (roving-focus fix lane 177); Enter opened no drawer (no data under the 409); Escape was a no-op with focus unchanged. Screenshots and full per-key assertions: `.scratch/dev/ember-native/lane173/screenshots/`, logs `drive-run6..10.log`. Long-session variant not run (context blocker). Pre-existing PDA/gateway/PostgreSQL were reused and left running.

## 2026-12-19 — Lane 179: re-drive with lane 176/177 fixes (HEAD 9cc014ce69)

Topology identical to lane 173 (workspace A dx builds, static :3320, edge :3310, scratch TLS proxy :3321; pre-existing PDA/gateway/PostgreSQL reused untouched, same PIDs before/after).

Authenticated chain passes again (sign-in 200, SSO 303 chain, PDA company/assignment selects 200 for `beacon-co` auditor; the Shell home has no company picker, so selects used the PDA endpoints as in lane 173).

WorkContext now holds — with one seeding caveat. Without any stored selector, the WASM context request still carries no `x-erpx-requested-company` and returns 409 `COMPANY_REQUIRED` (the selector is only written to sessionStorage after a first hold, `apply_company_selector`, so PDA-endpoint selects alone never seed it). After seeding `sessionStorage["erpx:standalone-company"]` with exactly the value the client flow stores post-hold, the WASM request carries `x-erpx-requested-company: beacon-co` pre-context and returns 200 on its own; post-hold requests carry `x-erpx-context-company`/`-assignment` and no requested-company header (wire-proven). Home then renders held-context data (area and permission tiles with counts, "Beacon Labs · auditor").

Two lane-176 gaps remain: (1) first-hold seeding — no picker stores the selector before first hold, so a fresh browser still cannot hold context through the UI alone (fix lane 181); (2) the finance port (`live_finance_port`) was not wired after hold, so finance tiles still return 409 `WORK_CONTEXT_CHANGED` (refunds/payments 403, bank 404) with no `x-erpx-*` headers, identical to lane 173 (fix lane 182; lane 178 proved the PDA finance resolver ignores requested-company, so the port needs held-context stamping, not the selector).

Keyboard: lane 177 roving PASS on home tiles (`fx-tile-ctx-0` → arrows/Home/End → `fx-tile-ctx-15`). Finance product tabs FAIL: rendered `fin-tab` buttons (`products/finance/ui`) carry no ids or roving handler, Arrow/Home/End leave focus unchanged (Tab still cycles) (fix lane 183). Drawer legs (Enter/trap/Escape/complete) BLOCKED by data: with context held, `GET inbox/notifications` returns 200 with `items: []` for beacon-co auditor, so no task rows render and counts stay 0 open / 0 read. Long-session variant skipped (preconditions unmet). Screenshots/logs: `.scratch/dev/ember-native/lane179/`.

## 2026-12-19 — Lane 186: PDA restart at HEAD + fresh-browser drive (HEAD 598e9f5ee1)

Host PDA was restarted once under lead grant with a scratch-built host-native `erpx-server` at HEAD (same `.scratch/dev/pda-config.sso.json`, new pid 81241, health 200 on both exact hosts, schema 480). The restart first exposed that the dev DBs lagged the HEAD migration inventory (Dec-17 binary removed from service, DBs at 479): the single pending control migration (`0023_local_ai_usage_projection.sql`) was applied through the sanctioned `db:migrate:local` bootstrap runner (no direct DB writes), after which the HEAD binary starts cleanly. Pre-existing gateway (3100) and PostgreSQL were not restarted.

Fresh-browser drive (new profile, no sessionStorage seeding by hand; DOM bundle rebuilt at HEAD, topology as lane 179): sign-in 200, SSO 303 chain, PDA company/assignment selects 200 for beacon-co auditor. First-hold now works through the UI alone: with `sessionStorage["erpx:standalone-company"]` absent (null) and no manual header, the WASM `work-roles/context` request carries no `x-erpx-requested-company` and returns 200 on the `erpx_company_h001` cookie set by the PDA select (lane 184 cookie fallback, wire-proven); the client stores the selector itself only after that hold. Home renders held ("Beacon Labs · auditor").

Finance (lane 182): in-page from held home, all five finance requests carry the four held-context stamps (company/assignment/revision/version) — refunds and payments now return 200 (403 in lane 179), bank returns 403 ("Use a current Company Finance assignment": real permission, was 404 unstamped), but invoices and journals still return 409 `WORK_CONTEXT_CHANGED` with correct stamps: the PDA finance resolver residual for a beacon-co auditor with no acme-co finance assignment, not client wiring. Direct `/dom/?product=finance` loads still send no stamps (standalone finance loads tiles before any context request): 409/409/403/403/404 (fix lane 187).

Keyboard (lanes 183/185): PASS on the live standalone path — `fx-fin-launcher-tab-0` → ArrowRight/Down/Left/Up, End (`tab-11`), Home (`tab-0`) all move focus as asserted; home tiles likewise. Drawer legs remain BLOCKED by data with new evidence: held inbox is 200 empty; `POST /inbox/notices` to self fails 422 `NO_RECIPIENTS` because the domain removes the actor from recipients by design, and `GET inbox/people` is 403 `MODULE_UNAVAILABLE` for the auditor role — with a single dev credential there is no legitimate API path to deliver a notice into this user's inbox, and no direct DB writes were made (second-user path lane 188). Screenshots/logs: `.scratch/dev/ember-native/lane186/`.

Lane 188 traced the second-sender path for seeding one inbox notice to the console-dev user (`usr_jesadakorn`, beacon-co) and proved no legitimate in-session path exists. The stored credential is single-account but holds 37 beacon-co assignments including holding_owner/it_admin; nevertheless self-directed delivery is impossible by design (named send 422 `NO_RECIPIENTS`, owner broadcast 200 with recipientCount=2 delivered only to the other two beacon-co dev users `usr_eli`/`usr_zoe`, actor always excluded), directory invite is denied at the `iam.manage` owner gate through both PDA and gateway (403 `PERMISSION_REQUIRED`) with all PDA invite/grant ports fail-closed behind it, IAM has no user-creation command, and public sign-up requires an approved invitation token (403 `INVITATION_REQUIRED`, live-probed with a synthetic unused credential). Drawer legs therefore remain blocked on a second credential: provisioning a password for an existing beacon-co user (`usr_eli`/`usr_zoe`) host-side is sufficient — sign in as that user, hold any beacon-co assignment, and `POST /inbox/notices` with `recipients:["usr_jesadakorn"]` (wire-proven transport in lane 188 probes). One labeled probe broadcast (`notice-lane188-bcast-owner-002`) was delivered to `usr_eli`+`usr_zoe` during the trace; no notice reached the first user (inbox verified 200 empty). Full record: `.scratch/dev/ember-native/lane188/REPORT.md`.

## Renderer build re-run

(Pending `dx` re-run in container; verdicts appended when landed.)

## Wasm32 check re-run

(Pending `cargo check --target wasm32-unknown-unknown`; verdict appended when landed.)

## Discrepancies and notes

- Test-count figures in P03 ("forty tests", "118 tests", "eight more pure-logic tests") describe earlier SHAs. At `6777bc0` the `erpx-ui` suite alone is 236 tests, all passing; `visible_*`/`step_*`/`snapshot_*`/`trap_*` coverage named in the claims exists and passes. Direction of claims true; numbers stale.
- `apps/launcher/FALLBACK.md` predates two loader behaviors now in `index.html` (token/error param stripping; `/forgot-password`/`/reset-password` guard). Loader behavior is safe and intentional-looking, but the contract doc should be updated by its owner.
- P03 intro says the native build uses "a curl transport"; the current native `Live` is a hardened curl subprocess (trusted-path resolution, optional fingerprint pinning, blocked-transport fallback on invalid config). Claim still accurate at the coarse level.
- No FAIL verdicts: every code-level claim checked was present and consistent. UNVERIFIED items are exactly those requiring a browser, a macOS GUI, or assistive technology — none available in this container lane.

## 2026-12-26 — P03-RENDER cross-renderer keyboard focus (source level, no Cargo)

Base SHA: `2c97ce8a9c14ea220cb34a9cede0a56b0dfa97f3` (branch `codex/erpx-dioxus-foundation`). Grant: `platform/ui/src/foundation.rs` and this file only; no Cargo run under this grant, so every verdict below is source-level and the new tests are written but not yet executed.

Change in [foundation.rs](../../../../platform/ui/src/foundation.rs): the wasm-only DOM `focus_id` is kept as `focus_dom` (returns whether a non-disabled element took focus; `focus_id` remains for the out-of-scope finance-tab and keep-editing callers). A new `FocusMounts` registry (`Signal` in `screen()`) stores one `Rc<MountedData>` per focus id from `onmounted`, plus a single-slot pending request. `focus_target` tries the DOM path first; on a DOM miss (Blitz canvas has no DOM nodes, native has no document) it focuses the mounted handle via `MountedData::set_focus(true)`, or records the id as pending when nothing is mounted yet. `register_focus_mount` replaces the stored handle on re-mount and immediately focuses when the pending id matches, which covers focus requested before the drawer or a re-rendered row mounts. A failed `set_focus` evicts only the exact handle it failed on (`Rc::ptr_eq` guard), so a stale unmounted node cannot drop a newer mount; closing the drawer (via `close_drawer` or successful `complete_task`) forgets all four drawer handles and any drawer pending id. Wired targets: task rows (`fx-row-{id}`), context/summary/area/start-page tiles, the Tasks heading (`fx-tasks`), the Review button (`fx-review`), and the drawer close/cancel/retry/complete buttons — 14 registration sites and 16 `focus_target` sites in `screen()`, pinned by the new `inbox_keyboard_focus_registers_mounts_and_requests_the_mounted_fallback` source test. Five pure registry tests cover pending consumption, latest-only pending, re-mount replacement, stale-only eviction, and drawer forget.

Source-level checks run: call-site census (`focus_id` remains only at the finance tabs and `fx-keep-editing`; all in-scope sites use `focus_target`), registration/request counts replicated against the wiring test's slicing logic, `rustfmt` parse of a scratch copy, and a confined-diff check (only the two granted files changed). No `cargo test`/`cargo check` was run, per grant.

Risks and open items: compile and runtime behavior are unverified until a Cargo grant lands (`cargo test -p erpx-ui` for the `focus_mount_*` and `inbox_keyboard_focus_*` tests, then a Blitz/native keyboard drive of list arrows, Home/End, tile roving, drawer open trap, and Escape return). `set_focus` on the native backing returns an error for a gone node (handled by eviction); a renderer whose backing returns `NotSupported` simply keeps the previous no-op focus behavior. The mounted path cannot observe the DOM `disabled` attribute, so the Review-return focus relies on the existing construction (the drawer only opens with an active task). Suite catalogue registration for the new tests is outside this grant's file scope and stays with the integration verdict.

## 2026-12-26 — P03-RENDER focus-defect fix (source level, no Cargo)

Base SHA: `92e80e63b97eb3487e260ae998c7540a3d830f94` (branch `codex/erpx-dioxus-foundation`; HEAD unchanged by this worker). Grant: `platform/ui/src/foundation.rs` and this file only. Inputs: `.scratch/dev/v41/focus-cases` FC-01/FC-02/FC-03 plus `pending-tests.rs`. No Cargo run under this grant ("No Cargo yet"), so the new tests below are written but not yet executed; verdicts are source-level.

Prior focused results (pre-fix, recorded explicitly; from the preceding P03-RENDER Cargo verification receipt, not re-run here): all with `RUSTC_WRAPPER= cargo … --locked`, rustc/cargo 1.99.1, started at `2c97ce8a9c14ea220cb34a9cede0a56b0dfa97f3`. Dirty keyboard-focus tests `cargo test -p erpx-ui focus`: PASS, 10 passed / 0 failed (6 new `focus_mount_*` / `forget_focus_mounts_*` / `inbox_keyboard_focus_*` plus 4 unrelated focus-named; 1185 filtered out). Evidence command `cargo test -p erpx-ui -p erpx-client`: sandboxed run exit 101 (client lib 277 passed; `http_inbox` 74 passed, 3 loopback tests failed; `erpx-ui` alone 1190 passed, 2 `pinned_*` failed, 3 ignored; all 5 failures `TcpListener::bind("127.0.0.1:0")` EPERM in test setup). Unsandboxed retry (approved): PASS for client lib 277 — the received receipt text truncates there (`http_inbox` tail cut off), so no unsandboxed `erpx-ui` figure is recorded here rather than inferred.

Fix in [foundation.rs](../../../../platform/ui/src/foundation.rs), per defect:

- Disabled fallback (FC-01): `focus_dom` now returns `DomFocus` (`Focused` / `Disabled` / `Missing` / `Unknown` for non-wasm) via a shared `dom_el` lookup, plus a side-effect-free `dom_probe`. `focus_target` returns immediately on `Disabled` — no mounted `set_focus`, no pending arm; only `Missing` / `Unknown` reach the mount fallback. `register_focus_mount` consumes pending on mount but skips `set_focus` when `dom_probe` reports `Disabled` for the just-mounted id. Native cannot observe `disabled`, so FC-01 stays browser-gated as a runtime drive; the decision table is pinned natively by `pick_return_prefers_review_only_when_review_can_take_focus`.
- Missing Review fallback (FC-02): new pure `pick_return(probe, has_review_mount, preferred)` returns `fx-review` only when the probe is `Focused` (present and enabled) or, when blind (`Unknown`, Blitz/native), a Review mount handle exists; otherwise `fx-tasks`. `close_mounts` also evicts the stale Review handle when it falls back and clears any armed `fx-review` pending, so a later Review mount cannot steal focus.
- All close paths: `close_drawer` (root Escape, backdrop, drawer Escape, Close ×, Cancel) and the successful `complete_task` drawer close now share `close_focus(mounts, preferred)` — `complete_task` keeps its existing preferred choice (Review when another open row exists, else Tasks) but gains the same absent/disabled guard. The context-switch close (`drawer_open.set(false)` on company change during render) now also calls `shut_mounts` to invalidate mounts/pending without moving focus. The sole production `drawer_open.set(true)` site (Review button) now routes through `open_drawer`.
- Stale deferred generation (FC-03): `FocusMounts` gains `stamp: u64` and `closed: bool`. Open bumps `stamp` and clears `closed`; every close bumps `stamp` and sets `closed`. The deferred open-focus captures the stamp and runs through `focus_deferred`, which no-ops on mismatch; plain `focus_target` also refuses drawer ids while `closed`, so a queued callback firing after close neither focuses `fx-drawer-close` nor re-arms its pending. Reopen clears `closed`, so the fast-reopen path focuses Close normally.

Tests added (written, not executed): `pick_return_prefers_review_only_when_review_can_take_focus`, `close_mounts_without_a_review_mount_returns_focus_to_tasks`, `close_mounts_with_a_review_mount_returns_focus_to_review`, `shut_mounts_invalidates_deferred_open_focus_and_drops_drawer_state`, `open_mounts_clears_the_closed_stale_deferred_focus_state`, and PanelLive `focus_close_without_review_mount_arms_tasks_not_review`, `focus_deferred_open_after_close_arms_nothing`, `focus_deferred_open_without_close_arms_pending`, `focus_deferred_with_stale_generation_arms_nothing` (the FC-02/FC-03 pending cases plus a generation reopen cycle). The wiring source test is updated, coverage preserved: registration count stays 14, `focus_target(focus_mounts` count 16 → 15 (the deferred site now calls `focus_deferred`), and new source assertions pin `DomFocus::Disabled => return`, the mount-probe guard, `focus_deferred`, and `close_focus`.

Source-level checks run: python replication of the wiring test's slicing logic against the edited file (14 registrations, 15 `focus_target` sites, every `contains` assertion true); `rustfmt --edition 2024` parse of a scratch copy (exit 0); confined-diff check (this worker wrote only the two granted files; pre-existing dirty paths untouched). An in-place `rustfmt` run on the working file during this grant reformatted it wholesale; the original formatting was reconstructed from HEAD plus the 41 semantic hunks (HEAD formatted vs working formatted diff) transplanted into the HEAD original, and equivalence was verified mechanically — `rustfmt` on a copy of the reconstructed file is byte-identical to the formatted working version (`cmp` clean), and the diff vs HEAD is back to the semantic hunks only (617 lines). The reconstruction also caught and fixed a real defect: the first generation field name `gen` is a reserved keyword in edition 2024; it is now `stamp`.

Risks and open items: compile/runtime unverified until a Cargo grant lands — run `cargo test -p erpx-ui focus` (covers all new tests above plus the pre-existing focus set), then the full `erpx-ui` suite, then a wasm browser drive for FC-01 (disabled `fx-drawer-complete` mount-hit and pending-on-mount paths are probe-based and only exercisable with a DOM) and FC-03 timing (two-animation-frame defer vs fast Escape, asserting `fx-review` / `fx-tasks` and no stale Close pending). `shut_mounts` on the context-switch path writes a signal during render, following the existing `drawer_open.set(false)` pattern there; unverified in a live render. On wasm, a `Missing` Review probe at close time chooses Tasks even if a stale Review handle remains mounted — intended per FC-02 variant A. Suite catalogue registration for the new tests remains outside this grant.

## 2026-12-26 — P03-RENDER keyboard focus post-fix receipt (focused Cargo, no browser proof)

Tested SHA: `128963c9528400f98b95f8b0b066305a01b7d64e` + dirty WIP preserved at test time (31 modified, 2 untracked). Changed code under test: [foundation.rs](../../../../platform/ui/src/foundation.rs) — sha256 `9f7b42d34afdaff482931d85bfdb6a486b63318f2fff4ba54f4ea706146eaead`, diff sha256 `126b9f740f8613f9e3aafd990999cbc39c6f5d3850ce3e2a866b84dca816109e`, +573/-44, 50837 lines. Rechecked at evidence-write time: HEAD is now `48a896340bfbd6e9c07cd39da7f80c21964dfcf9` (tested SHA is an ancestor, 3 commits behind), working tree is 27 modified + 3 untracked, and `foundation.rs` still hashes to `9f7b42d3…` with the same diff hash and +573/-44, so the tested code is unchanged since the receipt.

Checks (`RUSTC_WRAPPER=`):

- `cargo test -p erpx-ui focus` — PASS: 19 passed; 0 failed; 0 ignored; 1185 filtered out (26 warnings). This is the focused keyboard set post-fix, superseding the pre-fix 10 passed recorded above.
- Wasm check (`cargo check`, wasm32 target) — PASS per receipt.
- `cargo test -p erpx-ui --lib` — 1199 passed; 2 failed; 3 ignored. The 2 failures are provisional sandbox failures, NOT a pass and NOT yet proven environmental: `pinned_prefetch_times_out_against_a_stalling_peer` (`foundation.rs:46810`) and `pinned_live_transport_accepts_matching_and_refuses_mismatched_fingerprint` (`foundation.rs:46658`), both `PermissionDenied: Operation not permitted`. Unsandboxed rerun of these two (or the full `--lib` suite) is pending.

Browser proof: none. No browser, Blitz-canvas, or DOM keyboard drive was run for this receipt, so FC-01 (disabled-element probe paths), FC-03 timing (deferred open-focus vs fast Escape), and rendered focus movement remain UNVERIFIED in a browser despite the focused unit pass and the wasm check pass. Next: land the unsandboxed rerun for the two `pinned_*` failures, then a wasm browser drive asserting `fx-review` / `fx-tasks` return focus per path.

## 2026-12-26 — P03-RENDER lib rerun at exact SHA `48a8963` (unsandboxed)

Tested SHA: `48a896340bfbd6e9c07cd39da7f80c21964dfcf9` (exact HEAD rechecked at evidence-write time; no Git mutation by this worker). Code under test unchanged: [foundation.rs](../../../../platform/ui/src/foundation.rs) sha256 `9f7b42d34afdaff482931d85bfdb6a486b63318f2fff4ba54f4ea706146eaead`, confirmed after the test and rechecked here.

Check (`RUSTC_WRAPPER=`, unsandboxed, loopback allowed): `cargo test -p erpx-ui --lib` — exit 0; `1201 passed; 0 failed; 3 ignored` in 10.26s. This supersedes the provisional result recorded above (`1199 passed; 2 failed`, both `pinned_*` `PermissionDenied` on loopback bind): the provisional history is retained above and is now resolved — the two failures do not reproduce unsandboxed at the tested SHA (1199 + 2 = 1201). Paths changed by the rerun: none; WIP preserved (30 dirty paths per receipt at test time; 29 `git status --porcelain -uall` lines rechecked here, including this evidence file). Risks: none from this run; dependency-crate warnings only; the build initially waited on the shared target lock before completing.

Still unverified: no browser, Blitz-canvas, or DOM keyboard drive was run in either receipt, so FC-01, FC-03 timing, and rendered focus movement remain UNVERIFIED (GUI unverified). The focused `focus` pass (19) and wasm32 check PASS above stand as recorded for their earlier tested SHA and dirty tree; the full `--lib` PASS here is the exact-SHA unsandboxed result only. Next: wasm browser drive per the prior section before any GUI verdict changes.
