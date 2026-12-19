# ERPX Master Goal v3.1 for Muse Ember 1.1

## Owner command for Muse Code

Act as the sole `muse-ember-1.1` lead in this existing checkout on `codex/erpx-dioxus-foundation`. Recover the local WIP below and start fixing the POS build immediately. Run direct native Ember 1.1 children adaptively, up to 64. Complete the original 82 tasks and all other outstanding P01–P08 requirements, including migration exceptions, verified Next.js retirement, integration, release evidence and final CI. Keep working across phase boundaries. Report to the owner in Thai. Use English for engineering artifacts.

This is the combined execution goal and restart record for the owner-invoked lead. A child reads it as context and executes only its assignment. The [Foundation plan](docs/production-plan.md#foundation) defines the product scope. The [Community Roadmap](https://github.com/orgs/erpx-os/projects/1) is the sole live tracker. This file supersedes older instructions to run a Dev Container, an external worker fleet, a local progress queue or a second coordinator on this Mac. Keep contributor settings unchanged.

## Resume the local WIP

The 2026-12-19 [handoff](docs/status/foundation/delivery/muse-handoff.md) was committed at `31b5d4fcd7` after code milestone `f9e13cbbf6`. The outgoing lead stopped dispatch and cancelled the automatic fixture switch. Verify the live state again. Start from the same checkout. The nine unfinished files exist only on this Mac. A fresh clone lacks those edits and the ignored receipts.

Run these read-only checks first. Compare new work against the handoff before editing. Check existing Muse sessions and active writers, compiler processes, ports and fixture owners. Leave unrelated activity alone.

```sh
d=.scratch/dev/codex-resume/native
f="$d/finish82"
git status --short --branch
git rev-parse HEAD
git log -5 --oneline
git diff --cached --name-only
git diff --check
git ls-remote origin refs/heads/codex/erpx-dioxus-foundation
if test -f "$f/handoff-wip.patch"; then
  shasum -a 256 "$f/handoff-wip.patch"
  git apply --reverse --check "$f/handoff-wip.patch"
fi
python3 scripts/community/board.py
docker --context colima-erpx-foundation ps -a --format '{{.Names}} {{.Status}}'
```

The ignored safety copy has SHA-256 `7b20889d5737fd1d90f12f8e3fedf7c7fc5bf270d3b271d3e9faa7d244bfbaaf`. The reverse check succeeded at handoff. It only checks whether the patch is present. Never apply it over existing edits or actually reverse it. If the check fails, reconcile the affected paths against current Git, local evidence and the backup. Protect newer edits. Never reset, clean or stash the tree. Exclude all 11 unrelated `apps/*/src/app/globals.css` edits from delivery. Do not stage the scratch directory, logs, credentials or fixtures.

### Dispatch first

Claim each matching stable ID once on GitHub. If multiple lanes contribute to one task, the lead holds its single claim and splits disjoint scopes privately. Reuse already verified results for completed IDs. Begin all independent work immediately. Split shared changes into isolated drafts for the lead to integrate. Avoid a global wait for infrastructure, P04 sign-off or test capacity. Preserve actual dependency and acceptance gates.

| Lane | WIP already on disk | Next outcome |
| --- | --- | --- |
| POS → PMS, P05-POS-02 through -04 and P06-RETRY | `products/pos/ui/src/lib.rs`, `products/pos/ui/src/port.rs`, `products/pos/ui/src/screens.rs` | Fix E0599, finish exports and mount the panel in standalone and Shell. Prove one charge per command even after lost replies. |
| Customer, P05-CUSTOMER-02 through -04 and P04-SHELL | `apps/launcher/src/customer.rs`, `apps/launcher/src/select.rs` | Verify scoped portal-only Home and direct ticket navigation with a matching Web bundle and server. Keep staff surfaces inaccessible to portal-only users. |
| Inbox and shared routing, P06-RETRY and P04-LOCAL | `platform/composition/src/lib.rs`, `platform/composition/src/pair_pos_verify.rs`, `platform/composition/src/private_development_api.rs`, `platform/composition/src/pair_pos_inbox.rs` | The last file is untracked. Include it in the reviewed change. The lead alone integrates both Customer routing and Inbox handlers in the shared API file. |
| Native infrastructure, P03-DEV | Read the [four-service policy](#four-service-policy) and check the existing services | Keep Nginx and cloudflared together in Docker. Verify the route to the native gateway without interrupting product work. |
| Independent verification and remaining products | Recheck interrupted `poswireverify`, `localschema` and `localcross` work under `$d` | Resume missing checks. Prioritize tasks that unlock multiple products and the earliest unresolved release criteria. |

**POS.** Read `$f/roomnative.log`, `$d/roomclient/result`, `$d/poschargeui/result` and `$d/poschargeui/mount.patch`. At handoff, lines 9730–9731 of `screens.rs` called `flatten()` on single-layer `Option<RoomChargeSubmitReply>` and `Option<PairStatus>`. Check actual types and remove redundant calls. Inspect the mount patch before integrating it. Prevent a second submit even within the same event tick. Preserve the identifiers needed for status lookup across restart. Independently check paths, headers, response decoding, original caller, branch, company, amount and signed room target. On uncertainty check status first. Never blindly resubmit. Prove changed targets conflict, unauthorized actors are denied and a confirmed charge cannot execute twice.

**Inbox.** Read `$d/inboxmount/result`. Verify that a lost reply opens exactly one case for the original actor, that status recovery resolves it, and that an Inbox write failure can be recovered without repeating a settled financial command. Use two isolated installations and temporary test databases on the existing PostgreSQL service. Keep IAM evidence immutable. Use these focused checks as relevant, one Cargo writer at a time.

```sh
cargo test --locked -p erpx-pos-product-ui --lib
cargo test --locked -p erpx-platform-composition --lib --features private-development-api -- pair_command pair_pos_verify pair_pos_submit pair_pos_inbox pair_inbox_bridge pair_pms_owner pair_field_masking local_web_bundle
cargo test --locked -p erpx-launcher customer::screen_tests
```

Use the existing isolated PostgreSQL fixture procedure for `field_sharing_command_postgres`, `pos_pair_cross_server_postgres`, `pair_bridge_recovery` and `deployment_edition_postgres` when impacted. Never substitute a real business database. Review ignored helpers before reuse. Check the actual test verdict, including the number executed, even when a wrapper exits successfully.

**Customer.** The previous Chrome run confirmed the blank Web render and portal sign-in gate were fixed. The last bound Chrome run before the routing change had 14 passes, six skips and one direct ticket 404. Denial checks had 23 passes and three skips. Four bundle checks and 15 native Customer tests passed. A release Web bundle and the synthetic server binary were built. The combined browser run is pending. Use default native features on macOS. Build the Web target through dx for WASM. A host-only web-feature test previously failed inside dioxus-web.

```sh
(cd apps/launcher && dx build -r -p erpx-launcher --web --renderer web --no-default-features --features web --base-path /dom/)
cargo build --locked -p erpx-platform-composition --bin erpx-server --features production-api
```

Reuse verified matching artifacts or rebuild only what changed. Check `$f/deepserver.log` and `$f/bin/server-ticket`. The server feature name does not authorize production access. Inspect `$f/drive-ticket` before use. Confirm exact disposable portalstrict PID, loopback paths, database ownership, migrations, ports and fresh bundle before `bash "$f/drive-ticket"`. If state changed, adapt the isolated fixture rather than stopping an unrelated process. Check `/dom/customer-portal/<holding>/tickets`, ticket detail, staff-only denial, wrong holding, unknown routes and path traversal. Inspect actual Chrome screenshots and page errors. Check native and Blitz behavior separately.

### Prior evidence and open gates

- `eae1807119` fixed browser-safe time access. `f22edee7a2` proved simulated billing without a real invoice. Production fees remain undefined. Never bill a real account.
- `e6a34d4933` introduced migrations 1120–1122 for original caller, deployment edition and signed room target. Prior checks passed for composition, IAM and seven isolated PostgreSQL cases. A subsequent Inbox build passed 162 focused checks before the direct ticket change. Revalidate conflicts and changed callers on the final combined code.
- `6d71b3e77b` updated the beta manual. `f9e13cbbf6` added `automation.cross_company.manage`. Nine catalog and three database tests covered immediate and queued decisions including downgrade. P07-ENT still needs management UI and app, module and field boundary proof.
- P04 still requires clean Mac installation, native save and relaunch, native/Web round trips, unsupported-schema refusal with zero acknowledged writes and a real second LAN device. P08 needs the product matrix, independent checks, clean candidate and per-product decision records. Distinguish a synthetic probe, a real UI run and an owner approval.

<a id="dev-container-first"></a>
<a id="native-macos-development-and-linux-containers"></a>

## Four-service policy

On this Mac the owner explicitly keeps **PostgreSQL, MinIO, Nginx and Cloudflare Tunnel** in Docker. These are the only four permitted ERPX container services. Keep the current instances. No infrastructure migration is pending merely because Nginx is containerized.

Run everything else directly on macOS. This includes Muse and all child agents, Git, GitHub CLI, Rust, Cargo, dx, Blitz, Web, APIs, background jobs, the ERPX application gateway on 3100, scanners, migration and fixture drivers, browser automation, test suites and release builds. Run host clients against the existing services. Use the shared default Cargo target in this checkout. Never start a Dev Container, containerized application, build worker, test runner, duplicate database or per-lane Compose stack on this Mac. Keep other contributors' configurations intact.

| Allowed service | Existing resource in `colima-erpx-foundation` | Evidence to check when relevant |
| --- | --- | --- |
| PostgreSQL | `erpx-macdev-postgres-1` | Host loopback 49152 maps to container 5432. Check readiness and a disposable transaction against the intended test database. |
| MinIO | `erpx-macdev-minio-1` | Host loopback 29000 is the API and 29001 is the console. Check liveness and a scoped temporary object round trip. |
| Nginx | `erpx-local-proxy` | Preserve exact host allowlisting, generic denials, WebSocket upgrades, streaming and forwarding to the native ERPX gateway via `host.docker.internal:3100`. |
| Cloudflare Tunnel | `erpx-local-tunnel` | Keep a single cloudflared connector, its protected secret mount, readiness check and shared proxy network namespace. Verify public development health separately. |

Preserve [Compose networking](ops/cloudflare/erpx-local/compose.yaml) and [Nginx routing](ops/cloudflare/erpx-local/nginx.conf). The connector depends on `network_mode: service:proxy` and `depends_on: proxy`. Do not remove, replace, move or duplicate Nginx. Do not expose a new host listener or bypass the proxy. Treat the pair as one routing dependency. Use an explicit ERPX Docker context without switching the global default. Reuse healthy services. Do not restart the stack merely to inventory it. If an extra ERPX workload is discovered, identify its owner, preserve WIP and migrate its workload to the host only after a verified replacement and rollback plan. Leave unrelated projects untouched.

Check the existing development gateway and public development health. Preserve retired Console and unknown-host 404 behavior, private API isolation and all other routes. Do not modify remote Cloudflare configuration, DNS or tokens. Do not expose databases, object storage or private services through the tunnel. No global prune, volume deletion, VM resize or extra infrastructure. Keep ports 3000, 3001 and 8080 reserved.

Do not repeat completed data transfers. If a proven schema dependency remains, use only the minimum required development databases from `erpx_dev_*`. Preserve originals, verify backup and rollback, and serialize migration writes. Follow the [operations safeguards](docs/status/foundation/contracts/operations.md#erpx-development-infrastructure-migration) subject to this four-service policy. Continue independent work during resource waits.

## Adaptive native parallelism

Use one Ember 1.1 lead and up to 64 direct native `muse-ember-1.1` subagents in the same checkout. Only the lead may delegate. Count active native child IDs across implementation, review and testing. The upper bound is the smaller of 64 and the runtime limit. Preserve contributor settings. Do not create nested agents, external Muse processes, worktrees, extra schedulers or duplicate leads.

### Dispatch and resource budgets

- Give every unfinished stable task a logical lane. One worker owns one bounded outcome at a time. Start every eligible lane up to the measured safe target. Queue only operations that require a busy path, build target, fixture, browser session or other exclusive resource. Do not delay unrelated implementation because two proposals may conflict.
- Keep at least 85% of active children on implementation, repair and integration while eligible coding work exists. Each writer assesses the actual gap, implements it, connects the application and adapters, checks impacted consumers, integrates within its scope and fixes failures through acceptance. Submit exact proposed edits for lead-owned paths. A recommendation or unmounted patch is unfinished work.
- Give each live path one writer. For overlapping paths, prepare independent changes in ignored scratch copies against a known base. Use `diff -u` on copies. Do not use `git apply` from a scratch subdirectory to test patches. It can resolve to the shared repository. Never restore a stale snapshot over another writer's changes.
- The lead integrates continuously, resolves textual and semantic conflicts and verifies every affected caller on the combined revision. Compare each side to the base. Preserve valid behavior from both and return regressions to the responsible lane. Use dependency analysis and targeted tests for shared contracts, security, tenant boundaries, data integrity, retries and recovery. Do not weaken assertions to obtain a pass.
- Serialize Git writes, GitHub mutations, shared contracts, root manifests, the lockfile, composition and gateway integration under the lead. Use one Cargo writer per shared target, one mutation lease per database fixture and one migration at a time. Do not provision extra targets to avoid contention. Use bounded compilation, lower build jobs and disable incremental compilation under storage pressure.
- On every completion collect evidence, release confirmed inactive resources and immediately refill the available slot. Integrate and independently review returned work while other lanes continue. Do not wait for the slowest lane or start fixed waves.

### Feedback and benchmarks

Measure comparable integrated and independently checked outcomes per hour, cycle time, rework, review age, build waits, memory pressure, swap, disk, I/O, CPU and database headroom. Establish a baseline using real work. Increase concurrency in small steps while useful throughput improves. Reduce by withholding replacements when contention, failures or review age rise. Restrict only the saturated resource. Do not kill productive children to rebalance. Temporarily favor integration when it becomes the bottleneck, then restore the implementation share. Shift to acceptance near P08.

Evaluate on completion and at meaningful resource changes. Keep private resource leases in ignored scratch storage. No synthetic busywork or separate progress registry. Report active implementation, review and testing counts, queued lanes, completed and blocked IDs, verified SHA, throughput, constraints and next work at milestones. Do not stop after a report.

## Approved direction

- One Rust workspace and lockfile for server, shared crates and Dioxus. Use the pinned toolchain and shared default Cargo target on macOS. Pin each external dependency once in workspace dependencies and consume it through shared adapters. Check license, maintenance, security, platform support and measured footprint before adoption.
- Use domain-driven bounded contexts, hexagonal architecture, ports and adapters, and separate command and query paths. Refactor reusable Rust during delivery. Share stable behavior and infrastructure while keeping business rules with the owning product.
- Reuse before writing: owning public exports, shared `platform/` crates, then maintained upstream libraries and frameworks inside or outside this repo. Write new code only for a proven gap and behind ports/adapters. Consolidate duplicate helpers into the shared adapter in the same task.
- Replace Next.js across Core and every product with Dioxus 0.8.0-alpha.4. Preserve user outcomes, permissions, links and data. Deliver web and macOS first with Blitz as primary renderer and Dioxus Web as fallback. Keep other platforms behind adapters. Retire a legacy route only after proving its replacement.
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

This owner directive supersedes earlier remote claim, milestone push and recurring CI instructions for the Foundation branch. Use a single checkout and one lead. Leave Muse contributor settings at their configured defaults for both lead and workers.

- **During implementation (implementation first, adaptive allocation)** verify ownership on GitHub and keep transient resource leases local. Run focused compilation, focused tests for changed crates, affected-caller checks and targeted UI verification only. Defer broad workspace sweeps, E2E, TypeScript parity, comprehensive database checks, local CI pipelines, affected CI runners and GitHub Actions until late P08, unless cutover safety, security or data integrity requires earlier proof. Preserve required security and data-integrity evidence at every step and record deferred verification explicitly. Never mark unverified scope passed.
- **At every reviewed milestone** the lead commits the reviewed implementation and sanitized evidence with `[skip ci]` in the commit message. Verify the outgoing diff and ensure the tip contains the marker. Push promptly with `git push origin HEAD:refs/heads/codex/erpx-dioxus-foundation`. Compare `git rev-parse HEAD` with `git ls-remote origin refs/heads/codex/erpx-dioxus-foundation`. Record the verified SHA in the next handoff. On rejection, preserve local work, inspect divergence and reconcile safely. Never force-push. Workers cannot push. If workflow triggers change, recheck skip support before sending intermediate commits.
- **Phase dependencies** allow independent implementation, repair, integration and review in parallel across P01–P08. Respect the actual dependency graph. Preserve P04-READY as a certification gate. Do not withhold unrelated product work or claim certification from provisional results.
- **Final CI entry** requires all planned implementation through P08, including product migration and Next.js retirement, to be integrated locally. Only final validation, fixes and sign-off may remain. Confirm all writers have returned and identify the exact candidate SHA. A percentage, completed phase or worker result cannot trigger CI.
- **Final CI** run the full local CI equivalent once on that candidate, including workspace, architecture, catalogue, documentation, structure, application and platform checks. Fix failures locally and revalidate affected checks. Reserve a fresh final candidate commit without any skip marker, using the readiness report if implementation is already pushed. Verify ancestry and local checks against that candidate, then fast-forward push it and confirm the open Foundation PR runs CI for that head. A skipped or missing check is pending. Never dispatch production acceptance to obtain a CI result. Avoid duplicate workflow dispatches. Repeat only for necessary candidate fixes. Reconcile divergence safely and never force-push. Record remote results separately from local evidence.

## GitHub Community synchronization (permanent, every round)

Use [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1) as the sole live source for task status, ownership, priorities and progress. This supersedes older queue and handoff instructions. The 141 Foundation task cards use Stable Task ID. The 29 linked issues are roadmap summaries. Do not count summaries as tasks. The repository stores implementation, contracts and evidence. Treat queue.json, community.csv, mapping snapshots and generated progress as historical only. Never sync their state back to GitHub.

### Fixed cohort and milestones

The original 82 are a fixed subset of the roadmap. Reconstruct them by stable ID even when local scratch files are missing.

- 72 tasks use `P05-<FAMILY>-<NN>` with suffixes `02`, `03`, `04` and `05` for APPS, ASSETS, CRM, CUSTOMER, FINANCE, IT, LEARN, LEGAL, MANUFACTURING, PEOPLE, PMS, POS, PROJECTS, RECRUIT, SALES, SERVICE, SUPPLY and SUPPORT.
- The other ten are `P03-RENDER`, `P04-LOCAL`, `P04-READY`, `P04-SHELL`, `P06-RETRY`, `P07-BILL`, `P07-ENT`, `P07-MENU`, `P08-MATRIX` and `P08-NOTES`.

The 2026-12-19 board snapshot showed 60 Verification, 22 Blocked and 0 Done. All 18 family submissions and P04-LOCAL, P04-READY, P07-ENT and P08-NOTES were blocked. Refresh these counts before dispatch. Flag missing or duplicate IDs explicitly. Report verified Done / 82 separately from the full roadmap and the weighted estimate. Do not remove hard tasks, count a parent twice or turn reviewer activity into progress.

The lead reserves each scope on the board before dispatch. Inspect one ID with `python3 scripts/community/board.py P06-RETRY`. Use current and valid status names with `--expect` and `--set-status`, then re-read. On conflict, refresh before retrying. Synchronize existing linked GitHub issues and milestones at reviewed checkpoints using gh. Preserve unrelated fields and avoid duplicate issues. Publish sanitized evidence, exact commit links, outstanding criteria and the next action. Keep private worker identifiers and resource locks out of public cards. Do not publish raw test logs or credentials.

## Execution loop

1. Read GitHub Project #1 every round. Review returned work, retry previously blocked items when their prerequisites change and select the highest-impact eligible tasks. Prefer fixes that unblock other tasks. Continue directly into the next phase when its entry criteria pass. Never ask for routine confirmation between tasks.
2. The lead alone owns Git writes, shared contracts, composition, gateway, root Cargo files, CI, GitHub and final integration. Associate each claim privately with its worker and disjoint canonical resources, including databases and build outputs. Verify the claim on the board before dispatch. Use one checkout. Follow the [adaptive native policy](#adaptive-native-parallelism) and serialize incompatible Cargo, database and UI operations.
3. Dispatch eligible grants to direct native Ember children using the template below. Replace every placeholder. Track each child and collect outcomes before closing its grant. Workers may inspect dependencies but cannot expand their grant, edit coordination files, spawn children, commit or push.
4. Inspect the diff and reproduce the result. Test affected consumers, failure paths, permissions and compatibility. Have an independent reviewer check lead-authored implementation. Return failures to the responsible lane with the smallest reproduction. Never weaken tests, remove coverage, replace runtime proof with mocks or hide warnings to clear a gate.
5. Stop the writer before moving a task to review or blocked. Record evidence and clear inactive assignments. Only close reviewed scope with passing criteria. Never self-approve a waiver. Update the board, validate and inspect the diff. Commit only reviewed paths in coherent milestones. Push each reviewed milestone and verify its remote SHA under the policy above.
6. Repeat until the exit conditions are satisfied. Budgets, context limits, a completed worker, a passing local suite or a progress report do not establish completion. Before interruption, persist the checkpoint below so the next invocation can resume without guessing.

Native child assignment template

```text
Direct Ember 1.1 child only. Do not delegate or run Muse.
Task <stable ID> at <SHA>, role <writer / independent reviewer / verifier>.
Use this native macOS checkout and the shared default Cargo target.
Only PostgreSQL, MinIO, Nginx and cloudflared may run in Docker. Reuse them.
Inspect existing WIP <paths> before edits. Write only <paths or none>.
Exclusive resources <leases>. Depend on <interfaces and constraints>.
Evaluate <user outcome>, inspect gaps, implement, wire and fix within your grant.
Prepare precise integration edits for shared files in isolated scratch copies.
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

Track P05-EXIT-NEXT on Project #1. Report implementation, verification, release readiness, migration and Next.js retirement separately. Break down the evidence by product, Web and macOS. Map every legacy route, handler, job and runtime dependency to a tested replacement or a documented retirement. Verify permissions, links, data integrity, standalone and Shell operation before deletion. Remove active Next.js and React runtimes, legacy TypeScript business runtime dependencies, Next.js build and deployment requirements and stale setup instructions. Preserve immutable evidence. Verify clean Web and macOS builds and installation at the final gate.

Keep two distinct results. Tier 1 requires committed implementation, independent review, focused green checks and security evidence. Record integration evidence on the corresponding board card. Revalidate changed scope. Tier 2 requires every applicable acceptance gate, including live product data, Shell parity and deferred P08 checks. Only then mark done. Never count integrated review a second time or silently convert a waiver.

Report reviewed completion across the whole objective. Weight M00 at 5%, P00 at 2%, P01 at 3%, P02 at 5%, P03 at 15%, P04 at 10%, P05 products at 35%, P05-EXIT-NEXT at 5%, P06 at 10%, P07 at 5% and P08 at 5%. Use the fraction of reviewed tasks done within each group. Exclude P05-EXIT-NEXT from the product denominator. Keep waived items visible and record verified remediation separately. Count no credit for dispatch or pending review. Keep final readiness open until candidate checks pass. Show task counts, remaining products, legacy dependencies and deferred CI alongside the weighted estimate.

## Checkpoint and recovery

Record the native environment, stable IDs, affected resources and sanitized service evidence. At each reviewed milestone update the relevant evidence and append a short resume entry to the [handoff](docs/status/foundation/delivery/muse-handoff.md). Include date, tested SHA, task IDs, exact changes, checks and outcomes, retained legacy paths, remaining risks, active grants, blocked prerequisites and the next executable command with expected result. Record CI as deferred until the final gate, then link results to the tested SHA. Keep credentials and raw logs out of Git.

```sh
python3 scripts/community/board.py
git diff --check
```

Read and update GitHub Project #1 directly. Never touch personal project #3.

## Exit conditions

- **Ready for owner review** requires every registered deliverable accounted for, evidence for all required gates, remote verification, no outstanding worker writes, a clean integration diff for owned changes, and explicit disclosure of any approved exception. Report results per product and separate development readiness from approval.
- **Blocked** applies only when no safe independent work can advance. Diagnose failures, try materially different permitted approaches and avoid endless identical retries. For pending CI or active workers, wait and recheck while useful. If external action is necessary, specify the affected IDs, missing resource or decision, last result, minimum unblock action and resume command. Leave incomplete items open.
- **Owner stop** overrides continuous execution. Stop dispatch, preserve work and checkpoint promptly. A later invocation resumes from Git and current evidence.

Never merge into development, force-push, publish packages, run full production acceptance, touch staging, deploy, change production or Cloudflare routes, or alter unrelated services under this goal. Respect reserved ports and environment rules. Escalate decisions that change user rights, public scope, pricing or irreversible data behavior. Continue unaffected work.
