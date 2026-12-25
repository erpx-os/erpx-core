# ERPX Master Goal v3.5 for the Muse Ember 1.1 lead and native subagents

<a id="erpx-master-goal-v34-for-the-muse-ember-11-lead-and-native-subagents"></a>
<a id="owner-command-for-muse-ember-11"></a>

## Owner command for Muse Ember 1.1

Lead this checkout as the sole Muse Ember 1.1 lead on `codex/erpx-dioxus-foundation` under the current owner authorization, which replaces the previous Codex lead. Finish **141/141 unique Foundation tasks** from M00 through P08, plus the separate ARCH (34), GRAPH (24) and BUILD (21) tracking scopes. Treat all recorded counts and revisions as historical. Read the [live task list](#count-and-dispatch-the-full-141) before dispatch. The highest priority is verified closures per hour and reduction of existing dirty paths, not worker count, commit count, lines of code or documentation volume. Start with 8 direct native Muse Ember 1.1 subagents; operate at 8–16 (preferred 12), hard maximum 24, scaled by measured delivery throughput (see [adaptive parallelism](#adaptive-parallelism)). While dirty paths are 200 or more, freeze expansion and prioritize reviewed integration of existing WIP. Continue through implementation, integration, independent review, verified Next.js retirement and final P08 checks until the whole objective is complete, without stopping after a batch, commit or report. Report to the owner in Thai. Use English for engineering artifacts.

The lead alone owns scheduling, coordination, shared contracts and integration, acceptance, resource locks, Git writes, GitHub writes including Project #1 and milestones, and final checks. All engineering — implementation, integration checks, documentation and independent review — is done by direct native Muse Ember 1.1 subagents; do not launch external `muse exec` fleets, nested subagents, inherited fleets, independent supervisors or a second lead, and workers never spawn further workers. Each worker owns one bounded outcome (stable task ID, acceptance checklist, existing WIP/evidence references, allowed write scope, resource restrictions, required focused verification, affected callers, completion evidence) through completion: inspect the actual implementation, reuse valid prior work, close the remaining gaps, integrate into the assigned paths, run focused checks, fix failures, and return a concise receipt (task ID, changed files, proven acceptance items, exact checks and results, tested revision and input hashes, remaining blockers). One worker may receive an exclusive serialized write grant for shared paths. This owner takeover supersedes Codex leadership, the direct-CLI-worker rule and the native-subagent restrictions on this branch, plus earlier coordinator instructions and historical handoff dispatch rules; migration-branch history is preserved for that branch only. Reconcile surviving work before dispatch; do not resume any inherited fleet and do not disturb a live lead session. The 141 Foundation draft IDs on [GitHub Project #1](https://github.com/orgs/erpx-os/projects/1) are the sole Foundation denominator; the separate 34 ARCH issues under GitHub milestone #12 are architecture tracking issues outside the 141 and must not be merged into the count. The numbered pick, dispatch, integration and verify lists in this file and AGENTS.md are evidence checkpoints for sequencing and proof; they add no accepted scope beyond the board card and its acceptance criteria. Outcome-based lanes may touch shared files and folders when the outcome requires it; the lead serializes edits per file, shared semantics are refactored in place rather than duplicated, every affected caller is tested on conflict, and domain ownership stays with the owning bounded context.

Use the [Foundation plan](docs/production-plan.md#foundation) for scope and [GitHub Project #1](https://github.com/orgs/erpx-os/projects/1) for current work and progress. This file combines the goal and restart record. It supersedes the previous review-only cohort, local queue, Dev Container and external worker instructions on this Mac. Keep contributor settings unchanged.

### Restart baseline on 2026-12-20, Bangkok time

Project #1 returned 170 items. The 29 linked roadmap summaries are excluded. The 141 task cards contained **44 Done (31.21%), 51 Verification, 20 Blocked, 14 In Progress, 6 In Review and 6 Backlog**. The last five groups total **97**. These counts describe the observation, never a quota. Recompute on resume and after each accepted change. Never reopen a valid Done task to match the snapshot.

| Task group | Total | Done | Remaining |
| --- | ---: | ---: | ---: |
| M00 | 6 | 5 | 1 |
| P00 | 4 | 4 | 0 |
| P01 | 6 | 6 | 0 |
| P02 | 8 | 8 | 0 |
| P03 | 5 | 2 | 3 |
| P04 | 4 | 1 | 3 |
| P05 products, 18 families | 90 | 18 | 72 |
| P05 Next.js retirement | 5 | 0 | 5 |
| P06 | 5 | 0 | 5 |
| P07 | 4 | 0 | 4 |
| P08 | 4 | 0 | 4 |
| **All tasks** | **141** | **44** | **97** |

All 18 product families still had steps 02–05 open. The other 25 open tasks were `M00-CHECK`, `P03-DEV`, `P03-QUALITY`, `P03-RENDER`, `P04-LOCAL`, `P04-READY`, `P04-SHELL` and every Next.js retirement, P06, P07 and P08 task. Preserve closed prerequisites. Revisit a closed scope only for a proven regression or invalid evidence.

## Resume the local WIP

Historical record — the 2026-12-20 01:10 ICT inspection found one Muse session in this checkout and active native checks. **Under the current owner authorization Muse Ember 1.1 is sole lead (see the owner command above); confirm any previous lead has stopped dispatching before taking ownership in a fresh session.** Never interrupt running workers, steal a lease or start a competing lead. If this is the current Codex lead, adopt existing direct-worker processes and claims in place without inheriting a fleet. After an authorized handoff, confirm the previous lead has stopped dispatch and reconcile any surviving work before replacement.

At inspection, local HEAD and the remote branch both pointed to `1e5b5ef48c`. The initial 20 modified tracked paths grew to 22 as the POS test work continued. One additional integration test was untracked. The index was empty at inspection. This is a moving checkout. Compare against the [previous checkpoint](docs/status/foundation/delivery/muse-handoff.md) at `ee566ae13c` and any later commits. The old POS compile fix and panel (`449fff1ea1`), Customer routing (`fb5c635cf9`) and Inbox wiring (`e397374395`) already landed. Do not reapply earlier patches. Newer milestones include the P08 matrix (`36228d915a`), identity version bindings (`60001a8d80`) and embedded migration inventory (`1e5b5ef48c`). Code landing alone does not certify a card.

Run these read-only checks in the existing checkout, then run the [live task query](#count-and-dispatch-the-full-141). A fresh clone will lack uncommitted work and local receipts. Preserve this owner-requested GOAL.md revision if it is still unstaged. The sole lead should review and checkpoint it separately from product changes with `[skip ci]`.

```sh
d=.scratch/dev/codex-resume/native
muse sessions --json
git status --short --branch --untracked-files=all
git rev-parse HEAD
git log -12 --oneline
git diff --cached --name-only
git diff --stat
git diff --check
git ls-remote origin refs/heads/codex/erpx-dioxus-foundation
docker --context colima-erpx-foundation ps -a --format '{{.Names}} {{.Status}}'
```

Inspect owners of running commands, the shared Cargo target, `$d/cargo.lease`, ports, browser sessions and database fixtures. Inspect untracked files separately. Compare the latest diff and receipts with their tested base before editing. Never reset, clean, stash, blindly replay patches, stage the whole tree or publish scratch files. Keep credentials, local database details and raw logs private. For each path below preserve newer edits and retire instructions superseded by verified commits. If a report conflicts with a newer test log, reconcile the exact source, command, time and verdict.

### Dispatch first

Reserve the matching open IDs on GitHub. Resume existing work before allocating a replacement. Start these repairs and unrelated eligible product work concurrently. Receipt names below are relative to `$d`. Use them to locate evidence and verify acceptance separately.

| Scope at inspection | Local changes and receipts | Next action |
| --- | --- | --- |
| P06-EXIT, P06-LINK | `modules/identity-access/server/Cargo.toml`, three modified `tests/integration/identity_access/rust-field-sharing*.test.rs` files and **untracked** `tests/integration/identity_access/rust-field-sharing-exit-postgres.test.rs`. See `exitlive33`. | Keep the new test with its manifest registration. The newer `pg-exit3.log` passed all three cases after two failures in `pg-exit2.log`. Check the tested diff before reusing its detach, migration, field exception and exactly-once drain evidence. Recheck surviving data and access fences. |
| P06-REVOKE, P06-RETRY, P05-POS and P05-PMS | Modified PostgreSQL tests under `tests/integration/{pos,pms,collaboration}/` plus `tests/unit/pos/{native-pos-work-reads-transport,rust-pos-commands}.test.rs`. See `revokelive33`, `exitlive33/logs`, `posfix34` and `fampos34`. | The filtered revocation check passed. The combined cross-server log showed three failures in four cases, including an unexpected `AwaitingOutcome`. The PMS room-charge test failed. Check `pg-cross3.log`, the latest PMS run and POS transport and refund results before fixing the first remaining divergence. Preserve caller and signed target, revocation after restore, replay protection and one financial effect. Recover unknown outcomes through status and Inbox without blind resubmission. |
| P07-REVIEW and P07-MENU | Four `supplementary_menu*` source files under `modules/agent/server/src/{adapters,application,public}/` and `tests/integration/agent/rust-supplementary-menu-postgres.test.rs`. See `p07review33`. | Reconcile the failed `publish_initial_pending_and_sent_for_review_persist_nothing` test with required denial audit persistence. Keep denied writes out of business state. Verify actual grant issuance, scoped history reads, mounted UI and menu, record and field denial. |
| Product SQL and shared fixtures | Changes under `modules/{inventory,learning,organization,quality}/server/src/adapters/` including Learning plan sources, `tests/unit/quality/read-tail-r41-dedupe.test.ts`, `tests/integration/talent/rust-talent-lifecycle-postgres.test.rs` and `tests/support/rust-postgres.rs`. See `workforcecasts34` and `versionscope34`. | Match each diff to a specific consumer. Verify bigint version bindings, generated SQL and pins with focused checks. Separate formatting churn from behavioral changes. Coordinate shared fixture edits centrally. |
| P03-DEV, P04-LOCAL, P04-READY, P04-SHELL | Four intended containers were running. Both native and public development health returned HTTP 503 with local attachment readiness degraded. Port 3197 had a live listener despite a stale PID file. See `p04ready33`, `embedmig2` and the native gateway diagnostics. | Recheck health, identify the live binary and inspect its current diagnostics before changing anything. Trace dependency readiness, preserve fail-closed checks and avoid duplicate services. Revalidate the embedded migration fix, Web and Blitz flows, clean Mac install, relaunch, schema refusal with zero acknowledged writes and a real second LAN device. Keep outstanding evidence explicit. |
| All remaining product and release lanes | Reconcile `fam*34` receipts, especially `famcustomer34`, `famsales34`, `famfinance34` and `famsupport34`, with the [P08 matrix](docs/status/foundation/delivery/p08-matrix.md) and [release notes](docs/status/foundation/delivery/p08-notes.md). | Reuse matching green results. Address actual gaps across all 18 families and the five Next.js exit tasks. Finish M00-CHECK and the remaining P03–P08 gates alongside these repairs. Keep release approval separate. |

Use the existing disposable PostgreSQL fixture procedure and leases for `field_sharing_exit_postgres`, `pos_pair_cross_server_postgres` and `pms_pair_room_charge_postgres`. Confirm the target and count executed tests, including filtered and skipped cases. For the menu failure, start with `cargo test --locked -p erpx-agent-server --lib -- publish_initial_pending_and_sent_for_review_persist_nothing` when the shared target is free. Rerun only findings still relevant to the current revision. Do not use real business databases.

<a id="dev-container-first"></a>
<a id="native-macos-development-and-linux-containers"></a>

## Four-service policy

On this Mac the owner explicitly keeps **PostgreSQL, MinIO, Nginx and Cloudflare Tunnel** in Docker. These are the only four permitted ERPX container services. Keep the current instances. No infrastructure migration is pending merely because Nginx is containerized.

Run everything else directly on macOS. This includes the Muse Ember lead and its native subagents, Git, GitHub CLI, Rust, Cargo, dx, Blitz, Web, APIs, background jobs, the ERPX application gateway on 3100, scanners, migration and fixture drivers, browser automation, test suites and release builds. Run host clients against the existing services. Use the shared default Cargo target in this checkout. Never start a Dev Container, containerized application, build worker, test runner, duplicate database or per-lane Compose stack on this Mac. Keep other contributors' configurations intact.

| Allowed service | Existing resource in `colima-erpx-foundation` | Evidence to check when relevant |
| --- | --- | --- |
| PostgreSQL | `erpx-macdev-postgres-1` | Host loopback 49152 maps to container 5432. Check readiness and a disposable transaction against the intended test database. |
| MinIO | `erpx-macdev-minio-1` | Host loopback 29000 is the API and 29001 is the console. Check liveness and a scoped temporary object round trip. |
| Nginx | `erpx-local-proxy` | Preserve exact host allowlisting, generic denials, WebSocket upgrades, streaming and forwarding to the native ERPX gateway via `host.docker.internal:3100`. |
| Cloudflare Tunnel | `erpx-local-tunnel` | Keep a single cloudflared connector, its protected secret mount, readiness check and shared proxy network namespace. Verify public development health separately. |

Preserve [Compose networking](ops/cloudflare/erpx-local/compose.yaml) and [Nginx routing](ops/cloudflare/erpx-local/nginx.conf). The connector depends on `network_mode: service:proxy` and `depends_on: proxy`. Do not remove, replace, move or duplicate Nginx. Do not expose a new host listener or bypass the proxy. Treat the pair as one routing dependency. Use an explicit ERPX Docker context without switching the global default. Reuse healthy services. Do not restart the stack merely to inventory it. If an extra ERPX workload is discovered, identify its owner, preserve WIP and migrate its workload to the host only after a verified replacement and rollback plan. Leave unrelated projects untouched.

Check the existing development gateway and public development health. Preserve retired Console and unknown-host 404 behavior, private API isolation and all other routes. Do not modify remote Cloudflare configuration, DNS or tokens. Do not expose databases, object storage or private services through the tunnel. No global prune, volume deletion, VM resize or extra infrastructure. Keep ports 3000, 3001 and 8080 reserved.

Do not repeat completed data transfers. If a proven schema dependency remains, use only the minimum required development databases from `erpx_dev_*`. Preserve originals, verify backup and rollback, and serialize migration writes. Follow the [operations safeguards](docs/status/foundation/contracts/operations.md#erpx-development-infrastructure-migration) subject to this four-service policy. Continue independent work during resource waits.

## Adaptive parallelism

Use one Muse Ember 1.1 lead. Only the lead may dispatch direct native Muse Ember 1.1 subagents in this checkout; every engineering task, including integration checks, documentation and independent review, uses that form only. Count active workers across all roles, excluding the lead, queued assignments and completed workers. Preserve contributor settings (contributor mode). Never use nested agents, external `muse exec` fleets, an inherited fleet, worktrees, extra schedulers, independent supervisors or duplicate leads. Start with 8 workers; normal range 8–16, preferred 12, hard maximum 24. Initial allocation: about 60% integration and card closure, 25% independent verification and review, 15% bug fixes and blocker resolution. If worker capacity is unavailable, queue the work and report the runtime constraint. Prioritize integrating returned work before dispatching additional implementation, and refill only when integration capacity is available.

### Dispatch and resource budgets

- Give every unfinished stable task a logical lane. The live ceiling is the minimum of 24, available native-subagent capacity, eligible independent grants, measured resource capacity, integration capacity and available review capacity. While the dirty-path count (`git status --porcelain -uall`) is 200 or more, freeze expansion: dispatch only reviewed integration, repair, focused tests and affected-caller checks for existing WIP, and start no new feature lanes until it falls below 200. Reassess on each completion; refill only when returned work is integrated or integration capacity is free. Maintain a small ready queue. One worker owns one bounded outcome at a time. Queue operations that require a busy path, build target, fixture, browser session or other exclusive resource. Do not delay unrelated implementation because two proposals may conflict.
- Allocate about 60% of active workers to integration and card closure, 25% to independent verification and review, and 15% to bug fixes and blocker resolution. Each writer assesses the actual gap, implements it, connects the application and adapters, checks impacted consumers, integrates within its scope and fixes failures through acceptance. Deliver actual integrated code; a recommendation or unmounted patch is unfinished work. For lead-owned shared paths, either prepare exact proposed edits in ignored scratch copies or work under an exclusive shared-code integration grant naming those paths.
- Give each live file one writer at a time. Outcome-based lanes may touch shared files and folders when the outcome requires it; the lead serializes edits per file, and a named exclusive shared-code integration grant may serialize a set of shared paths to one worker. Refactor shared semantics in place rather than duplicating them, test every affected caller on conflict, and keep domain ownership with the owning bounded context. For overlapping edits that cannot yet be serialized, prepare independent changes in ignored scratch copies against a known base. Use `diff -u` on copies. Do not use `git apply` from a scratch subdirectory to test patches. It can resolve to the shared repository. Never restore a stale snapshot over another writer's changes.
- The lead integrates continuously, resolves textual and semantic conflicts and verifies every affected caller on the combined revision. Compare each side to the base. Preserve valid behavior from both and return regressions to the responsible lane. Use dependency analysis and targeted tests for shared contracts, security, tenant boundaries, data integrity, retries and recovery. Do not weaken assertions to obtain a pass.
- Serialize Git writes, GitHub mutations, shared contracts, root manifests, the lockfile, composition and gateway integration under the lead. Use one Cargo writer per shared target, one mutation lease per database fixture and one migration at a time. Do not provision extra targets to avoid contention. Use bounded compilation, lower build jobs and disable incremental compilation under storage pressure.
- On every completion collect evidence, release confirmed inactive resources and immediately refill the available slot. Integrate and independently review returned work while other lanes continue. Do not wait for the slowest lane or start fixed waves.

### Feedback and benchmarks

Measure comparable integrated and independently checked outcomes per hour, cycle time, rework, review age, build waits, memory pressure, swap, disk, I/O, CPU and database headroom. Evaluate concurrency every 15 minutes. Start from 8 workers. Increase by 2 only when verified closures progress, the integration backlog is controlled, dirty paths are stable or decreasing, Cargo contention is low, memory and disk headroom are healthy, and independent eligible work exists. Reduce concurrency by 25–50% when workers repeatedly wait for shared resources, the integration backlog grows, dirty paths rise without corresponding closures, review results accumulate without integration, memory pressure or swap grows significantly, workers duplicate the same investigation, or completed outcomes per hour decline. If no card closes for 30 minutes, investigate the actual bottleneck and prioritize the closest achievable closure. If no card closes for 60 minutes, enter recovery mode: stop new feature dispatch, reduce to 4–8 focused workers, select the three closest achievable cards, and integrate and verify them before scaling again. These triggers never weaken acceptance criteria. Restrict only the saturated resource where possible, and do not kill productive workers to rebalance. Shift to acceptance near P08.

Evaluate on completion and at meaningful resource changes. Keep private resource leases in ignored scratch storage. No synthetic busywork or separate progress registry. Report active implementation, review and testing counts, queued lanes, completed and blocked IDs, verified SHA, throughput, constraints and next work at milestones. Do not stop after a report.

## Approved direction

- One Rust workspace and lockfile for server, shared crates and Dioxus. Use the pinned toolchain and shared default Cargo target on macOS. Pin each external dependency once in workspace dependencies and consume it through shared adapters. Check license, maintenance, security, platform support and measured footprint before adoption.
- Use domain-driven bounded contexts, hexagonal architecture, ports and adapters, and separate command and query paths. Refactor reusable Rust during delivery. Share stable behavior and infrastructure while keeping business rules with the owning product.
- Reuse before writing: owning public exports, shared `platform/` crates, then maintained upstream libraries and frameworks inside or outside this repo. Write new code only for a proven gap and behind ports/adapters. Consolidate duplicate helpers into the shared adapter in the same task.
- Replace Next.js totally across Core and every product with Dioxus 0.8.0-alpha.4: total Dioxus cutover, no retained Next.js business runtime at exit. Preserve user outcomes, permissions, links and data. Deliver web and macOS first with Blitz as primary renderer and Dioxus Web as fallback. Keep other platforms behind adapters. Retire a legacy route only after proving its replacement.
- Run each product as an independent service with its own database. Develop and verify under the mandatory local-default workflow first (local service and local database are the default path; remote or shared environments are opt-in exceptions, never the default). Cross-product actions must not wait on a remote call inside a transaction: finish local transaction work, then publish or reconcile across products asynchronously with idempotent, recoverable handling.
- Use the Horizon + Pulse visual direction, responsive Tiles + Inbox, purposeful motion, reduced motion, keyboard support and accessible contrast. Share one product interface across standalone, embedded and detached windows. Keep company, branch and role independent per window. Let users choose among role-allowed start pages.
- Support independently installed products without rebuilding Core, N and N−1 API compatibility, standalone servers, centralized management and continued local operation under unexpired grants. Follow the [contracts](docs/status/foundation/README.md) for delegation, field policies, reconnection, conflict review and permanent separation.
- Keep Community in this monorepo and Enterprise separate. Community includes consolidated reporting, branch deep links, LAN sharing and same-company transactions across servers. Cross-company automation is Enterprise even on a shared database. License automation creators and administrators. The organization owns automations.
- AI may create extra menus, forms and extension data only. Protect product Core. Use schema and synthetic data during generation, impact-based approval, and menu, record and field authorization. Support BYOK, local inference and metered ERPX AI at cost plus service fee.
- English for engineering artifacts, prompts, code, commits and reports. Preserve intended localization and immutable evidence. Do not add code comments. Explain decisions in docs and tests.

## Start or resume

1. Start with the [local recovery checks](#resume-the-local-wip) and [AGENTS.md](AGENTS.md). Check the [Foundation index](docs/status/foundation/README.md), [architecture](docs/status/foundation/architecture.md), [branch rules](docs/status/foundation/delivery/branches.md) and [verification evidence](docs/status/foundation/delivery/verification.md) as each lane requires. A newer verified handoff may supersede the snapshot above.
2. Reconcile each lane against current behavior. Preserve M00 and P00–P02 history while completing outstanding criteria. Do not redo the merge or reopen the old backend migration ledger. Resolve the migration exceptions on this Foundation branch.
3. Classify blockers and immediately assign technical repairs. Fix stale fixtures, missing dependencies, schema issues, permission failures and integration gaps, then retry the original task. When an external device or decision is unavailable, finish independent prerequisites and keep other lanes working. Only request an owner decision when genuinely required.

## Parallel work and final CI policy

This owner directive supersedes earlier remote claim, milestone push and recurring CI instructions for the Foundation branch. Use a single checkout and one Muse Ember 1.1 lead with direct native subagents. Leave contributor settings at their configured defaults for both lead and workers.

- **During implementation (implementation first, adaptive allocation)** verify ownership on GitHub and keep transient resource leases local. Run focused compilation, focused tests for changed crates, affected-caller checks and targeted UI verification only. Defer broad workspace sweeps, E2E, TypeScript parity, comprehensive database checks, local CI pipelines, affected CI runners and GitHub Actions until late P08, unless cutover safety, security or data integrity requires earlier proof. Preserve required security and data-integrity evidence at every step and record deferred verification explicitly. Never mark unverified scope passed.
- **At every reviewed milestone** the lead commits the reviewed implementation and sanitized evidence with `[skip ci]` in the commit message. Verify the outgoing diff and ensure the tip contains the marker. Push promptly with `git push origin HEAD:refs/heads/codex/erpx-dioxus-foundation`. Compare `git rev-parse HEAD` with `git ls-remote origin refs/heads/codex/erpx-dioxus-foundation`. Record the verified SHA in the next handoff. On rejection, preserve local work, inspect divergence and reconcile safely. Never force-push. Workers cannot push. If workflow triggers change, recheck skip support before sending intermediate commits.
- **Phase dependencies** allow independent implementation, repair, integration and review in parallel across P01–P08. Respect the actual dependency graph. Preserve P04-READY as a certification gate. Do not withhold unrelated product work or claim certification from provisional results.
- **Final CI entry** requires all planned implementation through P08, including product migration and Next.js retirement, to be integrated locally. Only final validation, fixes and sign-off may remain. Confirm all writers have returned and identify the exact candidate SHA. A percentage, completed phase or worker result cannot trigger CI.
- **Final CI** run the full local CI equivalent once on that candidate, including workspace, architecture, catalogue, documentation, structure, application and platform checks. Fix failures locally and revalidate affected checks. Reserve a fresh final candidate commit without any skip marker, using the readiness report if implementation is already pushed. Verify ancestry and local checks against that candidate, then fast-forward push it and confirm the open Foundation PR runs CI for that head. A skipped or missing check is pending. Never dispatch production acceptance to obtain a CI result. Avoid duplicate workflow dispatches. Repeat only for necessary candidate fixes. Reconcile divergence safely and never force-push. Record remote results separately from local evidence.

## GitHub Community synchronization (permanent, every round)

Use [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1) as the sole live source for task status, ownership, priorities and progress. This supersedes older queue and handoff instructions. The 141 Foundation task cards use Stable Task ID and are the only cards in the Foundation denominator on [ERPX Community Roadmap (Project #1)](https://github.com/orgs/erpx-os/projects/1); the separate 34 ARCH issues under GitHub milestone #12 sit outside the 141 and must not be merged into the count. The 29 linked issues are roadmap summaries. Do not count summaries as tasks. The repository stores implementation, contracts and evidence. Treat queue.json, community.csv, mapping snapshots and generated progress as historical only. Never sync their state back to GitHub.

### Count and dispatch the full 141

The goal includes all 141 stable IDs. Use this read-only query from the repository root to enumerate the exact outstanding lanes in a fresh session. The fixed membership below identifies scope only. GitHub supplies every status. Match stable IDs even after a draft converts to an issue. Never infer membership from a title, item type, view filter or issue state.

```sh
PYTHONDONTWRITEBYTECODE=1 python3 - <<'PY'
import sys
from collections import Counter, defaultdict

sys.path.insert(0, "scripts/community")
from board import read_board

groups = {
    "M00": "CANDIDATE CHECK HANDOFF MERGE REFS VERIFY",
    "P00": "BASE MAP RECOVERY WIP",
    "P01": "BRANCH INDEX OPEN OWN QUEUE WORDS",
    "P02": "AI APP AUTH DATA OPS TEST TX UI",
    "P03": "CAT CUT DEV QUALITY RENDER",
    "P04": "LOCAL LOGIN READY SHELL",
    "P05-EXIT-NEXT": "BUILD DEPS MAP RUNTIME VERIFY",
    "P06": "EXIT LINK OFF RETRY REVOKE",
    "P07": "BILL ENT MENU REVIEW",
    "P08": "MATRIX NOTES RELEASE UPGRADE",
}
families = (
    "APPS ASSETS CRM CUSTOMER FINANCE IT LEARN LEGAL MANUFACTURING "
    "PEOPLE PMS POS PROJECTS RECRUIT SALES SERVICE SUPPLY SUPPORT"
).split()
expected = {f"{group}-{part}" for group, parts in groups.items() for part in parts.split()}
expected.update(f"P05-{family}-{step:02d}" for family in families for step in range(1, 6))
if len(expected) != 141:
    raise SystemExit("Invalid Foundation task membership")
rows = read_board()
by_id = defaultdict(list)
for row in rows:
    key = row.get("stable Task ID")
    if key in expected:
        by_id[key].append(row)
invalid = sorted(key for key in expected if len(by_id[key]) != 1 or not by_id[key][0].get("status"))
if invalid:
    raise SystemExit(f"Reconcile missing, duplicate or unclassified cards: {invalid}")
states = {key: by_id[key][0]["status"] for key in expected}
counts = Counter(states.values())
done = counts["Done"]
print(f"Done {done}/141 ({100 * done / 141:.2f}%) | remaining {141 - done} | excluded {len(rows) - 141}")
print(dict(sorted(counts.items())))
for key, status in sorted(states.items()):
    if status != "Done":
        print(key, status, sep="\t")
PY
```

If the read is incomplete, stale or ambiguous, preserve the last verified facts, resolve the mismatch and retry. Do not fabricate cards, change the denominator, take over an active claim or report new completion from an incomplete read. Continue already authorized independent work. Keep unrelated cards outside this goal.

- **In Progress** — reconcile current owners, latest commits and dirty work. Continue an active lane or hand off a confirmed inactive grant.
- **In Review and Verification** — match the evidence to the integrated revision, independently check missing criteria and return concrete failures for immediate repair. Do not rerun unchanged proof by default.
- **Blocked** — assign a specific unblock action, dependency and next check. Implement missing prerequisites immediately. Release the physical slot for other work while an external dependency is pending. Retry when it changes.
- **Backlog** — begin every safe independent step now. Map consumers before removal, preserve release gates and queue only dependent operations.
- **Done** — retain existing evidence. If a real regression invalidates acceptance, reopen the same ID with evidence, lower the reported count and reschedule it.

The lead reserves each scope on the board before dispatch. Keep one claim per stable ID across any sequential implementation, review and test grants. Inspect one ID with `python3 scripts/community/board.py P06-RETRY`. Use current and valid status names with `--expect` and `--set-status`, then re-read. On conflict, refresh before retrying. Use one serialized board writer and reuse a fresh read when assigning unrelated lanes. Do not let rate limits stall already claimed work. Synchronize existing linked GitHub issues and milestones at reviewed checkpoints using gh. Verify each write. Close a summary or milestone only when all its mapped tasks and required gates pass. Preserve unrelated fields and avoid duplicate issues. Publish sanitized evidence, exact commit links, outstanding criteria and the next action. Keep private worker identifiers and resource locks out of public cards. Do not publish raw test logs or credentials.

## Execution loop

1. Read GitHub Project #1 every round. Review returned work, retry previously blocked items when their prerequisites change and select the highest-impact eligible tasks. Prefer fixes that unblock other tasks. Continue directly into the next phase when its entry criteria pass. Never ask for routine confirmation between tasks.
2. The Codex lead alone owns scheduling, acceptance, Git writes, shared contracts, composition, gateway, root Cargo files, CI, GitHub including Project #1 and milestones, resource locks and final integration. Associate each claim privately with its worker and disjoint canonical resources, including databases and build outputs. Verify the claim on the board before dispatch. Use one checkout. Follow the [adaptive policy](#adaptive-parallelism) and serialize incompatible Cargo, database and UI operations.
3. Dispatch eligible grants only as direct `muse exec --model muse-ember-1.1 "TASK"` workers using the template below. Replace every placeholder. Track each worker process/session and collect its short receipt before closing its grant. Workers may inspect dependencies but cannot expand their grant, edit coordination files, spawn nested agents or further workers, commit, push or write GitHub. This numbered loop and the numbered lists in AGENTS.md are evidence checkpoints for sequencing, integration and proof; they add no accepted scope beyond the board card and its acceptance criteria.
4. Inspect the diff and reproduce the result. Test affected consumers, failure paths, permissions and compatibility. Have an independent reviewer check lead-authored implementation. Return failures to the responsible lane with the smallest reproduction. Never weaken tests, remove coverage, replace runtime proof with mocks or hide warnings to clear a gate.
5. Stop the writer before moving a task to review or blocked. Record evidence and clear inactive assignments. Never self-approve a waiver. Validate the diff, commit only reviewed paths in coherent milestones, push and verify the remote SHA. Record sanitized evidence and move an ID to Done only after its applicable acceptance criteria pass. Read back its status and refresh the full count.
6. Repeat until the exit conditions are satisfied. Budgets, context limits, a completed worker, a passing local suite or a progress report do not establish completion. Before interruption, persist the checkpoint below so the next invocation can resume without guessing.

Worker assignment template

```text
You are a direct muse-ember-1.1 worker dispatched by the Codex lead via muse exec. Do not delegate, spawn nested agents or launch further workers.
Task <stable ID> at <SHA>, role <writer / independent reviewer / verifier>.
Use this native macOS checkout and the shared default Cargo target.
Only PostgreSQL, MinIO, Nginx and cloudflared may run in Docker. Reuse them.
Inspect existing WIP <paths> before edits. Write only <paths or none>.
Exclusive resources <leases>. Depend on <interfaces and constraints>.
Evaluate <user outcome>, inspect gaps, implement, wire and fix within your grant.
Shared files and folders may be in scope for the outcome; the lead serializes edits per file (or names an exclusive shared-code integration grant for those files). Refactor shared semantics in place rather than duplicating them, test every affected caller on conflict, and keep domain ownership. Prepare precise integration edits in isolated scratch copies only for overlapping edits that are not yet serialized.
Run <focused checks>, including affected consumers. Repair regressions.
For review-only grants, independently reproduce and report issues without writes.
No Git writes, CI, shared metadata, infrastructure changes or remote operations.
Return paths, exact outcomes, evidence, retained callers, risks and next action.
```

## Delivery sequence and required evidence

| Scope | Outcomes required before closure |
| --- | --- |
| P01–P02 | Close any remaining workspace, shared-contract, native toolchain, design system and N/N−1 compatibility gaps. Keep already accepted evidence intact. |
| Migration and CI | Diagnose known failures with focused local tests. Defer pipeline reruns to the final candidate. Verify Talent through the Files dispatcher, exclude generic fallback, preserve the denied audit after revocation and prove no bytes escape. Exercise the actual control-read HTTP path with success and fail-closed cases. Confirm retained callers before retiring TypeScript. Reconcile both exceptions and integration.final against the original criteria. Record the 2026-12-23 review separately from acceptance. Never predate a result. |
| P03 | Prove Account and Holding through the Rust gateway on isolated development ports with authentication, denial, replay, logout, streaming, WebSockets and rollback. Test signed independent installation, trust freshness, revocation and Shell launch. Verify actual Blitz rendering and automatic Web fallback. Use native macOS measurements. Preserve outstanding Linux, WSL2 and contributor-container evidence as separate requirements for the appropriate environments. Never certify them from a Mac host run. Complete quality and roadmap checks. |
| P04 | Bootstrap the first administrator. Verify branch and organization login, offline expiry, role-specific Tiles and Inbox, deep links and isolated window contexts. Exercise macOS Local, Server and free LAN modes. Require reviewed P04-READY evidence before certifying dependent products. |
| P05 | Run all registered product families in parallel where independent. Validate scope, standalone use, Shell integration, correctness and release review in dependency order. Run independent work concurrently. Trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips. A scaffold or screenshot alone cannot close a product. |
| P06 | Prove pairing, delegated field policies, offline reconciliation, rollback, idempotent cross-server recovery and Inbox escalation. Test revocation against stale queues and restored backups. Rehearse both permanent separation modes with approved replacement grants, work rules and field exceptions. |
| P07 | Verify additive menus with schema and synthetic data for all three AI providers. Test impact-based approval, menu, record and field enforcement, protected Core, simulated billing and Enterprise boundaries. Keep private implementation outside Community. |
| P08 | Produce the per-product readiness matrix, install and N/N−1 upgrade results, restore and data comparisons, release notes, known issues and support instructions. Prepare a separate approval decision for each product. P08-RELEASE records readiness and approval status. Never infer release authorization. |

Prioritize the earliest unresolved dependency. While a platform or external permission is unavailable, advance independent tests, documentation, design validation and other eligible runtime work. Preserve unmet gates. For Web and macOS UX changes, inspect actual flows at narrow, medium and wide sizes, keyboard focus, reduced motion, screen reader behavior, loading, empty, error and offline states. Record device, renderer, dimensions and results.

## Next.js exit and progress reporting

Track the five P05-EXIT-NEXT tasks on Project #1. Report implementation, verification, release readiness, migration and Next.js retirement separately. Break down the evidence by product, Web and macOS. Map every legacy route, handler, job and runtime dependency to a tested replacement or a documented retirement. Verify permissions, links, data integrity, standalone and Shell operation before deletion. Remove active Next.js and React runtimes, legacy TypeScript business runtime dependencies, Next.js build and deployment requirements and stale setup instructions. Preserve immutable evidence. Verify clean Web and macOS builds and installation at the final gate.

Keep two distinct results. Tier 1 requires committed implementation, independent review, focused green checks and security evidence. Record integration evidence on the corresponding board card. Revalidate changed scope. Tier 2 requires every applicable acceptance gate, including live product data, Shell parity and deferred P08 checks. Only then mark Done. Apply late release gates to the IDs that require them. Do not require unrelated tasks to wait for P08. Never count integrated review a second time or silently convert a waiver.

Use **Done / 141** for every Foundation goal progress update. Compute the percentage as `100 × unique Done / 141` after a complete Project read. Show two decimals in text. If the tool accepts only whole numbers, round down. Always show remaining as `141 − Done`. Worker counts, subtasks, commits, passing tests, review activity, waived criteria, weighted estimates and parent issues add no credit. Completion measures accepted tasks, not effort or an ETA. Keep release readiness and owner authorization explicit even at 141/141.

At each milestone report `Done D/141 (P%) | remaining R | statuses | implementation I / review V / testing T | active A / adaptive target C (cap 64) | queued Q | blocked B | verified SHA | CI | next actions`. Count distinct tasks separately from worker slots. Surface the oldest blocker and the next unblock action. Do not treat a milestone report as a stopping point.

## Checkpoint and recovery

Record the checkout environment, stable IDs, affected resources, tested SHA and sanitized service evidence. At each reviewed milestone update the relevant evidence and append a short resume entry to the [handoff](docs/status/foundation/delivery/muse-handoff.md). Include date, tested SHA, task IDs, exact changes, checks and outcomes, retained legacy paths, remaining risks, active grants, blocked prerequisites and the next executable command with expected result. Record CI as deferred until the final gate, then link results to the tested SHA. Keep credentials and raw logs out of Git.

```sh
python3 scripts/community/board.py
git diff --check
```

Read and update GitHub Project #1 directly. Never touch personal project #3.

## Exit conditions

- **141/141 complete** requires a fresh read showing exactly 141 distinct in-scope Done cards, zero remaining tasks, evidence for all required gates, remote verification, no outstanding worker writes, a clean integration diff for owned changes, and explicit disclosure of any approved exception. Report results per product and separate development readiness from approval.
- **Goal blocked** applies only when no safe independent work can advance. An individual blocked card does not stop other lanes. Diagnose failures, try materially different permitted approaches and avoid endless identical retries. For pending CI or active workers, wait and recheck while useful. If external action is necessary, specify the affected IDs, missing resource or decision, last result, minimum unblock action and resume command. Leave incomplete items open.
- **Owner stop** overrides continuous execution. Stop dispatch, preserve work and checkpoint promptly. A later invocation resumes from Git and current evidence.

Never merge into development, force-push, publish packages, run full production acceptance, touch staging, deploy, change production or Cloudflare routes, or alter unrelated services under this goal. Respect reserved ports and environment rules. Escalate decisions that change user rights, public scope, pricing or irreversible data behavior. Continue unaffected work.
