# Muse Code handoff for ERPX Foundation 1.5

On every resume, apply [Dev Container first](../../../../GOAL.md#dev-container-first) to all grants. Continue the [P03 infrastructure checklist](p03.md#container-first-rollout) from evidence. No private data belongs in this handoff. For current Foundation execution follow the [parallel work and final CI policy](../../../../GOAL.md#parallel-work-and-final-ci-policy). The lead pushes each reviewed milestone with `[skip ci]` and verifies its remote SHA. Use focused checks until the integrated P08 candidate, then push the final verified candidate without the skip marker. Earlier CI and push procedures are historical.


## Current entry point

Use the [continuous goal](../../../../GOAL.md) and [live register](../queue.json). Read the newest dated evidence at the end of this file, [verification](verification.md) and [P03](p03.md) before interpreting older instructions. The first handoff was resumed. Its unpublished commit, dirty file counts, failing jobs and commands describe an earlier checkout. Never roll back to match it.

At commit `c0d31e4e21` the first integration batch had landed on the Foundation branch. On 2026-12-16 the checkout subsequently showed edits in Identity Access, Files composition, catalog trust, Foundation UI and tests. Inspect current writers and diffs before assigning these areas. File presence alone proves neither completion nor ownership. Check the final candidate at the final CI gate. Append future handoffs below the latest entry.

## Historical pause and initial recovery

**Stopped at the owner's request on 2026-12-16, Asia/Bangkok.** This is a snapshot for the [master goal](../../../../GOAL.md). Use Muse Ember 1.1 for the lead and all subagents. No work has been assigned to the next session. The last running local Clippy command was interrupted deliberately. Its partial output is inconclusive.

## Recover this exact checkout first

| Item | State before writing the handoff |
| --- | --- |
| Checkout | `/Users/fluke/Desktop/Work/erpx` |
| Branch | `codex/erpx-dioxus-foundation` |
| Development baseline | `d1f9fee6ee1be2b888a6421271c0c0aa555f23da`, migration merged with an explicit exception |
| Local HEAD | `4543345724b384ef921e0e6440ede85875aa439b`, native revocation predicate, local only |
| Last verified remote | `b555399b4b9b54d79068bcac22cd8ab676bbf18a`, deferred PMS writes and route tests |
| Review | [Draft PR 60](https://github.com/erpx-os/erpx-core/pull/60) and [failed run on the older remote](https://github.com/erpx-os/erpx-core/actions/runs/49802314636) |
| Uncommitted implementation | 820 tracked files changed and two new Rust support files. Goal and handoff documentation are additional local changes. |
| Untracked test sources | `tests/support/procurement/rfq-designated-step.rs` and `tests/support/procurement/rfq-request-access.rs` |

- [ ] Confirm the branch, HEAD, upstream and live writers. Preserve all tracked and untracked work. A diff alone omits the two support files. Do not reset, clean, switch, blindly pull, or create another worktree. Do not terminate unrelated Muse sessions.
- [ ] Review the local changes before assigning ownership. Commits and the PR do not contain the complete Rust integration work. Keep the migration ledger intact. Use the [Foundation handoff rules](handoff.md) and one central lead.
- [ ] Record the new baseline and worker scopes. Review changes by owner and commit coherent, verified groups only. Never stage local logs, credentials, compiler output or private evidence.

```sh
git status --short --branch --untracked-files=all
git rev-parse HEAD
git rev-parse '@{u}'
git log --oneline '@{u}..HEAD'
git diff --stat
git diff --cached --stat
git ls-files --others --exclude-standard
git diff --check
```

## Progress at the stop

| Phase | Reviewed state | Next decision |
| --- | --- | --- |
| M00 | 5 done, 1 waived | Keep the approved merge exception visible until migration evidence is complete. |
| P00–P02 | 4/4, 6/6, 8/8 | Inventory, architecture and contracts reviewed. These counts do not certify production behavior. |
| P03 | 0/5 done, 2 in review, 3 blocked | Use the [runtime checklist](p03.md) and verification steps below. |
| P04 | 4 planned | Account login, Shell, local and LAN modes, readiness. |
| P05 | 90 planned | Parallel product delivery after P04-READY. |
| P06–P08 | 5, 4 and 4 planned | Federation and separation, AI and licensing, beta matrix and release decisions. |

[queue.json](../queue.json) owns status. [progress.md](../progress.md) is generated. The [verification record](verification.md) gives earlier check scopes. Results below apply only to the indicated revisions or working snapshots.

## First parallel batch after the owner resumes

The single lead session owns integration, shared files, root manifests, the lockfile, CI, the queue and Git. Assign a unique ID, base SHA, allowed paths, excluded paths, test command and return condition to each Ember worker. Assign one writer per file and resource. Workers must report changed files, evidence and any caller outside their scope. No nested agents or worker Git writes. Serialize Cargo commands on the shared target and route cross-owner changes back to the lead. Select `muse-ember-1.1` for both roles. Start subagents with the following command.

```sh
muse exec --model muse-ember-1.1 "Read AGENTS.md and GOAL.md. Work only on <task ID> at <base SHA> in <assigned paths>. Preserve all existing work. Run <focused check>. Report the diff, evidence, blockers and external callers. No nested agents or Git writes."
```

### 1. Finish the native worker build

- [ ] Rerun the interrupted strict check first. The previous complete run in `.scratch/dev/f12/c12.log` found that `OriginalByteStore` was incompatible with trait objects. The subsequent local change restored concrete types, selected local storage outside the private API and gated POS MinIO reads. `c13.log` was interrupted. Check Files, POS, Legal and attachment readers for missing types, correct local fallback and unchanged authorization. Do not treat older diagnostic counts as current.
- [ ] Check `platform/composition/src/{files_object_store,files,pos_images,records,records_command,routine_commands,manufacturing_posting_prereq,manufacturing_posting_setup}.rs`. Verify both worker and private API builds. Inspect every new feature gate against its actual consumers. Avoid excluding business logic, hiding tests, adding lint suppressions or making private APIs public to pass checks.
- [ ] Verify RFQ test-only modules included through Rust path attributes. Eight modules now compile through integration targets instead of unused library declarations. Verify the two new support files, the RFQ award unit test and four composed PostgreSQL targets. Review all caller changes across Finance, IAM, Inventory, Operations, Legal, PMS, Procurement, Collaboration and Files. Check the staff settings parity tests retained in Work Projection.
- [ ] The earlier private build found missing imports in two alert workers and three routine-command errors. The local fixes restored the feature-specific imports, repository trait and boxed routine input. Rerun against the latest tree. Inspect `priv1.log` and `priv2.log` for context only.

```sh
export RUSTC_WRAPPER=""
export PKG_CONFIG_PATH="$(brew --prefix libarchive)/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
cargo clippy --locked -p erpx-platform-composition --all-targets --features files-scan-worker,contracts --keep-going --message-format short -- -D warnings
cargo check --locked -p erpx-platform-composition --lib --features files-scan-worker,contracts,private-development-api --message-format short
cargo check --workspace --locked --all-targets --keep-going --message-format short
bun scripts/testing/native-worker-toolchain.ts check
bun scripts/testing/native-worker-toolchain.ts clippy
```

The export using Homebrew is macOS-specific. The wrapper override was local because sccache returned a permission error. Keep the default Cargo target. Existing repository-wide formatting drift remains. Review formatting on changed paths without rewriting unrelated files.

### 2. Fix Launcher and rerun affected verification

- [ ] The older remote job failed on `react-hooks/set-state-in-effect` in `platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/home/oasis-feed.tsx`. The local partial fix keys the session by API and clears results when changing filters. **Focused lint still fails** at the effect calling `load()`, which sets loading and error synchronously. See `.scratch/dev/f12/feedlint.log`. Separate initial request completion from user-triggered loading state. Test rapid filter changes, response ordering, cancellation, retry, pagination, reply drafts and switching companies. No browser verification of this partial fix has occurred.
- [ ] Earlier checks passed for all 21 route typechecks, 1,993 tests across 120 TypeScript suites, POS lint with warnings, and 192 Identity tests across 33 suites. Later changes require fresh verification. Keep Rust test files out of Vitest. Run the CI-selected affected checks from the current diff.
- [ ] Repeat workspace inputs, architecture, catalogue, structure and docs checks. Regenerate derived files from their source. Check the next GitHub run against the exact pushed SHA and record both job results.

```sh
bun scripts/testing/scoped-lint.ts --app=apps
bun scripts/testing/scoped-lint.ts --app=pos
bun scripts/testing/workspace-tasks.ts --check
bun scripts/architecture/check.ts
bun scripts/testing/workspace-catalogue.ts --check
bun run structure:check
bun scripts/docs/check-documentation.ts
python3 scripts/docs/foundation-progress.py
python3 scripts/docs/foundation-crates.py --check
python3 scripts/docs/foundation-trace.py --check
python3 scripts/docs/foundation-mounts.py --check
python3 scripts/testing/foundation/check.py --self-test
python3 scripts/testing/foundation/check.py
```

### 3. Close migration exceptions with evidence

- [ ] `retire.technology.next-read-family-20` advanced in local commit `4543345724`. Rust owns the full revocation fragment. The former TS helper was removed. The outer scope builder remains in TS. The previous head remains for N−1. A native suite passed 39 tests and the isolated PostgreSQL predicate check passed seven scenarios. See [the results](verification.md#native-session-revocation-and-client-compatibility). Review the wider consumer inventory, permission changes and the HTTP caller before closure. The local disposable test script is `.scratch/dev/f12/iam-db.py`.
- [ ] `retire.talent.standing-delegation-residue` still uses `withTalentAttachmentContentRead`. The Rust application port passed 19 mock tests. Implement the PostgreSQL `AttachmentLeasePort`, integrate the Files dispatcher, preserve lock order, revalidate identity, permission and source images, retain denial evidence, and commit before releasing bytes. Prove rollback and races on disposable PostgreSQL before removing the TS path. Local investigation notes are in `.scratch/dev/f12/fileslock.md`.
- [ ] `integration.final` remains open. Review the [migration register](migration.csv), including the 156 blocked tasks and overlapping packet inventory, by 2026-12-23. Do not count a waiver as acceptance.

### 4. Resume P03 in separate scopes

- [ ] P03-CAT is in review. Commit `97ac29791e` added native Ed25519 validation. Persist the registry, supply actual trusted keys and revocation data and open an independently built signed product from Shell. The signed fixture alone cannot prove deployment.
- [ ] P03-RENDER is in review. The mock inbox was exercised in native macOS, Blitz WebGPU and the separately built DOM fallback at 360, 768 and 1440 pixels. The focused Rust run passed 27 tests. Verify automatic fallback, screen readers, keyboard, release size and real state. Preview images are local under `.scratch/dev/f12/` as `blitz1440.png`, `screen360.png` and `after.png`.
- [ ] P03-CUT is blocked. The edge executable still uses an empty upstream. Keep the existing gateway until Account, Holding, signed-in and denied flows, cookies, logout, replay and rollback have passed.
- [ ] P03-DEV is blocked. Linux ARM64 in the dedicated Colima profile `erpx-foundation` passed the earlier 21-test run. Check the profile state before reuse. Verify Linux AMD64, WSL2, editor attach and clean-fork cold and warm builds. See the [Dev Container guide](../../../../.devcontainer/foundation/README.md).
- [ ] P03-QUALITY is blocked by integration, CI and project sync. Last observed GitHub permission was `read:project`. When write access is granted, create a new public Community board under `erpx-os` using [community.csv](../community.csv). Leave personal board #3 untouched. No Community board was created.

## Operating limits

Keep the existing development gateway on 3100, the private production service on 3101 and PostgreSQL on 5432. Do not touch staging, retired databases, reserved ports, Cloudflare routes or production configuration. Do not run full production acceptance. Follow AGENTS.md for authorized end-of-work checks once execution resumes. No fresh service verification was performed during the stop. Local scratch paths are optional evidence and never belong in Git.

For every batch, record the exact source revision, changed paths, tests and outcomes, retained consumers, blockers, reviewer and next action. Only the lead session may accept reviewed work and advance the register. Obtain separate approval for release.

## Resume addendum — 2026-12-16 lead session

The owner resumed work with one Muse Ember 1.1 lead session and parallel Ember subagent lanes on disjoint scopes. The checkout matched this handoff exactly (HEAD `4543345724`, 824 tracked dirty files, two untracked RFQ support files); all work was preserved and no lane edited outside its scope.

Completed in this session: the composition library is green under both the worker clippy gate and the private-API check (the interrupted `OriginalByteStore` failure is gone); all-targets clippy went from 219 errors in 26 test targets to exit 0 with test-only fixes; the Launcher `oasis-feed` lint error is fixed; P03-CAT gained the format-1 file-store registry (5 tests); P03-RENDER gained 40 pure-logic UI tests; the edge binary gained a fail-closed loopback upstream proxy (14 tests); the Talent PostgreSQL `AttachmentLeasePort` slice landed with its leased-database suite at 3/3 and the mock suite at 19/19; the revocation suite reran at 39/39. Evidence is recorded in [verification.md](verification.md) and [p03.md](p03.md). Queue statuses did not advance: P03-CAT and P03-RENDER remain in review, P03-CUT, P03-DEV and P03-QUALITY remain blocked.

Next executable actions, in order: wire the Files dispatcher arm for the talent reader with the generic-target exclusion and resolve the revoked-actor parity delta before deleting the TypeScript lease; smoke the deployed control-read-plan HTTP caller including a fail-closed negative; run the P03-DEV ARM64 clean-fork re-profile on the running Colima profile; verify a real Account and Holding upstream behind the edge proxy on shadow ports with signed-in, denied, replay and logout matrices; supply trusted keys with fresh revocation data and open an independently built signed product from Shell; measure release size and exercise automatic fallback, screen readers and native keyboard focus for P03-RENDER. No staging, production, Cloudflare route or full-acceptance action was taken.

## Resume addendum — 2026-12-16, Master Goal v2.2 lead session

Tested base: `032d25f17fa0e7be16bc2ae9e5a29f2ef282c43c` on `codex/erpx-dioxus-foundation`. The inherited dirty tree was reconciled and compile-fixed in place (client HTTP parse/`ok_or` errors, UI `'static` bounds and clippy references, composition `load(&cfg)`); no pre-existing work was discarded. Verified: foundation crates 118 tests + clippy `-D warnings`, `catalog_verify_http` 11/11, composition lib/binary/private-API checks, root TypeScript check, suite catalogue (2,736), structure, documentation (332 files) and Foundation self-checks. Evidence: [verification.md](verification.md) Batch C and [p03.md](p03.md).

Landed slices: catalog verify HTTP endpoint for the browser, live HTTP inbox client with a generic UI screen (native curl transport; WASM transport still unavailable), edge proxy keep-alive and repeated `Set-Cookie` fixes, first-admin CLI wiring, typed Billing/People-Access native-plan results, thirteen P05 scope documents (five in review in the queue). Retained legacy paths unchanged; TypeScript talent lease and Next.js runtimes stay until replacements are proven.

Next executable actions: supply trusted keys with fresh revocation data and open an independently built signed product from the running Shell through the verify endpoint; implement the WASM inbox transport and exercise automatic fallback without WebGPU plus screen-reader/native-keyboard passes and release-size measurement for P03-RENDER; verify a real Account/Holding upstream behind the edge proxy on shadow ports (signed-in, denied, replay, logout) for P03-CUT; run the first-admin CLI against a leased development database and cover branch/organization login plus offline expiry for P04-LOGIN; review the five P05 scope documents and author the remaining five family scopes. CI is deferred to the final gate per the v2.2 policy; milestones push with `[skip ci]`.

Wave-one addendum (same session): the five missing P05 scope documents (recruit, learn, support, crm, customer) were delivered by parallel workers and reviewed by the lead; all eighteen `-01` scope tasks are now done. `P05-EXIT-NEXT-*` tasks were registered (five, planned). P03-CUT gained real-upstream shadow evidence on port 3310 (see [p03.md](p03.md)); the signed-in cookie matrix remains open. The dev gateway runs in tmux `erpx-dev` on 3100; `dev:jobs` refreshed its heartbeat and exited on the pre-existing native Agent read rejection. Next: integrate the WASM transport, catalog end-to-end and login-test lanes; wire the browser transport in `platform/ui`; start the Colima `erpx-foundation` profile for P03-DEV AMD64 measurements; then P04-SHELL/P04-LOCAL and the P04-READY gate before any `-02` product work.

Batch E addendum (same session): the browser `Browser` transport and UI wiring landed (wasm32 check passes), the catalog service-level end-to-end proof passes at 12/12, all eighteen P05 `-01` scope tasks are done, `crates.csv` was regenerated, and the P03-QUALITY local evidence, P04-SHELL audit (G1–G8) and P05-EXIT-NEXT map are recorded. P03-RENDER and P03-CAT return to review (browser matrix and trusted-key supply still open). Still running: P03-DEV AMD64 measurements and the P04-LOGIN test lane. Next: P04-SHELL G2 location-derived holding context, owner assignment for the 253 unassigned exit-map cases, and the P04-LOGIN/LOCAL slices toward P04-READY.

Batch F addendum (same session): P04-SHELL G2 location-derived holding context landed and verified (UI 60 tests, wasm check clean); P03-DEV gained honest AMD64 emulation measurements (default-variant AMD64 blocked by Bun/QEMU AVX segfault); P04-LOCAL audit recorded with the lead decision that Local mode owns a per-install data home; exit-map owner proposals cover all 253 unassigned cases (178 still need human decisions). Next lanes: G1 local profile skeleton (composition, single writer), P04-SHELL G3 deep links (wire href passthrough), comment-policy cleanup for the 84 comments from `f037456033`, and PostgreSQL-level login fixtures.

Batch G addendum (same session): Shell G3 deep links and the Local-mode G1 skeleton landed and were lead-verified (including a fail-closed `local-api` smoke). Comment-policy cleanup removed 66 lines from `f037456033`; 18 composition lines remain. Still running: the PostgreSQL login-fixture lane. Next: composition comment cleanup, Shell G5 pagination (client-side), G6 URL state (UI), P04-LOCAL G2 client config contract, and the first P05 `-02` discovery-to-implementation planning once P04-READY evidence closes.

Batch H addendum (same session): Shell G5 pagination and G6 URL state landed and verified (client 22, UI 76 tests); the first-admin CLI leased run closed P04-LOGIN criterion C1 with typed refusals recorded, and P04-LOGIN is done. Composition comment cleanup finished the `f037456033` set. Next lanes: Shell G4 role tiles + start-page choice (needs the holding context contract), G7 retry/offline completion, G8 TS-vs-Dioxus start-page convergence decision, Local G2 client config contract, and the P04-READY gate review itself.

Batch I addendum (same session): Shell G7 retry/offline landed and verified; the lead-run browser matrix closed the P03-RENDER fallback evidence (macOS bundle 25,249,791 B; screen-reader/native-keyboard/long-session items remain open). The holding-context contract is fully specified with lead decisions (§5 of p04-shell-context.md); next implementation lane is the P1 context sender + native env interim, then tiles fetch (P5) and Local G2 lanes after the schema-derivation confirmation.

Batch J addendum (2026-12-17, Master Goal v2.3 lead session): Dev Container First transition executed. Verified Foundation workspace: Docker context `colima-erpx-foundation`, key `erpx-3595247530-arm64`, `docker-compose -f .devcontainer/foundation/compose.yaml`, service `workspace`, root `/workspace/erpx` (rustc 1.99.1, sccache, offline cargo metadata; shared Cargo volumes intact). Candidate layers image `erpx-foundation-rust1.99.1:layers` adds pinned Node 26.11.1, Bun 1.4.3, python3, wasm32 target and Dioxus CLI 0.8.0-alpha.4 (755,595,587 B); recreation is the next lead step. libvips via apt (8.16.1) cannot satisfy the exact 8.18.7 probe. Database discovery proposed an empty allowlist (zero dumps; all provision databases recreatable by migrations plus synthetic seeds; see p03-dev-dbs.md). P03-CUT cookie matrix completed against the PDA: no-cookie 401, signed-in inbox 200 with stamped context headers, replay after logout 401. Fixes landed: spawner derives `operationsCompanies`, people-access duplicate route resolved with `router_without_base`, local config company ids corrected to seeded values, account sign-in gateway intercept. Shell G4 start-page choice landed (client preference CAS + UI editor; server wire slice is the next lane). Next: recreate workspace on the layers image, workspace-preference server slice, slot-4 destination decision, P04-READY gate lanes. CI deferred to the final gate; milestones push with `[skip ci]`.

Batch K addendum (2026-12-17, v2.3 lead session): P03-DEV destination validation complete. Foundation workspace recreated on the `:layers` image (Node 26.11.1, Bun 1.4.3, python3, wasm32, dx 0.8.0-alpha.4); Colima profile disk resized 28→60 GiB, memory 5→10 GiB. Destination bootstrap reached `BOOTSTRAP_COMPLETE` twice (fresh + idempotent leased rerun): phase `complete`, 8 leased databases, per-holding `projection_receipts` separation proven (h001-read 144 all h001; h002-read 72 all h002), port 44817 free, host originals untouched, zero dumps under the empty allowlist. Eleven bootfix commits landed the latent bootstrap defects (react-server condition, control-plane env threading, legal synthesis + dispatch feature, lean build profile, temp PDA with per-holding seed env, PDA finance reads, portless authorities, commercial/organization/wave2 transports, migrate retry, leased-mode projection omission); destination volume copies must be synced after bootstrap edits. Evidence: [p03.md](p03.md) P03-DEV items and [p03-dev-dbs.md](p03-dev-dbs.md) section 6. Next executable actions: P04-READY lanes L6 (Local bind, critical path), L7 (server matrix), L8 (LAN TLS-pin transport), L9 (LAN auth), L11 (certification incl. gateway-mounted bundle proof); P05 `-02` starts only after the gate. CI remains deferred to the final gate; milestones push with `[skip ci]`.

Batch L addendum (2026-12-17, v2.3 lead session): P04-READY L6 Local bind slice landed. `run_local_api_file` binds and serves: local document now requires distinct control + holding databases (`holdingDatabase`), applies Control (44) and HoldingWrite (419) migrations at startup via the existing Rust `migrate_database`, converts directly to the shared `DevelopmentApiConfiguration` (single fixed local holding `h001`/`local`, `account.erpx.local`, operations + finance reads for company `local-co`, account bootstrap on), then assembles the same owner routers and serves loopback with graceful shutdown. Installer duties remain explicit and out of the server: owned-cluster creation and the `holding_bindings` seed row (assembly still refuses `PRIVATE_API_BINDINGS_MISMATCH` without it, proven). Destination receipt: fresh `erpx_local_*` databases migrated on first start, health/session/sign-in typed refusals served, inbox and operations mounted (401 unauthenticated), SIGTERM stop and relaunch with stable migration receipts. Launchd template `ops/macos/com.erpx.local-api.plist` landed (plistlib-validated); per-install data-home substitution belongs to the installer lane. C9 stays partial until installer + first-admin record round trip + launchd supervision run on macOS. Next: L7 server-matrix receipts (evidence lane), L8 LAN TLS-pin transport, L9 LAN auth.

Batch M addendum (2026-12-17, v2.3 lead session): L7 server-matrix receipts recorded (C10 row): destination local-api typed 401 denial, wrong-slug typed 404, wrong-host plain 404, stopped-server zero-acknowledged-writes; gateway halves cited from P03-CUT; browser-Local deferred (no slug derivation for loopback/local hosts, no bundle mount in local-api) to its own lane. L8 LAN transport slice 1 landed: RFC1918-only `validate_lan_address`, fail-closed `lanSharing`/`lanListen`/`lanTlsCert`/`lanTlsKey` document fields, rustls LAN listener printing the SHA-256 certificate fingerprint, dual loopback+LAN serve under one graceful shutdown, PostgreSQL loopback-only. Destination receipt: printed fingerprint equals openssl DER SHA-256; TLS health and inbox 401 served over the private bind with verified cert; plaintext refused. Cross-container join route is bridge-isolated in the Colima VM (same-netns TLS receipt recorded honestly; physical second device remains for L11). Next: L9 per-device authentication and immediate revocation, then L11 certification re-runs (gateway cookie matrix through edge, container dx build receipt, physical LAN join).

Batch N addendum (2026-12-17, v2.3 lead session): L9 LAN expiry/revocation slice landed. Local document accepts `lanExpiresAt`; an already-expired sharing window refuses to bind the LAN listener at startup, and the LAN router gate re-checks the deadline on every request — proven in the destination: pre-expiry inbox 401 typed, post-expiry plain 404 on the very next request, loopback health unaffected. Device session revocation rides the existing account session endpoints on the shared router. Device sign-in over LAN was not completed in the receipt (generated cert SAN covered only the holding DNS; hostname verification correctly refused the account host name) — recorded as remaining with the physical-device join and client fingerprint pinning for L11. Next executable actions: L11 certification re-runs (gateway cookie matrix through gateway+edge, container dx build receipt, physical LAN join), installer lane (owned-cluster creation, config + holding_bindings seeding, launchd substitution), and the P04-READY gate re-score. CI remains deferred to the final gate.

Batch O addendum (2026-12-17, v2.3 lead session): L11a and L11b receipts landed. L11a proved the full authenticated cookie matrix through the public gateway+edge URLs over HTTP (account sign-in, SSO chain, company/assignment selection, stamped-context inbox 200, account sign-out + replay 401, retired Console generic 404 with health 200); direct holding-host sign-out through the gateway remains a JSON 404 residual. L11b proved in-container release `dx build` for both Blitz (126s, 9.2M) and DOM (776K clean rebuild, reproducible) web bundles with static serve smoke; snapshots live under gitignored `target/dx/l11b-snapshots/`. The Local installer (`ops/macos/install-local-api.sh` + operator README) landed with lead-verified dry-run (bash -n clean, no live run; holding_bindings seeding is deferred until after the server's first-start migration by design). P04-READY gate now counts 2 proven / 9 partial / 0 open. Next: P05 `-02` product implementation lanes per family scopes after gate re-score; full acceptance (physical LAN device, installer live run on clean macOS, browser-Local) stays deferred to the final gate.

Batch P addendum (2026-12-17, v2.3 lead session): P05 `-02` pattern wave reached 17 of 18 families integrated (FINANCE, ASSETS, SALES, POS, PROJECTS, SUPPORT, MANUFACTURING, PMS, CRM, CUSTOMER, LEGAL, IT, PEOPLE, SUPPLY, LEARN, RECRUIT, SERVICE), each a detached Dioxus product crate wired to real PDA read endpoints (honest `Unavailable` where no GET route exists) with 13-18 locked tests. A lead integration defect duplicated `[package]` tables in 9 manifests whose detached form declared `[workspace]` after `[package]` (index-splice prune); detected by workspace-load failure, all 9 rewritten to the finance integrated form and every integrated crate re-verified locked (ec079dd31f). APPS-02 is the final lane outstanding. Next: integrate APPS, then launcher standalone wiring (native curl Transport for product ports + first product mount), then `-03` Shell integration per family entry criteria.

Batch Q addendum (2026-12-17, v2.3 lead session): P05 `-02` pattern wave complete — all 18 families have integrated Dioxus product crates (home + two list/record pairs over the shared port pattern, real PDA read endpoints, honest `Unavailable` where no GET route exists; 13-18 locked tests each, wasm32 green), and Finance is mounted standalone in the launcher behind `ERPX_STANDALONE_PRODUCT=finance` (native curl transport via the now-public `erpx_ui::Live`; wasm selection deferred — env unreadable there and Host is a forbidden header, both recorded). One lead integration defect (duplicated `[package]` tables in 9 manifests) was repaired and all crates re-verified (Batch P). Colima VM disk hit 100% from the destination target volume (31GB); destination build artifacts cleaned (27GB free), and one disk-truncated `wgsl-parse` artifact purged and regenerated. All `-02` queue tasks moved to `review`. Next: `-03` Shell integration family by family (finance pattern first; shared `foundation.rs` routing is single-writer so integrations sequence), P04-READY remainder closure via real product evidence, then P06/P07/P08. Final CI (no `[skip ci]`) remains the closing gate.

Batch R addendum (2026-12-17, v2.3 lead session): P05-FINANCE-03 Shell slice landed (7c81e5c686): Finance destination in the shared Shell via entitlement-gated `finance_active` predicate (area plus section-or-tile), `live_finance_port` built from the same live config/cookie/context as the inbox, FinancePanel renders FinanceHome plus invoice/journal lists with inline record drill-down; denied reads surface the port unauthorized state with zero rows. erpx-ui 132 tests pass; launcher native and wasm checks pass. Architecture note recorded: platform/ui now depends on products/finance/ui (composition inversion accepted for the pattern slice; FoundationScreen takes no props today, so the port is built inside the Shell exactly like the inbox). Next: repeat the pattern per family (sales first) from the -03 prep map, then launcher standalone modules per family; full -03 round trips (detached-window mutate and reopen) remain tracked per family. Final CI (no `[skip ci]`) remains the closing gate.

Batch S addendum (2026-12-17, v2.3 lead session): P05-SALES-03 Shell slice landed: Sales destination cloned from the finance pattern (`sales_active` section-or-tile predicate, `live_sales_port` from live config/cookie/context, SalesPanel with SalesHome plus quote/order lists and inline records). Server contract proven: sections emit from the module registry (`native_work_roles.rs` `registry_sections`; `sales` registered in module-registry.json), section id `sales` when the module is granted; there is no production `sales.read` permission (real capabilities are `sales.quotes`/`sales.orders`) and the predicate covers both the section and tile routes. erpx-ui 134 tests pass; launcher native and wasm checks pass. Next: ASSETS-03 and the remaining families from the prep map, each lane first confirming its registry section id. Final CI (no `[skip ci]`) remains the closing gate.

Batch T addendum (2026-12-17, v2.3 lead session): P05-ASSETS-03 Shell slice landed: Assets destination cloned from the finance/sales pattern (`assets_active`, `live_assets_port`, AssetsPanel with AssetsHome plus asset/work lists and inline records). Server contract verified without gaps: registry id `assets`; real capabilities `assets.register`, `assets.custody`, `assets.maintenance`, `assets.downtime`, `assets.preventive`, `assets.parts-costs` (no `assets.read`); predicate covers section and tile routes and guards now read `!fin_on && !sales_on && !assets_on`. erpx-ui 136 tests pass; launcher native and wasm checks pass. Next: POS-03 (signed module/destination context check) and the remaining families from the prep map. Final CI (no `[skip ci]`) remains the closing gate.

Batch U addendum (2026-12-17, v2.3 lead session): P05-POS-03 Shell slice landed: POS destination cloned from the established pattern (`pos_active`, `live_pos_port`, PosPanel with PosHome plus sale/shift lists; SaleList fetches its record via `?sale={}`, ShiftList reuses the shifts list). Registry id `pos`; real capabilities include `pos.read`, `pos.sell`, `pos.kitchen`, `pos.approve`, `pos.configure` and accounting/payments/reports variants (tests use real `pos.read`). Signed-context gap recorded precisely: the shared client `Context` carries no module/destination/signature fields and `HttpPosPort` emits only the six standard context headers, while the server requires `WorkAuthorizationRequest{module:"pos", destination:"pos"}` validated against signed proof (platform/composition/src/pos.rs). The stamp belongs in the shared Context type and/or the POS port headers — a lead-owned shared-contract lane, not invented here. Until it lands, Shell POS reads surface the unauthorized error state with zero rows. erpx-ui 138 tests pass; launcher native and wasm checks pass. Next: PROJECTS-03 and the remaining families from the prep map. Final CI (no `[skip ci]`) remains the closing gate.

Batch V addendum (2026-12-17, v2.3 lead session): P05-PROJECTS-03 Shell slice landed: Projects destination cloned from the established pattern (`projects_active`, `live_projects_port`, ProjectsPanel with ProjectsHome plus ProjectList including inline picked record detail). Registry id `projects`; no `projects.read` exists — real capabilities are `projects.wbs`, `projects.tasks`, `projects.time`, `projects.handover`, `projects.costs` (tests use `projects.wbs`). Reachability recorded: MilestoneList and WbsRecord need a parent project id and remain standalone-only surfaces (the picked detail mounts no milestone/WBS surface; no fabricated id passed). erpx-ui 140 tests pass; launcher native and wasm checks pass. Next: SUPPORT-03 and the remaining families from the prep map. Final CI (no `[skip ci]`) remains the closing gate.
