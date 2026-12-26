# P08-UPGRADE evidence · Independent verification of the rehearsal guide

Lane: `P08-UPGRADE` (evidence only). Guide under test: [p08-upgrade.md](p08-upgrade.md).
This file verifies the guide's install / N / N−1 / restore claims against live code at the
SHA below and records disposable container runs. It rehearses no matrix cell, passes no
cell, and changes no approval state. Development readiness never implies release approval.

## Overall result

- **0 of 216 cells pass. Every cell remains `unrun` or `blocked`; every product approval
  remains `not-submitted`.** This lane exercised no product, operating-system, renderer,
  or install-mode cell.
- Catalog procedure (§§4–6, catalog plane): **confirmed as diagnostics.** All 14 exact
  cargo filters named or implied by the guide returned exit `0` with exactly `1 passed`
  in the Foundation workspace container. Because the tree is dirty (§2 stop condition
  triggered by `Cargo.lock` plus 146 other files), these runs cannot bind to a clean
  candidate SHA and earn no cell credit.
- Verify plane (§6.1): **contradicted as written, not run.** The default router now
  denies every request; verdicts require an authenticated Holding-bound session. The
  guide's anonymous probe sequence cannot produce `valid` today.
- Data plane (§7): **blocked, not run.** No pinned PostgreSQL tools service, isolated
  rehearsal project, or lead grant exists in this lane's scope; the workspace container
  has no `pg_dump`, `pg_restore`, or `psql`.
- Guide currency: **stale.** Written at base `70f30863dc4801a700a0d11fe44b29b7dacb2876`;
  HEAD is 263 commits ahead. Queue counts, blocker states, and nearly every line citation
  have drifted (§8, §9 below). Substance of §§4–5 survives; §6.1 and the banner do not.

