# ARCH-15 shared Rust maintenance: ARCH-15.1 comparison, ARCH-15.2 worktree diff, ARCH-15.3 before/after record

Lane: `ARCH-15` update of this file only (issue #104; see live state below). The lock and adapter recount is anchored at committed HEAD `5b202018637adc8e0933172d7f3da3734a85dde8` on `codex/erpx-dioxus-foundation`; BEFORE counts are that committed tree and AFTER counts are the uncommitted worktree consolidation diff, counted here and not integrated by this lane. This update changed no code, manifest or lockfile. The recount lane ran only the authorized read-only `cargo tree --locked --offline -d` (first attempts with the sccache wrapper enabled failed with `Operation not permitted`; the recount is from the successful run with `RUSTC_WRAPPER=` empty). The affected-caller proof in section 5.5 is recorded from dispatched verification receipts on the same worktree at HEAD `5b202018637a` and, for the rebuilt planning harness binaries, at HEAD `9f4c10303b132b30bc79a5c7b57c67914f082f51`, and for the final leased parity rerun at HEAD `1384af766506388f58aa8f29e8f7d9709f4a1012` (binary SHA-256 in section 5.5); this finalize lane ran no build, test, database, service, board or GitHub command and itself only re-read the worktree diff, line counts, register and the parity run record.

Verdict, counted: **lock duplicates are unchanged by the worktree consolidation diff (before = after = 72 names / 151 pairs / 79 extra), while the duplicated planning-read adapter is consolidated in that diff (2 copies / 730 lines at HEAD → 1 copy / 447 lines in the worktree), and the duplicated planning Postgres harness is removed in the same diff (section 5.5).** The lock diff is one added edge (`erpx-planning-server` into the manufacturing server package) with zero package or version changes, so no duplicate version was removed and no dependency upgrade was made or is required for the adapter consolidation. The two planning HTTP surfaces (1075 vs 249 lines) stay distinct: divergent backend operations and request/API shapes (section 5.4). Caller proof is now recorded (section 5.5): composition compile passes, both caller crates are green on every non-database test, all 30 initially unexecuted database tests have executed and passed, including the final leased parity case after the correct trusted scope (section 5.5), and the crate inventory `--check` passed for 76 crates after regeneration. Database caller evidence is therefore complete at the prebuilt-binary level recorded in section 5.5; it does not by itself tick an ARCH-15 criterion while AFTER remains uncommitted.

Criteria text (ARCH-15, issue #104): ARCH-15.1 Compare duplicate dependencies, versions and repeated behavior · ARCH-15.2 Consolidate identical adapters and remove replaced copies · ARCH-15.3 Record before and after maintenance points and affected-caller tests. Live state (board refresh fetched 2026-12-26T17:44:22Z at HEAD `9f4c10303b13`): [#104](https://github.com/erpx-os/erpx-core/issues/104) is OPEN and In Progress, 0 comments, updated 2026-12-21T05:21:00Z, with ARCH-15.1–15.3 all unchecked and no evidence appended in the issue. This file is the local record; the issue itself carries none of it yet.

## 1. Basis and method

- Lock recount here: text parse of `[[package]]` blocks in committed HEAD [Cargo.lock](../../../../Cargo.lock) and in the worktree lockfile. Both give 932 packages / 853 unique names / 856 registry / 76 path, 72 duplicate names / 151 pairs / 79 extra, 0 same name+version from multiple sources, with identical duplicate-name sets. The worktree lock diff vs HEAD is one inserted dependency line (`erpx-planning-server` in the `erpx-manufacturing-server` block); no package or version changed.
- Pins and members recount here: root [Cargo.toml](../../../../Cargo.toml) (unchanged by the diff) `[workspace.dependencies]` holds 103 entries (60 registry, every one exact `=x.y.z`; 43 path) and `workspace.members` holds 76; [crates.csv](crates.csv) has 77 lines (header + 76). Of the 72 duplicate names, exactly 6 intersect a direct pin (`base64`, `const-oid`, `der`, `getrandom`, `sha2`, `syn`).
- Host view here: the authorized `cargo tree --locked --offline -d` run named in the lane line (host default features; sccache wrapper disabled). Recount of its root lines: 2152 output lines, 61 root sections, 45 unique (name, version) pairs, 16 doubled (section 4). The host view is secondary; absence from it is never absence from the lock.
- Adapter facts here: HEAD line counts and SHA-256 via `git show HEAD:<path>`, worktree lines via `wc -l`, diff shape via `git diff --stat HEAD` on the counted paths. The earlier byte-identical planning-read state remains the durable record in [p05-exit-next.md](p05-exit-next.md) section 5.2.
- The 683 imposing-edge total is the reverse-edge count recorded by the earlier comparison at `ee2c5f4336` (same packages and versions since); this lane recounts packages, names, pairs and pins and does not re-derive every parent edge. The one worktree edge added points at the single-version path package `erpx-planning-server`, so duplicate-version totals are unaffected either way.

## 2. Lockfile totals (HEAD before = worktree after, recount verified)

| Measure | HEAD (before) | Worktree (after) |
|---|---:|---:|
| Packages in lock | 932 | 932 |
| Unique crate names | 853 | 853 |
| Registry packages (crates.io) | 856 | 856 |
| Path / workspace packages | 76 | 76 |
| Duplicate names (>1 version) | 72 | 72 |
| Duplicate name-version pairs | 151 | 151 |
| Extra versions beyond first per name | 79 | 79 |
| Lock edges into duplicate versions | 683 (recorded) | 683 (recorded; +1 edge is not into a duplicate version) |
| Same name+version from multiple sources | 0 | 0 |
| Non-registry duplicate versions | 0 (every duplicate version is crates.io) | 0 |

Worktree lock diff is a single inserted dependency line; adapter consolidation removed zero lock duplicates and upgraded zero dependencies.

Workspace-internal duplication is zero in both recounts: no duplicate name in the lock is a path package, and the 43 path pins each resolve to a single `0.1.0` among the 76 path packages.

Direct pins (recount verified here; root manifest unchanged by the diff): 103 entries — 60 registry pins, every one exact (`=x.y.z`, 0 non-exact), and 43 path pins. Exact pins mean `cargo update` can never move a held crate on its own; the pin string must be edited, and editing it moves only the held version (section 3 shadows). Of the 72 duplicate names, exactly 6 intersect a direct pin (`base64`, `const-oid`, `der`, `getrandom`, `sha2`, `syn`), identically before and after; the other 66 are transitive-only and move only when their imposing parents upgrade. No pin was edited by the counted diff, and no arbitrary upgrade is required by it. Member-level explicit pins (`hyper`, `hyper-util`, `semver`, `js-sys`, `ring`) are not duplicate names, so they contribute zero duplicates.

## 3. Duplicate comparison: all 72 names

`[W]` marks the version equal to the exact workspace pin (held version); every other version is transitive-only. Imposing parents are the lock edges into each version; the held-pin shadows and family locks below name the load-bearing ones, and the complete parent graph remains reproducible from [Cargo.lock](../../../../Cargo.lock) edges.

| Crate | Versions in lock |
|---|---|
| `alloc-no-stdlib` | 2.0.4, 3.0.0 |
| `base64` | 0.22.1, 0.23.1 [W] |
| `bit-set` | 0.8.0, 0.9.1, 0.10.0 |
| `bit-vec` | 0.8.0, 0.9.1 |
| `bitflags` | 1.3.2, 2.13.2 |
| `block-buffer` | 0.10.4, 0.12.1 |
| `block2` | 0.5.1, 0.6.2 |
| `brotli-decompressor` | 5.0.3, 6.4.2 |
| `cipher` | 0.4.4, 0.5.2 |
| `const-oid` | 0.9.6 [W], 0.10.2 |
| `convert_case` | 0.10.0, 0.12.0 |
| `cpufeatures` | 0.2.17, 0.3.1 |
| `crypto-common` | 0.1.7, 0.2.2 |
| `darling` | 0.20.11, 0.21.3 |
| `darling_core` | 0.20.11, 0.21.3 |
| `darling_macro` | 0.20.11, 0.21.3 |
| `der` | 0.7.10 [W], 0.8.3 |
| `digest` | 0.10.7, 0.11.3 |
| `foldhash` | 0.1.5, 0.2.0 |
| `getrandom` | 0.2.17, 0.3.4, 0.4.3 [W] |
| `hashbrown` | 0.15.5, 0.16.1, 0.17.1 |
| `hmac` | 0.12.1, 0.13.0 |
| `inout` | 0.1.4, 0.2.5 |
| `jni` | 0.21.1, 0.22.4 |
| `jni-sys` | 0.3.1, 0.4.1 |
| `keccak` | 0.1.6, 0.2.2 |
| `libloading` | 0.8.9, 0.9.1 |
| `miniz_oxide` | 0.8.9, 0.9.1 |
| `naga` | 29.0.4, 30.0.2 |
| `nom` | 7.1.3, 8.0.0 |
| `objc2` | 0.5.3, 0.6.5 |
| `objc2-app-kit` | 0.2.2, 0.3.2 |
| `objc2-foundation` | 0.2.2, 0.3.2 |
| `objc2-metal` | 0.2.2, 0.3.2 |
| `objc2-quartz-core` | 0.2.2, 0.3.2 |
| `objc2-ui-kit` | 0.2.2, 0.3.2 |
| `password-hash` | 0.4.2, 0.6.1 |
| `phf_shared` | 0.11.3, 0.14.0 |
| `pollster` | 0.4.0, 1.0.3 |
| `r-efi` | 5.3.0, 6.0.0 |
| `rand` | 0.8.8, 0.9.5, 0.10.3 |
| `rand_chacha` | 0.3.1, 0.9.0 |
| `rand_core` | 0.6.4, 0.9.5, 0.10.1 |
| `redox_syscall` | 0.5.18, 0.9.5 |
| `rustc-hash` | 1.1.0, 2.1.5 |
| `sha1` | 0.10.7, 0.11.0 |
| `sha2` | 0.10.9 [W], 0.11.1 |
| `signature` | 2.2.0, 3.0.0 |
| `string_cache` | 0.8.9, 0.11.0 |
| `syn` | 2.0.119 [W], 3.0.9 |
| `synstructure` | 0.13.2, 0.14.0 |
| `thiserror` | 1.0.69, 2.0.21 |
| `thiserror-impl` | 1.0.69, 2.0.21 |
| `weezl` | 0.1.12, 0.2.1 |
| `wgpu` | 29.0.4, 30.0.2 |
| `wgpu-core` | 29.0.4, 30.0.2 |
| `wgpu-core-deps-apple` | 29.0.4, 30.0.2 |
| `wgpu-core-deps-emscripten` | 29.0.4, 30.0.2 |
| `wgpu-core-deps-windows-linux-android` | 29.0.4, 30.0.2 |
| `wgpu-hal` | 29.0.4, 30.0.2 |
| `wgpu-naga-bridge` | 29.0.4, 30.0.2 |
| `wgpu-types` | 29.0.4, 30.0.2 |
| `windows-link` | 0.2.1, 0.101.0 |
| `windows-sys` | 0.45.0, 0.52.0, 0.61.2, 0.101.0 |
| `windows-targets` | 0.42.2, 0.52.6 |
| `windows_aarch64_gnullvm` | 0.42.2, 0.52.6 |
| `windows_aarch64_msvc` | 0.42.2, 0.52.6 |
| `windows_i686_gnu` | 0.42.2, 0.52.6 |
| `windows_i686_msvc` | 0.42.2, 0.52.6 |
| `windows_x86_64_gnu` | 0.42.2, 0.52.6 |
| `windows_x86_64_gnullvm` | 0.42.2, 0.52.6 |
| `windows_x86_64_msvc` | 0.42.2, 0.52.6 |

Semver-incompatible majors coexisting is Cargo-correct behavior: a held pin cannot pull a parent that requires a newer major onto the held version. The six held-pin shadows (recorded reverse edges):

- `base64` held `0.23.1`, shadow `0.22.1` imposed by 8 parents: `charset`, `dioxus-fullstack-core`, `dioxus-fullstack`, `docx-rs`, `headers`, `ldap3_proto`, `sqlx-core`, `sqlx-postgres`.
- `const-oid` held `0.9.6`, shadow `0.10.2` imposed by 2 parents: `der@0.8.3`, `digest@0.11.3`.
- `der` held `0.7.10`, shadow `0.8.3` imposed by 2 parents: `ecdsa`, `sec1`.
- `getrandom` held `0.4.3`, shadows `0.2.17` (2 parents: `rand_core@0.6.4`, `ring`) and `0.3.4` (1 parent: `rand_core@0.9.5`).
- `sha2` held `0.10.9`, shadow `0.11.1` imposed by 4 parents: `lopdf`, `p521`, `sqlx-mysql`, `sqlx-postgres`.
- `syn` held `2.0.119`, shadow `3.0.9` imposed by 17 parents, including `async-trait`, `serde_derive`, `thiserror-impl@2.0.21`, `tokio-macros`.

Family locks (aligned crates that must move together because an imposing parent pins the whole family):

- wgpu/naga 29.0.4 vs 30.0.2: `wgpu`, `wgpu-core`, `wgpu-hal`, `wgpu-types`, `wgpu-naga-bridge`, `wgpu-core-deps-*`, `naga`. The 29 line is imposed solely by `pixels@0.17.2` (`wgpu@29.0.4` has that single parent); the 30 line by `anyrender_vello_gpu`, `vello_gpu`, `wgpu_context`.
- objc2/block2: `objc2` 0.5.3 vs 0.6.5; `objc2-app-kit`, `objc2-foundation`, `objc2-metal`, `objc2-quartz-core`, `objc2-ui-kit` each 0.2.2 vs 0.3.2; `block2` 0.5.1 vs 0.6.2.
- darling trio (`darling`, `darling_core`, `darling_macro` 0.20.11 vs 0.21.3), thiserror pair (1.0.69 vs 2.0.21), jni pair (`jni` 0.21.1 vs 0.22.4, `jni-sys` 0.3.1 vs 0.4.1).
- RustCrypto generation: `digest` 0.10.7 vs 0.11.3 leads `sha2`, `sha1`, `hmac`, `cipher`, `crypto-common`, `block-buffer`, `cpufeatures`, `inout`, `signature`, `password-hash`, `const-oid`, `der`, `keccak` — one coordinated successor generation, not 14 independent edits.
- rand cluster: `rand` 0.8.8 vs 0.9.5 vs 0.10.3, `rand_core` 0.6.4 vs 0.9.5 vs 0.10.1, `rand_chacha`, `getrandom` shadows above.
- Windows target family: `windows-sys` (four versions), `windows-targets`, seven `windows_*` target crates, `windows-link` 0.2.1 vs 0.101.0. Lock-only on this host (section 4).
- Cheapest single-parent shadows: `wgpu@29.0.4` (`pixels@0.17.2` only), `hashbrown@0.15.5` (`gpu-descriptor` only), `getrandom@0.3.4` (`rand_core@0.9.5` only), `rand@0.8.8` (2 parents). Replacing one parent collapses the whole old version.

## 4. Lock vs host view (reconciliation)

The host default-features tree view and the lockfile answer different questions. Fresh host recount in this lane (the authorized run in section 1, on worktree manifests+lock at HEAD `5b202018637a`):

- Host view now: 2152 output lines; 61 duplicate-section root lines covering 45 unique (name, version) pairs; 16 pairs print exactly twice, the rest once. Doubled pairs: `arrayvec@0.7.9`, `bitflags@2.13.2`, `crypto-common@0.1.7`, `dioxus-vdom-template@0.8.0-alpha.4`, `either@1.19.0`, `fastrand@2.5.0`, `foldhash@0.2.0`, `half@2.7.1`, `libc@0.2.191`, `memchr@2.8.3`, `num-traits@0.2.19`, `once_cell@1.21.4`, `peg-runtime@0.8.6`, `proc-macro2@1.0.107`, `serde_core@1.0.229`, `typenum@1.20.1`.
- Superseded host numbers: the view recorded at `ee2c5f4336` (99 roots / 76 pairs / 23 doubled, with a 60-of-151 pair-coverage subtraction) described that revision's manifests and must not be carried forward. Pair-level host-vs-lock coverage was not recomputed in the recount lane; the section 2 lock totals govern regardless, identically before and after.
- Occurrence repeats are not version duplicates: 13 of the 16 doubled pairs (`arrayvec`, `dioxus-vdom-template`, `either`, `fastrand`, `half`, `libc`, `memchr`, `num-traits`, `once_cell`, `peg-runtime`, `proc-macro2`, `serde_core`, `typenum` at the versions above) are single-version names in the lock. The other 3 (`bitflags@2.13.2`, `crypto-common@0.1.7`, `foldhash@0.2.0`) are versions of duplicate names whose sibling lock versions fall outside this host view. Each doubled pair gets a second section per distinct parent chain; repeated `(*)` leaves carry no extra version.
- Consequence for maintenance: a future lock-consolidation claim must present both counts — lock totals (names / pairs / extra) and a fresh host-tree reconciliation. A host-view change alone proves nothing about lock duplicates. The counted adapter diff changed no lock total; its host-view recount above is a traversal view of the current manifests, not evidence of version consolidation.

## 5. Repeated behavior (actual prior duplication)

### 5.1 Version duplication behavior (lock level)

Every name in section 3 is one crates.io API compiled at two or more semver-incompatible versions. Types do not unify across versions — e.g. `syn` 2 vs 3 ASTs, `rand` 0.8/0.9/0.10 `Rng` traits, `digest` 0.10/0.11 `Digest`, `hashbrown` maps — so no parent of one version can consume another version's values without conversion. The cost is concrete: 79 extra versions = 79 extra compilations of already-present crates, plus the binary-size and type-identity split at every adapter boundary between the two lines. This is upstream-forced duplication (imposing parents require incompatible majors); ARCH-15.1 records the classification, and only parent moves collapse it (section 6).

### 5.2 Planning-read adapter duplication (source level, ARCH-15.2 item)

At HEAD two adapters implemented the same planning-read port; only the planning-server copy was mounted. The worktree consolidation diff (counted here as AFTER, still uncommitted) deletes the manufacturing copy and moves its manufacturing-only reads into the planning copy:

| Copy | Path | HEAD lines / SHA-256 | Worktree after |
|---|---|---|---|
| Planning (was mounted, stays sole owner) | `modules/planning/server/src/adapters/planning_read.rs` | 306 / `710dd59985b041e40234fc5b21dd784bce6ae6296579dfea6bfb897c7a68ae28` | 447 lines / `c5b01b9c9b3a6ccd7a7e3a73fe342b688178de30f4f7ecf42ab63d0a97201998` |
| Manufacturing (unmounted) | `modules/manufacturing/server/src/adapters/planning_read.rs` | 424 / `be9980b392a0e702bb695d93ea7822b13a0206223888be75199c5511702f09b0` | deleted (absent); `pub(crate) mod planning_read;` removed from `adapters/mod.rs` (−1 line) |

Counted worktree diff (`git diff --stat HEAD` + `wc -l` on the paths below):

- Manufacturing-only reads moved, not dropped: `SCENARIO_BY_ID_SQL` (`planning_read.rs:29`), `RECOMMENDATION_BY_ID_SQL` (`:35`), `scenario_by_id` (`:291`) and `recommendation_by_id` (`:334`) now live in the planning copy. Planning copy grows 306 → 447 lines (+141 in the diff stat); adapter copies go 2 → 1 and adapter lines 730 → 447.
- Parallel bodies shimmed to the planning owner: manufacturing `domain/planning.rs` 630 → 11 lines and `application/planning.rs` 105 → 4 lines; planning `domain/planning.rs` 664 → 715 and `application/planning.rs` 30 → 105.
- Public surfaces: manufacturing `public/planning.rs` 17 → 12 lines, now a pure re-export from `erpx_planning_server::public::planning` (the same planning names remain reachable through the manufacturing crate textually); planning `public/planning.rs` 18 → 21 lines.
- Manifest/lock: manufacturing `Cargo.toml` gains `erpx-planning-server.workspace = true`; [Cargo.lock](../../../../Cargo.lock) gains the single corresponding edge and nothing else (section 2). No HTTP adapter path is touched by this diff (section 5.4).
- Mount unchanged: `platform/composition/src/manufacturing.rs` is unmodified in the diff; it imports `PgPlanningWorkspaceRead` from the planning public surface (`:39`) and constructs it at `:319`. The planning copy was and remains the mounted owner.
- Prior state superseded on disposition: [p05-exit-next.md](p05-exit-next.md) section 5.2 first recorded the pair as byte-identical; at HEAD the copies had diverged (hashes above). The counted diff resolves that divergence by moving the manufacturing-only methods to the planning owner before deleting the manufacturing copy.
- Caller text preserved; caller proof is in section 5.5: `modules/manufacturing/server/tests/record_reads.rs:5` still imports through the manufacturing public shim (the only textual hit for that path; external callers outside the manufacturing crate: 0). That internal import is a remaining alias-cleanup candidate for the integrator, not a caller break; it resolves to the planning owner.

### 5.3 Occurrence repeats (not duplication to consolidate)

The doubled pairs in section 4 execute the same compiled code via different parent chains; 13 of the 16 are single-version names in the lock and the other 3 are duplicate-name versions whose siblings sit outside the host view. There is no extra copy to remove for occurrence repeats themselves. Host root-section counts (61 in the fresh recount; 99 at `ee2c5f4336`) are traversal views, not version counts (72 names in the lock); keep the two numbers separate in every reconciliation.

### 5.4 Planning HTTP surfaces: kept distinct (1075 vs 249 lines)

Two owner-local HTTP adapters share the `planning_http.rs` name and a near-identical transport preamble, but they are not identical adapters and the counted consolidation does not merge them. Neither file is modified in the worktree diff (line counts and content unchanged vs HEAD):

| Surface | Path | Lines | `PlanningHttpBackend` operations | `PlanningHttpRequest` fields |
|---|---|---:|---|---|
| Manufacturing | `modules/manufacturing/server/src/adapters/planning_http.rs` | 1075 | `read` (`:43`), `read_scenario` (`:48`), `read_recommendation` (`:56`) | `host`, `holding_slug`, `headers`, `scenario_id`, `recommendation_id` |
| Planning | `modules/planning/server/src/adapters/planning_http.rs` | 249 | `read` only (`:41`) | `host`, `holding_slug`, `headers` |

Worktree SHA-256 (unchanged vs HEAD): manufacturing `7d9992534162cfd393426d4728802e43e5184ac9c3f227f34de0ba4c998ec877`, planning `bf3a005b43b9577aad73c1dfd6b2c1c3da465a566d41ace2285240c7eabc0cac`. Each crate defines its own request/response/backend types (manufacturing trait at `planning_http.rs:42`; planning trait at `:40`), so merging the surfaces would change at least one crate's public HTTP API and its composition callers. Keep both as separate maintenance points by design — divergent behavior (extra scenario/recommendation reads) and API compatibility — and do not count the pair as removable duplication. The `planning_read` consolidation in section 5.2 does not subsume them; any future HTTP merge needs its own API-compat and caller proof, which remains a separate open item and is not claimed here.

### 5.5 Affected-caller proof and shared Postgres harness removal

Caller proof for the section 5.2 consolidation and the harness removal below was run by dispatched verification lanes on the dirty worktree, not in this update lane. File hashes of the consolidation paths were unchanged before and after the first two runs; later runs are bound by test-binary SHA-256 because HEAD moved from `5b202018637a` to `9f4c10303b13` under other lanes during the chain. The chain, in order:

| Stage | Environment | Result |
|---|---|---|
| First two-crate run | Sandbox, loopback denied | `erpx-platform-composition` check (`--features existing-business`) passed (exit 0). Two-crate tests failed (exit 101): manufacturing lib 268 passed / 78 failed, every failure a socket-bind `PermissionDenied` in the sandbox; planning tests were skipped by fail-fast. Superseded by the next stage; not green evidence. |
| Unsandboxed rerun, `--no-fail-fast` | Loopback allowed, no database URL set | Exit 101 solely from missing database env. Manufacturing lib 346 passed / 0 failed (closes the 78 sandbox failures); planning lib 107 passed; totals 616 reported passed / 22 failed / 0 ignored, with 0 logic failures in any non-database test. The 22 failures each panicked `ERPX_TEST_ADMIN_URL required … NotPresent`; 8 further database tests reported `ok` only by early return. Those 30 database tests were therefore unexecuted at this stage. |
| Leased rerun of prebuilt binaries | Leased Postgres on loopback port 49152, `ERPX_TEST_ADMIN_URL` only | The 22 missing cases executed and passed, plus `manufacturing_read_parity_postgres` 1/1: 23 database passes. Remaining failures: 4 blocked before reaching the database by the stale port guard in two prebuilt planning binaries (next paragraph), and 1 parity scope failure after real database execution (superseded by the final parity rerun below). |
| Direct-URL rerun | Own disposable PG18 cluster, ephemeral loopback port, no shared service | Both manufacturing lib database tests passed (exit 0 each): `pg_reserve_refresh_lapsed_rejects_current_and_plans_fresh` and `pg_lock_sources_runs_on_serializable_connection`. A restarted-cluster probe showed the reserve test's committed stub DDL and seed persisted while its serializable transaction rolled back, so neither pass is a vacuous early return. Depth caveat: `pg_lock_sources` ran against the sibling test's stub schema, so it proves the lock SQL executes on a serializable connection, not full-schema lock coverage. |
| Rebuilt harness rerun | Leased Postgres on loopback port 49152, rebuilt binaries at HEAD `9f4c10303b13` | `planning_package_obligations_postgres`: 5 passed / 0 failed (3 database tests + 2 fixture units), exit 0. `planning_plan_execute_postgres`: 3 passed / 0 failed (1 database test + 2 fixture units), exit 0. No skip messages. Binary SHA-256: `cf57b3dde5f6489f93197372d969533b56a9a4752313f75d9a5c508abdd13221` and `74a57bed8f7754b9c681f8ba7ae88a9646448c7fe7ad9bc19e0e4c76d4c0512e`. |
| Final parity rerun on lease | Leased Postgres on loopback `127.0.0.1:49152` (`lease-ok` host/port asserted in-shell; `ERPX_TEST_ADMIN_URL` present, value never recorded), prebuilt binary at HEAD `1384af7665`, run single-threaded from `modules/planning/server` | `planning_read_source_parity_postgres`: 4 passed / 0 failed / 0 ignored in 4.29s, exit 0 — `retained_typescript_reads_match_native_plans_on_one_transaction` ok after the correct trusted scope, plus 3 companion fixture/unit tests ok; env-absent skip branch not taken (variable present). Binary SHA-256 `a92dd651f1032687681beb18561a74752438e5bb5c1e65fd6402c57bc8155b61` (14544032 bytes), identical before and after; source fingerprints over `modules/planning/server` (84 files) identical before and after. No cargo/rustc invocation in that rerun (direct prebuilt binary). |

Tally against the 30 unexecuted database tests from the unsandboxed stage: **30 executed and passed** (23 leased + 2 direct-URL + 4 rebuilt-harness + 1 final parity database case). The final case is `planning_read_source_parity_postgres` (`retained_typescript_reads_match_native_plans_on_one_transaction`): on the `127.0.0.1:49152` lease with the correct trusted scope it passed in the 4.29s single-threaded run above (4 passed in that binary including its 3 companion fixture/unit tests; the database case is the 30th), with the env-absent skip branch not taken. No initially unexecuted database test remains unexecuted at the prebuilt-binary level; the provenance limits of that level are recorded under Risks (section 7).

Shared Postgres harness removal (exact maintenance-point update). Before: the planning crate carried a crate-local copy, `modules/planning/server/tests/support.rs` (91 lines at HEAD, a minimal duplicate of the shared fixture), included via `#[path = "support.rs"]` by `package_obligations_postgres.test.rs` and `plan_execute_postgres.test.rs`. That copy hardcoded loopback port `5432`, database `postgres`, user `erpx_test_admin`. After (worktree diff, re-read here): `modules/planning/server/tests/support.rs` is deleted; both test files include the single shared fixture via `#[path = "../../../../tests/support/rust-postgres.rs"]`; the shared fixture accepts ports `5432 | 49152` (`tests/support/rust-postgres.rs:169` and `:401`) with the same database and user guards. Diff shape here: `support.rs` −91 lines, `package_obligations_postgres.test.rs` 11 lines changed, `plan_execute_postgres.test.rs` 2 lines changed. Proof sequence: prebuilt binaries carrying the old copy failed on the 49152 lease at the assertion `only existing shared PostgreSQL port is authorized, left: 49152, right: 5432` with the database never reached; rebuilt binaries on the shared fixture passed on the same lease with no skips. Going forward there is one harness owner (`tests/support/rust-postgres.rs`); a lease-port change is edited once there, and the planning crate carries no fixture copy to drift. Residual behavior, unchanged by design: every suite using the shared fixture still skips when `ERPX_TEST_ADMIN_URL` is absent, so an `ok` result without that env proves nothing about Postgres; the passes above counted only runs where the lease was set and database execution was confirmed.

Inventory gate. The first verification run's `python3 scripts/docs/foundation-crates.py --check` failed (`crates.csv differs from Cargo metadata`) while other lanes' dirty manifests were present; no regeneration was done in that lane. The register was then regenerated for the consolidation edge: the `erpx-manufacturing-server` row gains the `erpx-planning-server` dependency and the `erpx-planning-server` row gains `erpx-manufacturing-server` as a local consumer. After regeneration the inventory `--check` passed for 76 crates, as recorded by the lead dispatch for this update; this lane did not rerun it (no Cargo command) and verified read-only that [crates.csv](crates.csv) holds 77 lines (header + 76), matching the 76 workspace members.

## 6. Before/after maintenance points (ARCH-15.3 record)

BEFORE (committed HEAD `5b202018637a`; recount verified here):

- Lock state: 72 duplicate names / 151 pairs / 79 extra versions / 932 packages / 683 recorded imposing edges. 60 exact registry pins exist but only 6 intersect duplicates; 66 duplicate names have no direct pin to edit — they move only when their imposing parents upgrade.
- Maintenance point 1 (held shadows, 6 names / 7 shadows): bumping a held pin (`base64`, `const-oid`, `der`, `getrandom`, `sha2`, `syn`) moves the held version only; each shadow persists until every imposing parent in section 3 admits the held major. Each bump therefore needs a parent-by-parent admission check, not a lock-only refresh.
- Maintenance point 2 (family locks): wgpu/naga (29 vs 30), objc2/block2, darling trio, thiserror pair, jni pair, the RustCrypto 0.10→0.11 generation, the rand cluster and the Windows target family collapse only when the imposing parent crates release/move — there is no workspace-side edit that forces them, and each family move is a parent-major upgrade with API breaks, not a lock refresh.
- Maintenance point 3 (single-parent shadows are cheapest): `wgpu@29.0.4` (sole parent `pixels@0.17.2`), `hashbrown@0.15.5` (`gpu-descriptor`), `getrandom@0.3.4` (`rand_core@0.9.5`), `rand@0.8.8` (2 parents). Removing or replacing the one parent collapses the whole old version.
- Adapter state: 2 `planning_read` copies / 730 lines total (424 manufacturing + 306 planning), 1 mounted (planning), plus parallel planning bodies (manufacturing domain/application 630/105 lines; planning 664/30). The copies had diverged (section 5.2): manufacturing-only scenario/recommendation reads were a trait-disposition point, not a plain deletion.
- HTTP state: 2 distinct surfaces (manufacturing 1075 lines, planning 249) with divergent operations/requests — kept points by design, not removable duplication (section 5.4).
- Harness state: 2 Postgres test harnesses — the shared fixture at `tests/support/rust-postgres.rs` (accepts ports `5432 | 49152`) and a planning crate-local duplicate at `modules/planning/server/tests/support.rs` (91 lines, hardcoded port `5432`), included by `package_obligations_postgres.test.rs` and `plan_execute_postgres.test.rs`. Any lease-port change had to be made in both places, and the copy had already drifted (section 5.5).
- Register state: 76 workspace members = 76 [crates.csv](crates.csv) rows, 0 duplicate crate names. No maintenance point on crate identity; the points above are version, adapter, HTTP-API and harness points.

AFTER (worktree consolidation diff — counted here, uncommitted, not integrated by this lane):

- Lock after: identical counts (72 / 151 / 79; 932 packages). Duplicates removed: 0. Dependencies upgraded: none — and none required for the adapter consolidation. Maintenance points 1–3 above (held shadows, family locks, single-parent shadows) all remain open exactly as before; the counted diff neither collapses nor promises to collapse any of them.
- Adapter after: 1 `planning_read` copy / 447 lines, sole owner `modules/planning/server`; manufacturing copy and its `adapters/mod.rs` declaration gone; manufacturing planning bodies reduced to shims (domain 11, application 4, public re-export 12 lines) that keep the same names reachable through the manufacturing crate. Composition mount unchanged (`platform/composition/src/manufacturing.rs:39` import, `:319` construction). Remaining adapter points: the manufacturing shim surface must stay name-compatible with the planning owner, and the internal `record_reads.rs:5` import through the shim remains an alias-cleanup candidate (external callers outside the manufacturing crate: 0).
- Harness after: 1 Postgres test harness. `modules/planning/server/tests/support.rs` deleted (−91 lines); `package_obligations_postgres.test.rs` and `plan_execute_postgres.test.rs` now include the shared fixture at `tests/support/rust-postgres.rs` (ports `5432 | 49152`). Lease-port maintenance now has one edit point and no crate-local copy to drift; the skip-when-`ERPX_TEST_ADMIN_URL`-absent behavior is unchanged (section 5.5).
- Caller results after (section 5.5): composition compile passed; both caller crates green on every non-database test (616 reported passed at the unsandboxed stage, 0 logic failures, 0 ignored); all 30 initially unexecuted database tests executed and passed across the leased, direct-URL, rebuilt-harness and final parity runs; the rebuilt shared-harness binaries passed on the 49152 lease with no skips, and the final parity database case passed on the same lease after the correct trusted scope (4 passed in that binary in 4.29s, exit 0; binary SHA-256 in section 5.5).
- Register after: `crates.csv` regenerated for the one consolidation edge (manufacturing row gains `erpx-planning-server`; planning row gains `erpx-manufacturing-server` as local consumer), still 76 members (77 lines with header, re-read here). Inventory `--check` passed for 76 crates after regeneration, as recorded by the lead dispatch for this update; this lane did not rerun it.
- HTTP points after: unchanged by design — manufacturing 1075 lines and planning 249 lines stay separate maintenance points for divergent behavior and API compatibility (section 5.4). Rollback for the counted diff (recorded for the integrating lane; no git action taken here): restore HEAD versions of the section 5.2 paths, restore `modules/planning/server/tests/support.rs` and the `#[path = "support.rs"]` includes in the two planning test files, restore the prior `crates.csv` rows, and restore the prior one-edge lockfile/manifest state; no data migration is implied.

Status of this record: BEFORE is committed and recount-verified at HEAD `5b202018637a`; AFTER is the counted worktree diff, still uncommitted, with caller proof now recorded complete in section 5.5 (30 of 30 database tests executed and passed at the prebuilt-binary level, parity included). ARCH-15.1's comparison is recorded here; ARCH-15.2/15.3 stay unchecked on live #104 until the diff is integrated at a named SHA, re-counted there, and ticked through the normal board path.

## 7. Risks and next action

- Risks: #104 live state is OPEN and In Progress with ARCH-15.1–15.3 unchecked and 0 comments (refresh fetched 2026-12-26T17:44:22Z at HEAD `9f4c10303b13`); this local file does not tick it. AFTER is uncommitted worktree state, and HEAD moved from `5b202018637a` to `9f4c10303b13` and then to `1384af7665` during the proof chain; the integrated SHA may differ and must be re-counted there, with later proof bound by the binary hashes in section 5.5 rather than a clean tree. Lock duplicates are unchanged (72/151/79): adapter consolidation is not lock consolidation, and no dependency upgrade is required or claimed for it. Host-view counts (61 roots) must not be read as lock counts, and pair-level host/lock coverage was not recomputed in the recount lane. The HTTP pair must not be merged on name similarity (section 5.4). Database evidence is complete only at the recorded prebuilt-binary level: the final parity pass ran a prebuilt binary directly (no cargo/rustc invocation and no rebuild in that rerun, binary SHA-256 unchanged before and after), so it proves that binary passed on the lease now, not that a fresh build from current WIP would reproduce it; it was single-threaded (`--test-threads=1`, no concurrency claim) and lease-scoped to `127.0.0.1:49152` (no claim for port `5432` or any other harness). The two direct-URL manufacturing lib passes used stub DDL (section 5.5), so they do not prove full-schema behavior. The shared fixture still skips silently when `ERPX_TEST_ADMIN_URL` is absent, so future `ok` results without the lease must not be counted as database proof. The inventory `--check` pass for 76 crates after regeneration is lead-recorded for this update and was not rerun in this lane; the register itself was re-read here (77 lines, header + 76).
- Next action: integrate the counted worktree diff (adapter, harness and register) at a named SHA; then re-count lock, adapter, HTTP and harness lines there, confirm the inventory `--check` there (and, if fresh-build proof is required at integration, rebuild and rerun the parity case from that tree rather than relying on the prebuilt binary), and only then tick ARCH-15.2/15.3 on #104. No dependency upgrade is asserted here.
