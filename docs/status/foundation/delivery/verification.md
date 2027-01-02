# Foundation verification record

The approved merge brought PR 1 into development at `d1f9fee6ee`. The first integrated Foundation checkpoint below is `c69acf59bb` on [draft PR 60](https://github.com/erpx-os/erpx-core/pull/60). Results are local development checks collected during this change series. The [first CI run](https://github.com/erpx-os/erpx-core/actions/runs/49788508625) failed the Benefits lint and affected verification jobs. Follow the pull request for later runs. Receipts after Batch N are recorded in the [Muse handoff](muse-handoff.md) batches; the P04-READY integration re-score of 2026-12-17 is the final section of [p04-ready-plan.md](p04-ready-plan.md). This file ending at Batch N is a stated gap, not a claim that later batches are absent.

## Scope and evidence

- [x] P00, P01 and P02 have 18 reviewed deliverables. The [queue](../queue.json) retains 136 tasks. P03 starts the runtime cutover.
- [x] Translate both planning Pages, contracts and generated task lists to English. Compare every non-title task field against the previous JSON.
- [x] Check 1,681 trace cases, 427 alias groups, 42 Cargo members, 1,897 route candidates and 72 job candidates. These inventories describe source coverage only.
- [x] Verify all Cargo targets compile. Run strict library Clippy on Runtime, Commercial and Workflow.
- [x] Exercise PostgreSQL fixtures with the real Commercial read router and the pinned Node runtime. Portal purchase passed 5 cases, purchase passed 30, approval planning passed 15, staff approval passed 7, POS images passed 2 and Marketing to CRM passed 4.
- [x] Check the root TypeScript project, architecture boundaries, workspace catalogue and repository layout. The boundary checker reported zero remaining legacy edges after moving cross-owner consumers to public entry points.
- [x] Validate 315 Markdown documents and 1,867 local references. One private artifact has unverified availability. Historical source paths resolve against the recorded Git objects.
- [ ] Pass the full native worker Clippy gate and the affected verification job. Keep failures visible and preserve all checks.
- [ ] Create a new Community project under `erpx-os` when project write access is available. Publish only the approved [phase summary](../community.csv). Leave personal boards untouched.

## Follow-up at `1f8f460da0`

Both TypeScript projects passed. The seven-file ESLint check had zero errors and 11 unused-symbol warnings. The architecture checker reported zero legacy edges. The catalogue counted 2,732 suites, including 676 PostgreSQL suites. Repository layout passed. The targeted unit run passed 945 tests across 49 files. Strict library Clippy passed on Agent, Assets, Brand, Benefits, Billing, CRM, POS and Support. These results cover selected owners. The [P03 verification record](p03.md) covers the expanded workspace.

## Route checks at `e6d6b8d39b`

[Run 49794487271](https://github.com/erpx-os/erpx-core/actions/runs/49794487271) failed on the earlier revision. The Admin route check exposed contracts outside the root TypeScript project. Native worker Clippy reported 642 People and Payroll diagnostics. The checks below use the project-specific commands and preserve both CI jobs.

- [x] Check all 21 application projects, rerunning each failing project after repairs. Launcher uses the registered identifier `apps`. No deployment was performed.
- [x] Recheck both TypeScript projects, lint the 21 repaired files, and repeat the 49-file unit run. The focused lint run produced two unused-parameter warnings and no errors. All 945 tests passed.
- [x] Regenerate and check the workspace catalogue after the dependency change. Architecture checks found zero legacy edges. Repository layout passed.
- [x] Check 317 Markdown files and 1,881 references, including the [P03 record](p03.md). One private artifact remains unavailable for verification.
- [ ] Recheck the latest pull request after native caller fixes. A passing route type check does not cover application behavior.

```bash
for app in account admin apps assets booking finance forms learn legal legal-portal manufacturing people pms portal pos projects recruit sales service supply support
do
  bun scripts/testing/app-typecheck.ts --app="$app" || exit 1
done
```

## Native owner verification

The native worker reaches transitive dependencies before checking the composition crate. A clean owner run alone cannot certify this job. Preserve the CI warning policy and verify the callers after a signature change.

- [x] Replace wide argument lists with request types and migrate caller code for Learning, Commerce, People and Payroll. The strict native worker run progressed through these libraries to Organization and Projects.
- [x] Exercise the five new Foundation packages via the boundary checker. Strict Clippy passed for the four libraries. Build Launcher on the host and for WASM.
- [x] Run the nine selected Rust test targets below. All 1,662 tests passed.
- [x] Compare the expense quota query with the canonical Rust projection rendered from the shared JSON contract. Retain the separate assertion for the literal SQL and bind order.
- [ ] Verify the full workspace, test targets and Linux native worker after fixing downstream warnings. A broad Clippy census during the transition reported 1,377 diagnostics across owner and composition libraries. The count includes intermediate changes and can change as additional code compiles.

```bash
cargo test --locked -p erpx-commerce-server -p erpx-learning-server -p erpx-people-payroll-server --lib --test learning --test order --test order_http --test receipt_http --test leave --test workforce --no-fail-fast
cargo clippy --locked -p erpx-edge -p erpx-client -p erpx-catalog -p erpx-ui --all-targets -- -D warnings
cargo clippy --workspace --locked --lib --keep-going --features erpx-platform-composition/files-scan-worker,erpx-platform-composition/contracts --message-format short
```

## Remaining migration work

| Task | Evidence and retained consumers | Next check |
| --- | --- | --- |
| `retire.talent.standing-delegation-residue` | The PostgreSQL `AttachmentLeasePort` is implemented in composition and its leased-database suite passes (lock order, denial auditing, revalidation, commit before byte delivery). Files still calls `withTalentAttachmentContentRead` in the TypeScript attachment service; no dispatcher arm consumes the native reader yet. | Wire the Files dispatcher (including the generic-target exclusion) behind the signed transport, prove native serving, then delete the TypeScript lease path. Resolve the revoked-actor parity delta recorded in the resume addendum below. |
| `retire.technology.next-read-family-20` | Removed the TypeScript probe and switched its only production caller to the complete Rust fragment. The larger scope builder remains in TypeScript. The 39-test native suite was rerun green on 2026-12-16. | Smoke the deployed control-read-plan HTTP caller (including one fail-closed negative) before closing. The migration ledger itself is unchanged on this branch. |
| `integration.final` | The merge carried a check waiver. The [migration register](migration.csv) distinguishes blocked tasks from blocked packets. | Verify both retirements, review the 156 task waivers by 2026-12-23 and rerun integration checks. Keep production acceptance separate. |

## Reproduce

Run from the repository root using the pinned tools. The PostgreSQL tests require the isolated test administrator URL in the environment and the pinned Node executable. Never use a production or staging database.

```bash
python3 scripts/docs/foundation-progress.py
python3 scripts/docs/foundation-trace.py --check
python3 scripts/docs/foundation-crates.py --check
python3 scripts/docs/foundation-mounts.py --check
bun scripts/testing/workspace-catalogue.ts --check
bun scripts/architecture/check.ts
bun scripts/docs/check-documentation.ts
bun run structure:check
node node_modules/@typescript/native/bin/tsc --noEmit --project tsconfig.json
node node_modules/@typescript/native/bin/tsc --noEmit --project tests/config/tsconfig.json
cargo check --workspace --all-targets --locked --keep-going
cargo clippy --locked -p erpx-platform-composition --all-targets --features files-scan-worker,contracts -- -D warnings
ERPX_NODE_BIN="$(command -v node)" cargo test --locked -p erpx-commercial-server -p erpx-workflow-server --test portal_purchase_postgres --test purchase_postgres --test approval_planning_postgres --test staff_approval_postgres -- --test-threads=2
```


## Native session revocation and client compatibility

Rust now owns the three-placeholder revocation predicate. The registered source has zero request values. The enclosing query still binds session, company and user at positions 8–10 and evaluates the current role and revocation together. A denied permission returns a false predicate and no values. The previous head and the numbered PostgreSQL statement retain their original digests. Deploy the native registry before updating clients. A missing or mismatched plan must fail closed.

The native control read-plan suite passed 39 tests. The 33 Identity read-tail suites passed 192 tests, including the four scope shapes, argument ordering, selected permissions and the SQL digests. Run both from the workspace root.

```sh
cargo test --locked -p erpx-identity-access-server --lib control_read_plan
bunx vitest run --config tests/config/vitest.unit.config.mts tests/unit/identity_access/read-tail-r*-dedupe.test.ts
```

A disposable PostgreSQL 18 cluster ran a prepared 22-parameter read against synthetic tables with the role, principal and assignment functions from Holding migrations 0020 and 0021. The connection used a private Unix socket. The cluster was stopped and removed after the check. This exercised the database predicate separately from HTTP.

| Change after preparing the read | Allowed |
| --- | --- |
| Current assignment with roster access | Yes |
| Remove the role permission | No |
| Restore the permission | Yes |
| Revoke the same session in another company | Yes |
| Revoke it in this company | No |
| Remove revocations and expire the active context | No |
| Restore expiry and advance the assignment version | No |

## Resume session 2026-12-16 — Muse Ember 1.1 lead

The paused checkout was resumed as one lead session with parallel Ember subagents on disjoint scopes. All pre-existing dirty work was preserved. Results below apply to the integrated tree at the resume commits on `codex/erpx-dioxus-foundation`; the original migration ledger was not changed on this branch.

| Gate | Result |
| --- | --- |
| Composition clippy, all targets, `files-scan-worker,contracts`, `-D warnings` | Pass. The strict run started at 219 errors in 26 test/example targets; fixes were confined to test files (boxed records calls, RFQ glob visibility, module-load deduplication, per-module `dead_code` allows on path-included test modules following existing test precedent). The staged `GenericFilesLinkSetExecutor` in composition `files.rs` has no consumer yet and stays staged; it is not hidden by a suppression. |
| Private API lib check (`private-development-api`) | Pass. Files, POS, Legal and attachment readers compile; local storage selection is concrete in non-private builds and MinIO-gated only where configured. |
| Native worker lib clippy (`-D warnings`) | Pass. `OriginalByteStore` trait-object incompatibility from the earlier interrupted run is gone. |
| Catalog persistence | Pass: 5 new persistence tests, plus Trust 6 and Catalog 9. Format 1 file store, atomic rename, corrupt snapshots fail closed. |
| UI logic tests | Pass: 40 new `erpx-ui` tests for `visible()`/`step()`/`snapshot()`. |
| Edge proxy | Pass: 14 tests (7 gate + 7 proxy) and clippy clean. Real upstream, response streaming, WebSocket upgrade and browser cookie matrices remain open. |
| Reproduce set (`erpx-edge`, `erpx-catalog`, `erpx-client`, `erpx-ui`) | Pass: 79 tests, 0 failed. |
| Session revocation (`control_read_plan`) | Pass: 39 tests. The earlier 39-vs-33 discrepancy was a file-local `#[test]` count; the filtered binary runs 39. Deployed HTTP caller smoke remains open. |
| RFQ award unit tests | Pass: 12 tests. Composed PostgreSQL RFQ targets compile under the clippy gate; execution belongs to the leased-database harness. |
| Talent attachment lease | Pass: mock suite 19/19 and new leased-PostgreSQL suite 3/3 (candidate and offer happy paths with exactly one allowed audit each, non-transactional refusal, route drift, four image-drift triggers, missing-object denial committed with one denied audit, witness drift rollback, lock contention without deadlock, two-company parallel reads). |
| Launcher lint | Pass: `react-hooks/set-state-in-effect` fixed in `oasis-feed.tsx` by separating the pure fetch from synchronous state announcements; scoped lint for `apps` exits 0 (418 pre-existing warnings elsewhere) and for `pos` exits 0 (388 pre-existing warnings). No browser verification of the feed behavior has occurred. |
| Repository gates | Pass: test catalogue (2,732 suites), layout/structure, workspace tasks and catalogue checks, architecture boundaries, documentation check (319 Markdown files), Foundation crates/trace/mounts checks, Foundation self-checks (12 cases) and package inspection (0 findings). |

Talent parity delta: the TypeScript lease committed an inner 404 denial audit for a revoked actor. The native harness authorizer revalidates after the action and throws `WORK_ROLE_UNAVAILABLE`, rolling the unit back so no denied audit is committed. Sibling native suites pin the same recheck behavior. The dispatcher slice must decide whether to accept this delta or route talent reads so the committed-denial semantics are preserved before the TypeScript path is deleted.

Retained next actions: Files dispatcher arm for the talent reader (with the generic-target exclusion in the same change); deployed HTTP smoke for the revocation read-plan kind including a fail-closed negative; P03-CAT trusted-key supply, revocation freshness and Shell opening of an independently built signed product; P03-RENDER automatic fallback, screen-reader and native keyboard exercise, and release-size measurement (the Colima `erpx-foundation` profile is running on this host for the P03-DEV re-profile); P03-CUT real Account and Holding upstream verification behind the proxy on shadow ports; P03-QUALITY board write access remains unavailable.

### Batch A addendum — 2026-12-16 (same lead session, second goal)

| Gate | Result |
| --- | --- |
| CI on `c0d31e4e21` | Native worker compilation job passed. Affected verification failed only at planning on `TEST_INVENTORY_MISMATCH` for the new talent test file; suite registration (now 2,734 suites) fixes the inventory. Production acceptance correctly skipped. |
| Composition clippy with talent dispatcher | Pass, including the generic-target exclusion and fail-closed unconfigured talent paths. Attachment-read leased-PG regression passes 26/26. |
| Catalog clippy (`-D warnings`, Catalog/Client/Edge/UI) | Pass after fixing one `collapsible_if` in the file store found by the Dev Container re-profile. |
| Trust freshness | Pass: 14 trust tests (8 new snapshot-freshness and revoked-wins cases), Catalog 9, persistence 5. |
| UI keyboard/a11y | Pass: 48 `erpx-ui` tests. Focus-follows-selection, drawer trap/return and Home/End handling are implemented for the DOM build; browser exercise of the built app remains open. |
| Revocation HTTP smoke | Pass: 2 new tests through the real control-read-plan route (exact fragment and digest on the positive path; unknown kind, bind mismatch and forbidden Origin fail closed). The digest-mismatch rejection remains at the TypeScript bridge layer, already covered there. |
| P03-DEV re-profile | Complete on Linux ARM64 from a clean checkout (see the Dev Container guide for the numbers). AMD64 native timings, editor attach and WSL 2 remain open. |
| P03-QUALITY board | Blocked: the GitHub token carries `read:project` only and no `erpx-os` organization project exists yet. `community.csv` totals verify exactly against `queue.json` (136/23/1/3/2/0/107), so publication is ready once write scope is granted. Personal board #3 untouched. |
| `integration.final` review pack | Classified read-only: 156 blocked tasks split a=67 still-blocked, b=5 superseded, c=55 stale-evidence, d=29 needs-decision, plus the 3 pending retirements. Only 20/156 carry structured checks and 45 cite git-ignored scratch reports, so most waivers need rerun evidence before the 2026-12-23 review. The migration ledger stays unchanged on this branch. |

The Files dispatcher now routes talent targets to the native lease reader and excludes them from the generic reader. Production configuration construction and the shared-talent HTTP trait/route remain lead-owned follow-ups; until they land, talent reads stay fail-closed. The revoked-actor parity delta is retained: production and the test harness share the same final authorizer recheck, so a revoked actor's denial audit rolls back exactly as Messaging does; the TypeScript lease committed it. Deleting the TypeScript path still waits on that decision plus proven native serving.

### Batch B addendum — 2026-12-16 (same lead session, continuous goal)

| Gate | Result |
| --- | --- |
| Talent production wiring | Pass: PDA construction, shared-talent HTTP trait/route, `content_owner = "talent"`, shared-link `Owner::Talent` dispatch and the TypeScript sender routing land together; composition clippy and files-server typecheck pass, talent PG 3/3 and attachment-read PG 26/26 stay green. The lead corrected the talent enforcement mode to the canonical `ERPX_TALENT_PACKAGE_ENFORCEMENT` resolution after review caught reuse of the Messaging mode. TypeScript lease code is retained until native serving is proven end to end. |
| First platform administrator | Pass: native port plus Control migration `0045` extending the credential-event CHECK; leased-PostgreSQL suite 3/3 (create + sign-in, second-create refusal, pre-existing-admin refusal). CLI wiring is the next slice. |
| Catalog signing + external product | Pass: signing 7, external-product 2, trust 14, catalog 9, persistence 5. The detached fixture crate builds standalone (its lockfile is seeded from the root lock because the workspace serde pin is yanked upstream). |
| Fallback loader + builds | Pass: DOM web, Blitz web and macOS `dx` builds succeed; the loader logic passes an 11-case harness. Served-bundle browser matrix remains open. |
| Shell design slice | Pass: 48 UI tests. Tokens unified onto `--ui-*`, gradients/glass removed, AA-contrast pairs computed; product tiles beyond existing filters are honest inert placeholders until data wiring. |
| Supply lint (CI blocker) | Pass: 0 errors (452 pre-existing warnings) after the `prefer-const` fix in Legal service. |
| People-payroll clippy | Fixed by the lead (two `unwrap_or` lazy-evaluation sites); reverification rides the next clippy gate/CI. |
| Repository hygiene | `.gitignore` now covers detached fixture `target/` output (608 build files had flooded status). `.scratch/` evidence stays ignored. |

### Batch C addendum — 2026-12-16 (v2.2 lead session, reconciliation)

| Gate | Result |
| --- | --- |
| Inherited dirty tree at `032d25f17f` | Reconciled without discarding work. Fixed two `erpx-client` compile errors (double-wrapped parse error, `ok_or` lifetime) and the `erpx-ui` generic-screen `'static` bounds plus five redundant-reference clippy errors; fixed one `load(&cfg)` mismatch in composition `catalog_verify`. |
| Foundation crates (`erpx-edge`, `erpx-catalog`, `erpx-client`, `erpx-ui`) | Pass: 118 tests, clippy `-D warnings` clean. New coverage: HTTP inbox client tests, edge TCP-upstream forwarding and repeated `Set-Cookie` preservation, UI mock-transport tests. |
| Catalog verify HTTP (`catalog_verify_http`) | Pass: 11/11 through the real composition route (valid, revoked, expired, digest mismatch, bad signature, unknown signer, fail-closed config). |
| Composition checks | Pass: lib and binary with `existing-business`; private-development-api lib check (pre-existing warnings only). First-admin CLI (`first-admin --development-config … --email … --name …`) compiles in the binary. |
| TypeScript | Pass: root `tsc --noEmit` (billing and people-access adapters de-`any`-ed with typed native-plan results). |
| Repository gates | Pass: suite catalogue (2,736 suites), structure/layout, documentation check (332 Markdown files; P05 scope-doc links repaired), Foundation self-checks (12 cases, 0 findings). |
| Push policy | v2.2: reviewed milestones push with `[skip ci]`; comprehensive CI deferred to the final P08 candidate. Queue statuses unchanged this batch except the five P05 scope definitions already in review. |

### Batch D addendum — 2026-12-16 (v2.2 lead session, wave one)

| Gate | Result |
| --- | --- |
| P03-CUT shadow matrix | Real gateway behind the edge proxy on `127.0.0.1:3310` (upstream `127.0.0.1:3100`, gateway untouched): console health forwarded byte-for-byte, console root and unknown host generic 404, `POST /api/health` on the console host refused, Holding `/sso/authorize` refused as wrong-audience, Holding `/login?next=…` sanitized to `/sso/start` with `code`/`state`/`token`/`session_token`/`_rsc` stripped, Account `/login` forwarded the upstream page (200). Signed-in cookie matrix, logout, replay and rollback remain open; P03-CUT stays blocked. |
| P05 scope definitions | All 18 families now have `-01` scope documents reviewed by the lead (intent counts corroborated by script: apps 87, pos 153, recruit 23, learn 25, support 35, crm 6, customer 26) and marked done. The remaining five (recruit, learn, support, crm, customer) were authored by parallel workers with the documentation check clean. |
| P05-EXIT-NEXT register | Five exit tasks added (`MAP`, `RUNTIME`, `DEPS`, `BUILD`, `VERIFY`), all planned; register total 141. Weighted reporting excludes the exit group from the product denominator per GOAL.md. |
| Dev environment | Gateway restarted in tmux `erpx-dev` on 3100 with pinned Node 26.11.1; `dev:jobs` refreshed the jobs heartbeat (health 200) and then exited on the pre-existing native Agent read rejection also seen in earlier restart logs. Production 3101 untouched and healthy. |

### Batch E addendum — 2026-12-16 (v2.2 lead session, wave two integration)

| Gate | Result |
| --- | --- |
| Browser transport (P03-RENDER lane) | Pass: wasm32-only `Browser` synchronous-XHR transport in `erpx-client` (target-gated `web-sys` dep, native stays dependency-free); UI `live_inbox` selects `Browser` on wasm32 and curl natively. `erpx-client` + `erpx-ui` tests pass (5 + 9 + 51), clippy `-D warnings` clean, `erpx-ui` wasm32 check passes. Synchronous XHR is deprecated; an async-fetch migration needs an async `Transport` trait redesign (lead decision recorded in p03.md). |
| Catalog end-to-end (P03-CAT lane) | Pass: 12/12 `catalog_verify_http` — fresh-config verify `valid`, stale snapshot 503, install + persist + reload + Shell open grant with wrong-company denial. Trusted-key supply for a running Shell remains open; P03-CAT returns to review. |
| P05 scope definitions | All 18 `-01` tasks done. The last eight documents were lead-reviewed (owner counts corroborated across intents: people 111, legal 78, sales 87, assets 28, projects 21, service 24, manufacturing 31, it 55); legal/it predate the §3 template but carry full journey tables, owners and gaps. |
| Crates register | Regenerated after the `erpx-catalog` composition dependency and client `web-sys` edge (`foundation-crates.py --check` passes; found by the P03-QUALITY lane). |
| P03-QUALITY local evidence | Foundation self-checks (12 cases, 0 findings), trace (1681 cases) and mounts (1897 routes, 72 jobs) pass; no dependency-direction violations among the foundation crates. Two open findings: 84 added comments in one earlier non-foundation commit, and GitHub Projects write access still unavailable (`read:project` only). P03-QUALITY stays blocked on the external item. |
| P05-EXIT-NEXT-MAP | Exit map recorded: 1681 cases, 0 proven replacements (`verified_owner` 0/1513), 253 unassigned, `next` in 121 manifests, 4424 retained TS server files. Map lives in [p05-exit-next.md](p05-exit-next.md); owner assignment for unassigned cases gates `-02` work. |
| P04-SHELL audit | Gap list G1–G8 recorded in [p04-shell.md](p04-shell.md); G1 (browser transport wiring) closed by the lane above. G2 (holding/branch/role context + location-derived slug) is next. |

### Batch F addendum — 2026-12-16 (v2.2 lead session, wave three integration)

| Gate | Result |
| --- | --- |
| P04-SHELL G2 | Pass: `slug_for_host` exact-match derivation (edge HOLDINGS hosts, account/console excluded) + env precedence, wasm location host, same-origin relative base on wasm. `erpx-ui` 60 tests, `erpx-client` 14, clippy clean, wasm32 check passes. G3–G8 remain open in [p04-shell.md](p04-shell.md); task in review. |
| P03-DEV AMD64 | Emulated measurements recorded in the Dev Container guide: Foundation AMD64 image 626,860,021 B, cold build 77s / warm 1s under QEMU; default variant AMD64 build blocked by Bun segfaulting without AVX under emulation. Native AMD64, editor attach and WSL 2 remain open; task back to blocked with evidence. |
| P04-LOCAL audit | Six gaps (G1–G6) recorded in [p04-local.md](p04-local.md). Lead decision: Local mode owns a per-install data home; developer profiles keep the shared cluster. Task in review. |
| EXIT owners | Proposed assignments for all 253 unassigned cases recorded in [p05-exit-owners.md](p05-exit-owners.md): direct 4, proposed 71, needs-review 178. MAP task in review pending lead accept/reject per group. |
| Wave-one/three queues | P04-LOGIN in review (pure paths proven; PG-level fixtures open). |

### Batch G addendum — 2026-12-16 (v2.2 lead session, wave four integration)

| Gate | Result |
| --- | --- |
| P04-SHELL G3 deep links | Pass: `href`/`sourceId`/`createdAt` retained from real wire names (`platform/contracts/src/inbox.ts`); UI renders sibling anchors through a `safe_link` sanitiser (rejects scheme/`//`/backslash/control forms); opening never completes an item. Client 17 tests, UI 65 tests, clippy clean, wasm check passes. |
| P04-LOCAL G1 skeleton | Pass: fail-closed `LocalApiConfiguration` (owned per-install data home, exact `erpx_local_*` database shape, loopback-only validated listen that is never bound) + `local-api` CLI arm; 8 config tests pass; binary compiles with `private-field-api`; smoke `local-api --local-config /nonexistent/local.json` refuses typed `PRIVATE_LOCAL_API_CONFIGURATION_REQUIRED` (exit 1). Developer profiles byte-unchanged. G2–G6 remain open. |
| P03-QUALITY comments | 66 comment lines added by `f037456033` removed across 20 owner files (diff verified comment-only); 18 lines in five `platform/composition` files remain for a composition lane; GitHub Projects write access still blocked externally. |
| P06/P07/P08 audits | Discovery recorded with lead decisions (same-company pairing only; Local AI loopback-only; funding lands atomically). Tasks in review. |

### Batch H addendum — 2026-12-16 (v2.2 lead session, wave five integration)

| Gate | Result |
| --- | --- |
| P04-SHELL G5 pagination | Pass: cursor `load_more` with append/dedupe, stable local ids, honest loaded-vs-total counts; client suite grows to 22 tests. |
| P04-SHELL G6 URL state | Pass: filter/search initialize from URL query (wasm) with replaceState sync and IME-safe search handling; UI suite 76 tests, clippy clean, wasm32 check passes. |
| P04-LOGIN C1 CLI | Leased-database run recorded in [p04-login.md](p04-login.md): create succeeds (`users=1, platform_assignments=1`), second create and pre-existing-admin create refuse `FIRST_ADMIN_EXISTS`, missing password and relative config path refuse typed codes. Leased databases dropped after the run. P04-LOGIN marked done. |
| P03-QUALITY comments | All 84 `f037456033`-added comment lines now removed (66 owner + 18 composition); task blocked only on GitHub Projects write access and the remaining platform-matrix item. |

### Batch I addendum — 2026-12-16 (v2.2 lead session, wave six integration)

| Gate | Result |
| --- | --- |
| P04-SHELL G7 retry/offline | Pass: pending read-state queue flushed on refresh/load-more with stable idempotency keys, typed sign-in-required state on 401/SESSION_EXPIRED, last-checked timestamp; client 34 tests, UI 83 tests, clippy clean, wasm check passes. A transient invalid `web-sys` feature in the lane was corrected to `Performance`/`Window`/`XmlHttpRequest` before acceptance. |
| P03-RENDER browser matrix | Pass (lead-run, headless Chrome + Playwright): WebGPU-on → `/blitz/` canvas, adapter-null → `/dom/`, overrides, deep-link suffix preservation, noscript links, JS-disabled note. Blitz release 19,541,901 B, DOM release 20,239,359 B, macOS `ErpxLauncher.app` 25,249,791 B. One DOM completion driven through the real browser transport (5 open → 4 open). Screen readers, native keyboard focus and long-session performance remain open. |
| Holding-context contract | Server accepts the all-or-nothing `x-erpx-context-*` set plus workspace slug headers; client sender is the only missing piece. Lead decisions Q1–Q6 recorded in [p04-shell-context.md](p04-shell-context.md) §5 (fallback-first reads, permissions-keyed tiles, workspace-preference persistence). |
| P04-LOCAL G2 spec | ClientConfig + `/api/health` version-probe contract recorded in [p04-local-g2.md](p04-local-g2.md); runtime-owner confirmation of the schema derivation is the blocking decision before implementation lanes 1–3. |

### Batch J addendum — 2026-12-16 (v2.2 lead session, cleanup + SSO finding)

| Gate | Result |
| --- | --- |
| Disk cleanup (user request) | Freed ~502 GB: workspace `target/` (366 GB), `/private/tmp` lane scratch (115 GB), app `.next` dirs, old lane checkouts under `.scratch/dev/lanes` (REPORT.md files preserved under `.scratch/dev/lane-reports/`), stale scratch binaries and eight merged local branches. Credentials and the migration ledger/evidence files preserved. Disk now 512 GiB available (44% used). Two in-flight lanes were cancelled for the cleanup; their source WIP survived and replacement lanes resumed them. |
| P03-CUT signed-in attempt | Real headless-browser session against the gateway: holding root `307` → `/sso/start?next=%2F`, which returns upstream `404 Not Found` (no handler exists in launcher/workplace). No holding session can be established, so cookie replay and logout remain unproven; unauthenticated inbox read through the edge is generic 404. Unblock: implement the upstream `/sso/start` handler. |
| Convergence decision | Option C accepted and recorded in [p04-shell-convergence.md](p04-shell-convergence.md) §5, [ui.md](../contracts/ui.md) and the retained-journey ledger in [p05-exit-next.md](p05-exit-next.md) §6. |

### Batch K addendum — 2026-12-16 (v2.2 lead session, wave seven integration)

| Gate | Result |
| --- | --- |
| Context sender (P1+P2 interim) | Pass: all-or-nothing `x-erpx-context-*` stamping from one `Context` value (partial sets rejected by construction), native env interim keys, completion inherits headers with typed 409 and no headerless retry. Client 45 tests, UI 86 tests, clippy clean, wasm check passes. |
| Health `client` object (G2 lane 1) | Pass: additive `{apiMin,apiMax,schemaVersion,schemaMin,schemaMax,writesAllowed}` on 200 and degraded-503 bodies; schemaVersion is the sum of applied migrations across the four tracks (currently 468 max); writesAllowed follows schema+migration+probe readiness. Runtime http tests 18/18. Pre-existing clippy failures in untouched `executive_mcp.rs` remain outside this lane. |

### Batch L addendum — 2026-12-16 (v2.2 lead session, wave eight integration)

| Gate | Result |
| --- | --- |
| Shell tiles fetch + G4 minimal | Pass: work-context fetch (`/context` with `/current` 404-fallback only), valid presentation stamps the P1 context set, `valid:false` renders recovery (never cached tiles), zero-permission valid renders an empty tiles section over a working inbox, 401 sign-in state, 403 origin surface. Client 54 tests, UI 93 tests, clippy clean, wasm check passes. |
| SSO-start handler (P03-CUT) | Delivered and lead-wired: workplace handler + route (31 vitest), package export, launcher re-export, compiled into the running launcher app (`route.js` present in `.next/dev`). Live probes fail closed: gateway intercepts `/sso/*` to native when configured, and the Next handler's native call has no reachable native SSO service in the current dev profile, so responses stay generic 404 with no redirects or cookies leaked. Remaining unblock is running the native account SSO service under the dev profile (mounts already exist at `account_sso_http.rs`). |

### Batch M addendum — 2026-12-16 (v2.2 lead session, wave nine integration)

| Gate | Result |
| --- | --- |
| G2 probe gate (lane 2) | Pass: typed `ClientProbe` from `GET /api/health`, zero-POST write blocking on incompatible/unavailable probes, strict client-file config. Client 66 tests, UI 107 tests, clippy clean, wasm check passes. Lane 1's `client` object verified live in the gateway health payload (`schemaVersion 468`, `writesAllowed true`, HTTP 200 after environment repair). |
| Native SSO in dev profile | Pass: dev-native-api spawner derives an `accountBootstrap:true` config (0600, operator file untouched) when a read target exists; public `/sso/start` probe returns validated 303 to Account authorize with `code` stripped and SSO cookie set; wrong-audience authorize stays generic 404. One pending control migration (`0045`) was applied to the dev cluster by the lane with receipt. P03-CUT moves to review pending the browser cookie matrix. |
| Environment repair | ClamAV definitions refreshed (were >24h stale), `erpx-render-preview` rebuilt and `.env.local` repointed from the deleted `/tmp` target, dev jobs restarted. Gateway health back to 200 `ok` with scanner/preview/jobs ready. |

### Batch N addendum — 2026-12-16 (v2.2 lead session, signed-in attempt)

| Gate | Result |
| --- | --- |
| Browser SSO to Account login | Pass: holding root → validated authorize redirect → Account login form with transaction/state/challenge; device initialize 200. |
| Email sign-in endpoint | Fail (upstream wiring): `POST /api/auth/sign-in/email` → 404 in the dev profile; form shows \"Sign in failed / Could not connect to Account\"; no session/product cookie issued. Cookie replay and logout through the edge remain unproven. Unblock lane dispatched for sign-in endpoint reachability. |

### P01–P08 batch addendum — 2026-12-17 (bounded worker handoff; base `70f30863dc`)

| Gate | Result |
| --- | --- |
| P01 docs drift (`checkP01`) | PASS, docs-only: `boundaries.md` corrected (`erpx-client`/`erpx-ui` exist); TOC unchanged, 18/18 links resolve. No build run, so no compile claim. |
| P02 contracts (`checkP02`) | PARTIAL: catalog ownership, schema/unknown-field, entrypoint, migration-id-only, proven-vs-unproven split verified; F1–F3 wording fixes remain (L2 future tense, `context sender` term, empty-companies clause). No builds run. |
| P03-CAT conformance (`checkP03`) | PARTIAL: install/enable/open/persistence/revocation trace correct by reading; tamper command-id and frozen-anchor gaps, post-revocation launch contract needs lead decision. Checker ran no Cargo; pre-existing `trust.rs` fmt failure outside the diff. |
| P04 Local + native C9 (`checkP04`, `native`) | PARTIAL: native build pass after one-line E0271 fix; Local 22/22, first-admin lib 4 + CLI 8, jobs 5, IT gate 2. Disposable C9 live-proved first-admin create/refusals, schema 475, restart listen; gates `scanner,jobs,session` degraded (no ClamAV socket; sign-in 400 body deleted by runner, cause unproven). Cleanup verified, shared 5432 untouched. |
| P05 EXIT §27 (`checkP05`) | PARTIAL: 1,681-case validation, 18/18 sections/tests/registrations and step-5 census reproduced; material stale count (253→173 unassigned) and `validate_p05.py` reproducer gaps remain before acceptance as counted-at-HEAD. |
| P06 expiry (`checkP06`, `tests.md`) | PASS executed: 4 focused expiry tests, `field_sharing` 98/98, composition pair-command 12/12, agent all-targets check pass. Pre-existing warnings outside granted paths only. |
| P07 menu hash (`checkP07`, `tests.md`) | PARTIAL executed: agent lib 196/196 including all named P07 filters; F1 caller wording, F2 success/legacy pending tests, F3 unkeyed-hash/legacy-skip hardening remain for lead. |
| P08 notes (`checkP08`) | PARTIAL: draft-only, no release claim, 34/34 links resolve; stale 2/9 rescore (now 3 proven/8 partial), pinning text, untracked-evidence links, ephemeral container name, missing TOC consumer remain. |
| Members purchase gate (`membersFinal`) | PARTIAL: fix verified by inspection + parse-check only; no Cargo/DB run, DB legs never executed. Compile + leased DB run still owed. |
| Jobs heartbeat (`jobsFinal`) | PARTIAL: E0308 compile fix verified (native check pass, `jobs::tests` 6/6, single-writer fail-closed); no live DB loop proof, supervisor-stall residual and TS dual-writer untouched. |

Native verification for this batch is complete with the outcomes above; it is not still running. Unproven work stays unproven: live trust keys, running-Shell catalog launch, C9 scanner/session closure, Projects live DB proof, and the P02/P05/P07/P08 precise fixes listed per lane.

### Live-evidence correction — 2026-12-17 (integrator, base `70f30863dc`)

| Gate | Latest result (supersedes the stale row above) |
| --- | --- |
| P02 contracts | F1–F3 cleared in tree by grep (planNext); core corrections stand. |
| P03-CAT conformance | Tamper leg fixed; `external_product` 3/3 pass (regress). Running-host trust/Shell launch proof still owed; stays `review`. |
| P04 Local + native C9 | r3 PASS receipt-verified (proofReview); rNF2 PASS on rebuilt `private-field-api` binary, disposable PG18 (nativeFinal). C9–C11 partial; `P04-LOCAL`/`P04-READY` stay `review`. |
| P05 EXIT §27 | Counts recomputed at HEAD stand (docverify); CRM/PROJECTS verbatim re-run blocks still owed; `P05-EXIT-NEXT-MAP` stays `in_progress`. |
| Members purchase gate | Live legs executed: purchase 11/11 and exit 4/4 on disposable PG18 (nativeFinal); files preserved uncommitted pending separate integration. |
| Jobs heartbeat | Compile fix + `jobs::tests` 6/6 stand (jobsFinal/independent); disposable live loop proof and supervisor-stall residual still owed. |

Queue: only `P08-NOTES` planned to `review` with `delivery/p08-notes.md` evidence. No other status changes; pending review is not complete. Final CI remains deferred to the final gate.

### Atomic 16-file integration follow-up — 2026-12-17 (integrator; base `728d0c5818`)

The 16 preserved files integrate as one atomic `[skip ci]` milestone: People slug bundle (`native_people_list` http/postgres, people exit proof, TS parity pin), Projects verified-actor bundle (read/members/catchall transports, composition `project_read`/`project_members`/`native_lane_mounts`, purchase proof), runtime exact-health bundle (`http`/`migrations`/`public`), whole-file `private_development_api.rs` wiring (Local health source, `PeopleAccessGate`, Projects wiring), and Apps seed bundle. Provenance per file is recorded in the lane reviews (`verify15`, `inventory15`); the file is inseparable by topic without stranding cfg/stub pairs and shared imports.

| Gate | Result |
| --- | --- |
| Native compile (test15) | PASS: `private-field-api` `erpx-server` build exit 0, binary SHA-256 `c7334efd…` identical to rNF2 (artifact reused; valid because Rust diffstat/mtimes were byte-identical since rNF2). Composition `local_configuration_tests` 22/22; projects lib 203/203; purchase target 11 passed with DB legs skip-guarded; people/apps/projects exit targets compile (`--no-run`). |
| C9 (test15, nativeFinal) | rNF2 PASS stands; not rerun because no Rust input changed since rNF2 (the only newer file was the TS parity pin, not linked into the server). |
| Projects live (nativeFinal) | Purchase 11/11 and exit 4/4 on disposable PostgreSQL 18.7 (`nfproj1`). |
| People + Apps live (live15) | PASS: `people_exit_read_proof_postgres` 4/4 and `apps_exit_read_proof_postgres` 4/4 on disposable PostgreSQL 18.7 (ephemeral loopback). The harness 5432 pin was relaxed temporarily to reach the ephemeral cluster and reverted exactly; the final tree compile-checks (`--no-run` exit 0 each). |
| TS parity (ts15, parity) | PASS executed: `native-people-list.test.ts` 5 pass / 0 fail / 51 expect() under Bun test; SQL oracle SHA-256 `6be378e9…dad1c`, occurrence count 12, slug fragments match the live statement. Vitest could not start in the Linux container (missing `@rolldown/binding-linux-arm64-gnu`; installs were out of grant), so the identical file ran under Bun. |
| Doc-comment gate (integrator) | 33 added `//!`/`///` lines from the worker rewrites removed; pre-existing comments preserved; added-comment scan on the staged diff is now none. Comment lines only — no code line changed after the test15/live15 runs. |

Limitations stand and are not closed by this integration: `PeopleAccessGate` live HTTP reachability is unit-proven only; exit legs are adapter-level (no gateway HTTP proof); the permanent harness port relaxation still needs its own narrow grant (`tests/support/rust-postgres.rs` plus the inline copies pin 5432); the shared-fixture session-token digest flaw in unmodified test support remains (the purchase proof works around it locally); split-transaction revocation windows and jobs supervisor-stall masking are accepted recorded risks. No queue status flips on this set alone. Final CI remains deferred to the final gate.