Verdict vocabulary: `CONFIRMED` (holds live) · `PARTIAL` (holds with material caveat) ·
`STALE` (was true at base, drifted) · `CONTRADICTED` (wrong today) · `BLOCKED-NOT-RUN`
(not executable under this lane's read-only/disposable grant).

## Evidence header

```text
candidate_sha: 6777bc0fd500ca4a67e1f903b378ca71992503be   (HEAD; working tree dirty — see git_status_short)
branch: codex/erpx-dioxus-foundation
git_status_short: 147 modified paths total; scoped to rehearsal paths only " M Cargo.lock"
  (platform/catalog, catalog_verify.rs, private_development_api.rs, install-local-api.sh,
   compose.yaml, rust-toolchain.toml, Cargo.toml all clean)
rustc: rustc 1.99.1 (58cf8f9c3 2026-10-13)
cargo: cargo 1.99.1 (5f94df478 2026-08-27)
operating_system / architecture: Linux aarch64 workspace container (guide macOS/Linux/WSL2 cells not claimed)
tester: P08-UPGRADE evidence worker lane   reviewer: foundation lead (pending)   tested_at: 2026-12-18T01:26:50Z
guide_base_sha: 70f30863dc4801a700a0d11fe44b29b7dacb2876 (263 commits behind HEAD; guide added in 3f7d52e69b)
queue_live: 141 tasks — 60 done / 66 review / 7 in_progress / 6 planned / 1 blocked (P03-QUALITY) / 1 waived
```

Execution environment for every cargo command: Docker context `colima-erpx-foundation`
(`DOCKER_CONTEXT`), `ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1`,
`docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace` in
`/workspace/erpx`, with `ERPX_BUN_BIN=/usr/local/bin/bun` and `CARGO_BUILD_JOBS=2`.
No cargo ran on the host. Deviations from the guide's literal commands, each forced by
the live host/tree and recorded here instead of silently absorbed: (1) standalone
`docker-compose` 5.8.1 (`/opt/homebrew/bin/docker-compose`) because the `docker compose`
plugin is absent on this host (`docker: unknown command: docker compose`); (2) `--locked`
added to every `cargo test` so a dirty-tree run cannot rewrite the shared `Cargo.lock`;
(3) assignment-fixed foundation key instead of the guide §2 `cksum` formula.

## §1 Three planes and version arithmetic

| Claim | Verdict | Live evidence |
| --- | --- | --- |
| Catalog `install` stages only; `enable` re-checks then switches; `rollback` re-verifies; `uninstall` needs explicit keep-data; `open` enforces permission + Company | CONFIRMED, expanded | `install` [registry.rs:187](../../../../platform/catalog/src/registry.rs), `enable` [:251](../../../../platform/catalog/src/registry.rs), `rollback` [:376](../../../../platform/catalog/src/registry.rs), `uninstall` [:415](../../../../platform/catalog/src/registry.rs), `open` [:433](../../../../platform/catalog/src/registry.rs). Live code adds seal gating in `open`/`visible` [:441](../../../../platform/catalog/src/registry.rs), `disable`/`revalidate`/`launch` [:301](../../../../platform/catalog/src/registry.rs), which the guide never mentions. |
| Line citations `supported:51`, `compatible:55`, `enable:169`, `rollback:204`, `visible:269` | STALE | Now `supported` :72, `compatible` :76, `enable` :251 (check call :262), `rollback` :376, `visible` :462, `active` :498, `check_open_access` :509. |
| Verify plane is an HTTP signature/digest oracle with fail-closed 503 trust codes | CONTRADICTED as unauthenticated plane | Default `router()`/`router_with_path()` return a deny-all router, `503 CATALOG_VERIFY_LEGACY_UNAVAILABLE` ([catalog_verify.rs:85](../../../../platform/composition/src/catalog_verify.rs)). Verdicts survive only in the authenticated bound router (see §6.1). |
| Data plane: checksum-guarded server migrations; catalog `enable` does not run product migrations | CONFIRMED / PARTIAL | `Migration { id, reversible }` only ([manifest.rs:134](../../../../platform/catalog/src/manifest.rs), field :158); `registry.rs` mentions `migration` only in a test fixture (:752). `erpx_migrations` created at [migrations.rs:160](../../../../platform/runtime/server/src/adapters/postgres/migrations.rs) (guide cited :151), but checksum mismatches pass when predecessor-allowed (:165, :203, :294), so guide §7 step 2 "mismatch stops" is PARTIAL. |
| N=3; N−2 and N+1 rejected even when signed; N consumer vs N−1 provider rejected before enabling | CONFIRMED | [app.md:30](../contracts/app.md); `supported`/`compatible` [registry.rs:72](../../../../platform/catalog/src/registry.rs); enforcement via `check_core` [:608](../../../../platform/catalog/src/registry.rs) and `decide_change` [manifest.rs:424](../../../../platform/catalog/src/manifest.rs). Typed error for the last case is `ChangeDenied(IncompatibleApiMajors)`, not `UnsupportedApiMajor` (see §5). |
| No operator CLI for catalog install/enable; harness is the test suite | CONFIRMED (owning crate) | [platform/catalog/Cargo.toml](../../../../platform/catalog/Cargo.toml) declares a library only; no `fn main` exists under `platform/catalog/src` (search empty); exports are library-only ([lib.rs](../../../../platform/catalog/src/lib.rs)). A wrapper CLI in another crate was not searched; the lead should re-grep before claiming a cell. |

## §2 Preflight and port discipline

| Claim | Verdict | Live evidence |
| --- | --- | --- |
| Preflight commands succeed in-container; record toolchain | CONFIRMED | Container output: `6777bc0f…`, `codex/erpx-dioxus-foundation`, toolchain `1.99.1`, rustc/cargo versions in header, Bun `1.4.3`. |
| Dirty tree is not a candidate; record status and stop | TRIGGERED | 147 modified paths; scoped rehearsal paths clean except `Cargo.lock`. All runs below are diagnostics on HEAD+dirty, not a candidate rehearsal. The guide's historical warning that `external_product.rs` carried uncommitted work no longer applies: that file is clean today. |
| Compose discovery via `ERPX_FOUNDATION_KEY` + `workspace` at `/workspace/erpx` | PARTIAL / STALE form | Service and mount confirmed; `config --services` prints only `workspace`. Guide's `cksum` key formula would select a different project than the assignment key, and `docker compose` is unavailable on this host (see header deviations). |
| Never use ports 3000/3001/8080; gateway 3100; owned apps 3200–3299 | CONFIRMED by abstention | This lane started no service and bound no port. [operations.md:30](../contracts/operations.md) machine matrix agrees. |

## §3 Isolation setup

| Claim | Verdict | Live evidence |
| --- | --- | --- |
| Base compose defines only `workspace` | CONFIRMED | `docker-compose config --services` → `workspace` only ([compose.yaml](../../../../.devcontainer/foundation/compose.yaml)). |
| `workspace` contains no `pg_dump`/`pg_restore`/`psql`; tools service required | CONFIRMED | In-container: all three `MISSING`. `base64`, `sha256sum`, `curl`, `python3` present (guide appendix reconfirmed). |
| Private networking, lane volumes, per-database credentials, synthetic-only DBs, side effects off, evidence dir | BLOCKED-NOT-RUN | No overlay, project, volume, or database was created; the assignment forbids touching shared/staging/production databases. Every guarantee remains for the lead-granted lane to build and prove. |

## §4 Catalog plane: install, upgrade, interrupted upgrade, rollback

All runs: `cargo test --locked -p erpx-catalog --test <suite> -- --exact <name>` in the
workspace container. The guide's eight filters were run verbatim (plus `--locked`, see
header). Each returned exit `0`, `1 passed; 0 failed`. Full table at the end of this file.

