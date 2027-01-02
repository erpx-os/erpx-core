# BUILD-01 verification

Status: focused caller, storage, and rollback evidence passes on the bound inputs below. This is not acceptance: authenticated UI verification and a fresh run on a single clean candidate are still pending.

## Integrated commits

- `9f4c10303b132b30bc79a5c7b57c67914f082f51` — workspace defaults and component clear values (`modules/agent/server/src/application/workspace_generation.rs`, `modules/agent/server/src/domain/workspace_components.rs`).
- `5524de110263c7fad9f9b3f1a74321554442f62c` — published field binding contract in lifecycle tests (`tests/integration/agent/rust-supplementary-menu-lifecycle-postgres.test.rs`, test payload only: `extensionField`, two cases).

Bound source hashes (SHA-256 prefixes) match the evidence runs and current HEAD: `workspace_generation.rs` `0cf8a50b`, `workspace_components.rs` `435bad75`, lifecycle fixture `b6c70fa1`, `workspace_publication.rs` `1f02eb77`, `workspace_publication_http.rs` `216ce632`.

## Caller evidence

- Navigation: 63 passed, 0 failed — contracts `workspace::tests` 18, UI `workspace_navigation` 35, launcher shown screens / supplementary entries 8, apps product UI `published_workspace_pages` 2. The contracts result reused a cached binary on unchanged sources; no fresh-compile claim is made for it.
- Composition library: 223 passed, 0 failed, 0 ignored in the selected publication, generation, query, revision-lookup, VIP grant/qualification, and supplementary-menu filters. The PostgreSQL lifecycle binary in that run was built only and not executed there.
- Agent server library: 490 passed, 0 failed, 1 ignored (no-database selection). The ignored case is listed under Not claimed.

## Storage evidence

- Supplementary menu generation PostgreSQL: 3 passed, 0 failed, 0 ignored on leased loopback PostgreSQL.
- Supplementary menu PostgreSQL suite: 15 passed, 0 failed, 1 ignored-not-run in that suite run (role-fixture case below).
- Role activation grant boundary: 1 passed separately via `--ignored` on a private disposable PostgreSQL 18 cluster, since removed. Direct insert, update, and delete on `workspace_document_activation_grants` were denied, and same-actor grant creation was rejected. This proves that named case only, not the suite run above.
- Lifecycle PostgreSQL: 4 passed, 0 failed, 0 ignored on leased loopback PostgreSQL — disable/uninstall through the composition router, revoked-approver widening denial with note masking, stale-approval binding-escalation denial, and approval-race exact-pending-revision-only publish. The passing run executed a prebuilt binary whose fixture hash matches current HEAD; a fresh build from HEAD is not shown by that run.

## Publish and rollback evidence

- `service_publishes_rolls_back_and_rejects_stale_replay`: 1 passed on leased PostgreSQL with the database present (9.32s; migrate, seed, publish, rollback, stale-replay rejection all exercised).
- `pg345_revision_insert_read_publish_rollback`: 1 passed on leased PostgreSQL via `--ignored` (5.08s). In the no-database agent runs it was ignored; only the leased `--ignored` run is claimed here.
- Lifecycle publish guards above: stale approval cannot publish a binding escalation, and only the exact pending revision publishes in an approval race.

## Failures corrected in the evidence chain

- Agent library first run: 488 passed, 2 failed, 1 ignored. Both failures were workspace-generation fixture cases expecting success, where a string default sat on a Number field and was correctly rejected by the strict kind rule. The correction was test-fixture only (string cases moved to the Text field; numeric cases isolated from a default text value). Re-run: 490 passed, 0 failed, 1 ignored.
- Lifecycle first leased run on the earlier fixture: 2 passed, 2 failed (stale-approval publish returned 422 instead of 200-denied; approval race returned 422 instead of 409). The payloads used the unpublished `extension_field` name. Commit `5524de1102` changes only the test payloads to the published `extensionField`. The later leased run on that fixture passed 4/4. No production code changed in `5524de1102`.

## Not claimed

- Ignored or not executed in their originating runs: `pg345_revision_insert_read_publish_rollback` (no-database runs), `workspace_revision_app_role_activation_grant_boundary` (suite run), and the lifecycle binary in the build-only composition run. Each is claimed only for its later separate execution named above.
- Cached contracts binary (no fresh compile), prebuilt lifecycle binary (no fresh-build reproduction), and any broad suite, CI, or end-to-end run. None were run for this evidence set.

## Pending

- Authenticated UI verification, including role-filtered rendering with a signed-in session. No evidence in this set covers it.
- Clean candidate: one fresh build and focused re-run of the caller, storage, and rollback selections on a single clean SHA. The evidence above was gathered across moving HEADs with bound hashes unchanged, and the worktree still carries unrelated dirty paths.
- Acceptance remains with the lead reviewer against a live board refresh; this document records evidence only.