1. **Install stages, enable activates — PARTIAL.** `external_product_installs_onto_existing_core_without_changing_it`
   (f01) and `independently_built_external_product_installs_without_changing_host` (f14)
   pass, but both enable immediately through helpers; neither asserts `open` → `NotEnabled`
   / `visible=false` before enable, and f01 asserts grant equality, not a byte-identical
   Core digest string. Guide step 1 correctly assigns those two assertions to the lane;
   they remain **unrun as lane duties**. New caveat: `open` now also fails closed on a
   missing/mismatched seal ([registry.rs:441](../../../../platform/catalog/src/registry.rs)).
2. **Persistence survives reload — CONFIRMED, expanded.** f09/f12/f13 pass. Format 1 +
   atomic temp-plus-rename holds ([store.rs:17](../../../../platform/catalog/src/store.rs),
   `write_atomic` :273; guide cited save at :112, now :130). Live `FileStore` additionally
   enforces generation-checked `StaleWrite` refusal and lock files (:113–145), and
   `load_revalidated` can prune revoked actives on load (:71–79) — reload is not passive,
   which any kill-and-reload lane step must now account for.
3. **N−1 → N upgrade — CONFIRMED.** f02 asserts staged v2 vs active v1 before/after
   staging; `enable` re-runs `check` (majors/permissions/dependencies/trust, :639–642)
   plus `gate_enable` (:264) before switching.
4. **Interrupted upgrade keeps working version — PARTIAL.** The revoked-trust half is
   proven by f02 (stage → `Trust(Revoked)` at enable → previous stays active/openable).
   The guide's added duty — kill the process after `install`, reload, assert previous
   active/visible and staged not openable — appears in no committed test and is
   **unrun** here.
5. **Rollback re-verifies — PARTIAL.** f02/f11 prove revoked-trust rollback fails leaving
   active untouched, then good-trust rollback restores, then `NothingToRollBack`. The
   guide omits live rollback gates: cross-major downgrade and irreversible downgrade are
   denied ([manifest.rs:450](../../../../platform/catalog/src/manifest.rs) via `gate_rollback`
   [registry.rs:564](../../../../platform/catalog/src/registry.rs)), and rollback while
   disabled restores without reactivating (:407–411), so "open returns previous" holds
   only when the product was enabled.
6. **Replay idempotent, conflict investigated — CONFIRMED.** f03/f10 pass: identical
   replay returns the original receipt after trust re-verification ([registry.rs:194](../../../../platform/catalog/src/registry.rs));
   changed manifest under the same command ID fails `CommandConflict` with no second
   state change. Note the replay path also refreshes stored seals (:199–209); versions
   and receipts do not change.
7. **Uninstall asks about data — CONFIRMED.** f08 passes; `keep_data: bool` is required
   by the signature ([registry.rs:415](../../../../platform/catalog/src/registry.rs)) and
   access returns `NotFound` immediately after removal.
8. **Executed migration stays out of the catalog plane — CONFIRMED.** See §1.

## §5 Compatibility matrix (host major 3)

Function-level truth table **CONFIRMED**; f04 passes, including the test-only row
(consumer 2, provider 2) → allowed, consistent with equal-majors handling.

| Consumer | Provider | Guide expectation | Live result |
| --- | --- | --- | --- |
| 3 (N) | 3 (N) | Allowed | `compatible(3,3,3)=true` ([registry.rs:76](../../../../platform/catalog/src/registry.rs)); f04 pass |
| 2 (N−1) | 3 (N) | Allowed | `compatible(3,2,3)=true`; f04 pass |
| 3 (N) | 2 (N−1) | Rejected before enabling | `compatible(3,3,2)=false`; upgrade gate denies `IncompatibleApiMajors` ([manifest.rs:424](../../../../platform/catalog/src/manifest.rs) → `ChangeDenied`, [registry.rs:652](../../../../platform/catalog/src/registry.rs)). Rejection confirmed; typed error differs from the N−2/N+1 rows. |
| 1 (N−2) | 3 (N) | Rejected before enabling | `supported` false; install fails `UnsupportedApiMajor` ([registry.rs:609](../../../../platform/catalog/src/registry.rs)); f04 pass |
| 3 (N) | 4 (N+1) | Rejected; keep working version | `supported` false; same `UnsupportedApiMajor` path; f04 pass |

Edge the guide omits: `supported(1, 0)`-style host-1 arithmetic is guarded by
`major >= 1` ([registry.rs:73](../../../../platform/catalog/src/registry.rs)), and
host-bump behaviour (installed major left behind) is covered only by registry unit
tests, not by the guide's steady-host table.

## §6 Denial probes (catalog plane) and §6.1 verify route

Catalog-plane rows **CONFIRMED** by live code and passing tests f02–f08. Observed typed
outcomes match the guide table: `UnsupportedApiMajor` (provides/requires,
[registry.rs:609](../../../../platform/catalog/src/registry.rs)); `Trust(Unsigned|UnknownSigner|Expired|Revoked|DigestMismatch)`
([error.rs:6](../../../../platform/catalog/src/error.rs); production mapping
[trust.rs:123](../../../../platform/catalog/src/trust.rs), test assertions
[catalog.rs:400](../../../../platform/catalog/tests/catalog.rs)); `MissingDependency`
with `found: None` or the found version (:626); `UnknownPermission` (:621);
`DuplicateInstall`/`IdentityConflict`/`CommandConflict` (:579, :194);
`UnsafeRoute` vs `InvalidManifest` for undeclared entrypoint (f07);
`AccessDenied` reasons `missing_permission` / `company_not_allowed` /
`surface_not_declared` (:447–533, f06); `NotEnabled` before enable and after disable
(:498, f06). Caveat: the `catalog`/`persistence` suites mostly use a fake trust port;
the real Ed25519 path is exercised by f09/f14 plus the trust/signing/seal suites the
guide does not list (27/7/6 passed today — see run table).

§6.1 verify-route probes: **CONTRADICTED as written; BLOCKED-NOT-RUN.** Constants and
vocabulary survive — path ([catalog_verify.rs:19](../../../../platform/composition/src/catalog_verify.rs)),
1 MiB cap (:21), `manifest`+`package_b64` input (:26), seven verdicts (:33), snapshot
fields `issued_at_unix`/`max_age_secs`/`entries[]` (:60–77), env `ERPX_CATALOG_TRUST_CONFIG`
(:20), `503` codes `TRUST_CONFIG_*` (:219–237; guide cited :234/:237–249, STALE). But
the anonymous curl sequence cannot work: `router()` returns the deny router (:85–103),
and the only verdict path is `router_for_holdings` (:304) behind features
`private-field-api` + `existing-business` (:240, :547), mounted at
[private_development_api.rs:20387](../../../../platform/composition/src/private_development_api.rs)
(guide cited :18846, STALE). The bound handler requires Holding audience, live session,
company selection, and a database authorizer transaction before any verdict (:401–479),
then holding/company/permission checks (:525–542); only then do `413 BODY_TOO_LARGE`
(:488), `400 INVALID_REQUEST` (:498), `200 invalid_manifest` (:518), and trust verdicts
apply. [app.md:87](../contracts/app.md) already states the gated mounting; the guide does
not. No HTTP probe was run here: no server, session, or trust snapshot exists in this
lane, and starting one exceeds the disposable grant. The correct §6.1 verdict today is
therefore **fail-closed by authentication, guide sequence unexecutable** — a `valid`
verdict without trust config is still impossible, but for an additional reason
(authentication) the guide never mentions.

## §7 Data plane: backup, restore, and verification

**BLOCKED-NOT-RUN (steps 1–8).** No step was executed. The guide itself requires a lead
grant naming an isolated project with a pinned PostgreSQL tools service; this lane has
neither, the workspace container provably lacks `pg_dump`/`pg_restore`/`psql` (§3), and
the assignment forbids touching the shared `5432` listener, staging, or production.
Sub-claims verified statically: the recovery contract text exists
([operations.md:100](../contracts/operations.md), matching backup-set/read-only-verify/
no-skipped-version rules); `erpx_migrations` receipts exist with predecessor exceptions
(§1, so step 2's stop rule is PARTIAL); the `pg_dump -Fc` / `pg_restore` forms remain
unexecuted contract forms. Step 7 (revocation non-resurrection) additionally depends on
`P06-REVOKE`, still `in_progress`.

MacOS Local preview paragraph: **CONFIRMED statically, NOT-RUN.** Flags `--load`/
`--dry-run`/`--verify` ([install-local-api.sh:121](../../../../ops/macos/install-local-api.sh)),
mutual-exclusion refusals (:227, :230; guide cited :220, STALE), non-Darwin guard that
permits read-only modes only (:233–241), and foreign-cluster marker refusal (:816) all
hold live. This lane ran only `bash -n` (syntax OK in-container). `--dry-run`/`--verify`
were deliberately not executed: the Linux container is not the target Mac, the guide
bars citing installer output as install evidence, and script defaults may probe the
shared database port. Blocker K2 stands ([p08-notes.md:35](p08-notes.md): no live
`--load` receipt on a clean Mac).

## §8 Blockers recomputed (queue at HEAD)

Guide banner (§1/§8) said 43 done / 82 review / 4 in_progress / 10 planned, `P08-UPGRADE`
`planned`, `P03-CAT`/`P03-RENDER` in review, `P03-QUALITY` blocked, `P03-DEV` in progress.
Live queue: **60 done / 66 review / 7 in_progress / 6 planned / 1 blocked / 1 waived**
(141 tasks). Per-task drift that changes cell reasoning:

| Task | Guide/base state | Live state | Effect |
| --- | --- | --- | --- |
| `P08-UPGRADE` | `planned` | `in_progress` | Lane claimed (this verification); still earns no cell |
| `P03-CAT`, `P03-CUT`, `P04-LOGIN` | `review` / blocked (matrix) | `done` | Cleared; guide/matrix blocker text STALE |
| `P03-QUALITY` | `blocked` | `blocked` | Still blocks; only blocked task |
| `P03-DEV`, `P03-RENDER` | `in_progress` / `review` | `in_progress` / `review` | Unchanged; AMD64/WSL2 native gaps remain |
| `P04-READY`, `P04-SHELL`, `P04-LOCAL` | `planned` / `in_progress` | `review` (all three) | Advanced, still uncredited until `done` |
| `P06-LINK`/`REVOKE`/`EXIT` | `planned`/`in_progress` mix | `in_progress`; `P06-OFF` `planned`, `P06-RETRY` `review` | §7 step 7 still gated |
| `P07-*` | mostly `planned` | `review` ×3, `in_progress` ×1 | AI-menu limitation still recorded, not passed |
| `P05-EXIT-NEXT-MAP` | `review` (matrix) | `in_progress`; `-RUNTIME/-DEPS/-BUILD/-VERIFY` `planned` | Clean-install path still open |

Unchanged hard limits, reconfirmed in [app.md:87](../contracts/app.md): live trust-key
supply to a running host unproven; opening a catalog-installed product from the running
Shell unproven; executed product data migrations absent. All 216 cells therefore stay
`unrun`/`blocked` with approval `not-submitted`; no CSV register file exists yet (only
the unrelated `community.csv`), and the queue entry for `P08-UPGRADE` carries no
evidence link.

## §9 Evidence record and static appendix

- CSV header in guide §9 matches the [p08-matrix.md](p08-matrix.md) §2 header by
  inspection (33 columns, same order). Register creation remains lead-owned; lanes must
  not hand-set derived `cell_result`. **CONFIRMED as specification; no rows exist.**
- Guide appendix `command -v` table reconfirmed live: `cargo`/`rustc 1.99.1` present;
  `base64`/`sha256sum`/`curl`/`python3` present; `pg_dump`/`pg_restore`/`psql` absent.
- Guide line citations are broadly STALE (examples in §§1–7). Any future rehearsal must
  re-derive citations from its candidate SHA; counts in the banner must be recomputed
  from `queue.json`, per the guide's own maintenance rule.

## Container run record (verbatim results)

Exact-filter runs (`cargo test --locked -p erpx-catalog --test <suite> -- --exact <name>`):

```text
f01 catalog external_product_installs_onto_existing_core_without_changing_it exit:0 — 1 passed; 8 filtered out
f02 catalog failed_upgrade_keeps_previous_version_and_rollback_restores_it exit:0 — 1 passed; 8 filtered out
f03 catalog duplicate_installs_and_command_replay_cannot_change_state_twice exit:0 — 1 passed; 8 filtered out
f04 catalog only_n_and_n_minus_1_api_majors_are_supported exit:0 — 1 passed; 8 filtered out
f05 catalog unknown_permissions_missing_dependencies_and_bad_trust_are_denied exit:0 — 1 passed; 8 filtered out
f06 catalog access_is_rejected_without_permission_company_or_enabled_state exit:0 — 1 passed; 8 filtered out
f07 catalog unsafe_entrypoints_are_rejected_before_install exit:0 — 1 passed; 8 filtered out
f08 catalog uninstall_requires_an_explicit_data_choice_and_removes_access exit:0 — 1 passed; 8 filtered out
f09 persistence install_enable_save_reload_opens_shell_with_same_grant exit:0 — 1 passed; 4 filtered out
f10 persistence replayed_install_after_reload_is_idempotent exit:0 — 1 passed; 4 filtered out
f11 persistence rollback_after_reload_uses_preserved_history_and_reverifies exit:0 — 1 passed; 4 filtered out
f12 persistence corrupt_snapshot_fails_closed_without_panic exit:0 — 1 passed; 4 filtered out
f13 persistence missing_snapshot_loads_as_none_and_bootstraps_fresh_registry exit:0 — 1 passed; 4 filtered out
f14 external_product independently_built_external_product_installs_without_changing_host exit:0 — 1 passed; 2 filtered out
f15probe catalog no_such_test_p08_probe exit:0 — 0 passed; 9 filtered out  (confirms guide warning: unmatched --exact exits 0)
```

Broader suites the guide does not list (same container, `--locked`):

```text
suite=trust exit:0 — 27 passed; 0 failed
suite=signing exit:0 — 7 passed; 0 failed
suite=seal exit:0 — 6 passed; 0 failed
suite=lib exit:0 — 24 passed; 0 failed
installer: bash -n ops/macos/install-local-api.sh → installer-syntax:OK (no --dry-run/--verify/--load executed)
```

No HTTP request, database connection, service start, or port bind was performed by this
lane. No file other than this evidence document was written; build output stayed in the
Compose `cargo-target` volume.

## Blockers and executable next step (lead)

Blockers, in dependency order: (1) dirty tree — 147 modified paths including
`Cargo.lock` prevent binding any run to a candidate SHA; (2) no isolated rehearsal
project, PostgreSQL tools service, trust snapshot, or authenticated verify session —
§6.1/§7 cannot execute as written; (3) guide staleness — §6.1 auth sequence, §2 compose
form, banner counts, blocker states, and line citations must be corrected in the guide
at the candidate SHA; (4) open queue gates `P03-QUALITY` (blocked), `P03-DEV`,
`P03-RENDER`, `P04-READY` chain, `P06-*`, `P07-*`, `P05-EXIT-NEXT-*` (§8); (5) lane
duties the committed tests do not cover — pre-enable `NotEnabled`/digest assertions,
kill-after-install reload, rollback gate cases — plus Ed25519 suites absent from the
guide's filter list.

Next executable command for the lead, once (1) is resolved by landing or shelving the
dirty tree at a chosen candidate SHA and the lane grant names one cell:

```sh
git rev-parse HEAD && git status --short   # must be empty in rehearsed paths incl. Cargo.lock
docker-compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -c \
  'export ERPX_BUN_BIN=/usr/local/bin/bun CARGO_BUILD_JOBS=2; cargo test -p erpx-catalog --test catalog -- --exact failed_upgrade_keeps_previous_version_and_rollback_restores_it'
```

Expected: exit `0` with `1 passed` on the clean candidate — and only then, with the
isolated data plane and authenticated verify probes executed under the same SHA, may
any sub-result be recorded. Until then: **216 cells unrun/blocked, 0 pass, approvals
not-submitted; deferred verification recorded, nothing marked passed.**

