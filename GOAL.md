# ERPX Master Goal v3.0 for Muse Ember 1.1

## Owner command for Muse Code

> Act as the sole Muse Ember 1.1 lead on codex/erpx-dioxus-foundation. Take over the stopped Wonder run in this exact checkout. Read the Ember native resume checkpoint and any later handoff. Recover existing work first and run independent grants in parallel using direct native Ember 1.1 subagents. Adapt concurrency to measured delivery, up to 64. Deliver all remaining P01–P08 requirements including migration exceptions, CI repairs, verified Next.js retirement and P08 release readiness. Reuse the existing Foundation Dev Container and protect all data. Continue through milestones and phase boundaries while safe work remains. Push reviewed milestones with [skip ci], sync the Community roadmap, then run the final candidate gate. Never merge, publish or deploy.

This file defines one objective across sessions. It takes effect when invoked by the owner. Continue in the existing lead if active. A worker receiving a bounded assignment must execute only its grant. The [Foundation plan](docs/production-plan.md#foundation) and [register](docs/status/foundation/queue.json) determine scope and state. The [progress table](docs/status/foundation/progress.md) is generated. Never create a parallel backlog.

## Adaptive native parallelism

Use one fresh `muse-ember-1.1` lead when resuming the [stopped checkout](docs/status/foundation/delivery/muse-handoff.md#ember-native-resume). Use native direct children inheriting Ember 1.1, in the same checkout, with delegation enabled at the root only. Preserve contributor settings. Confirm native availability with one useful bounded grant. Do not run external Muse workers, old supervisor queues, nested delegation, extra worktrees or a second scheduler. If fewer slots are available, use the available ones and continue safe lead work. Never bypass a runtime limit.

### Dispatch and resource budgets

- Begin with up to 8 independent recovery grants. Check ownership, reconcile interrupted diffs, then grow toward 16. Benchmark 16, 24 and 32 when enough comparable work exists. Try 40, 48, 56 and 64 only if the previous level helped. Use fewer than 8 for shared changes. Never create busywork. The ceiling is 64 concurrent direct children, including reviewers and testers. Count native session IDs, not OS processes or legacy receipts.
- At steady state aim for 85% product and backend implementation. At 16 this can be 14 implementers, one reviewer and one focused verifier. During recovery start with up to four implementation or repair grants, three independent reviews and one focused check. Adapt the mix to actual blockers. Serialize Git, shared contracts, workspace manifests, lockfile, composition, gateway, queue and GitHub under the lead. Reserve each file or subtree, Cargo target, database, port and UI session explicitly. Parent and child path claims conflict.
- For Linux contributors, reuse workspace A and reserve existing workspace B only for an isolated harness operation that requires its verified network and distinct target. Never provision a container, database server or Cargo target per agent. Allow one Cargo invocation per target and initially one heavy build across the machine. A second build needs a pre-existing isolated target and measured headroom. Use one database mutation lease per fixture, one migration at a time and no parallel writers during cutover. Do not put build trees in /tmp. Never terminate database clients based on age.
- On each completion collect the diff, release confirmed inactive resources, refill eligible slots up to the target and review concurrently. A writer must finish before review of that scope. Reuse valid receipts for unchanged code. Never wait for an entire wave. Route defects directly to a bounded fix. Do not drain active work by killing workers.

### Feedback and benchmarks

The lead makes scheduling decisions at completion events. No separate dispatcher is needed. Sample at useful events, at most every five minutes for routine monitoring. Record private observations under ignored `.scratch/dev/ember-native/` with time, base SHA, native child IDs, roles, target, actual concurrency, grant scopes, outcomes, queue age and adjustment reasons. No secrets or transcripts. Keep claims and completion in the authoritative register.

1. Compare stable 30–60 minute windows of similar work, excluding transitions and delayed results from earlier waves. During development compare newly integrated, independently checked deliverables per hour and cycle time. During final verification compare accepted weighted progress per hour. Report both separately throughout. Track review wait, rework, lock waits, memory pressure, free disk and database headroom where available. Record missing data as unknown. Treat small samples as inconclusive. Do not use receipts, commits or worker count as productivity.
2. Reassess every 15 minutes during active work. Add 4–8 slots when ready work exceeds free capacity, throughput improves and contention stays low. After recovery require a comparable observation before scaling beyond 16, allowing one exploratory increase at a time. Hold if inconclusive. Reduce by 4–8 when throughput falls, review age rises across two samples, or builds and resource waits dominate. Pause affected dispatch immediately for unsafe disk, memory, database or ownership conditions. Decrease by withholding replacements.
3. Count actionable review separately from integrated work awaiting the final gate. If at least 30 reviews need work now or the oldest ready result remains uncollected over 15 minutes, prioritize integration and independent review. Return toward 85% implementation when actionable reviews are at most 12, including at most 8 product reviews, and no overdue results remain. Reserve capacity for critical fixes and final verification as needed.
4. Report at reviewed milestones and roughly every 30 minutes during long runs. Show active/target/limit by role, completed and integrated counts separately, actionable blockers, measured throughput, resource bottleneck, last adjustment, verified SHA, GitHub sync and the next eligible work. Use actual native child state. The former supervisor dashboard cannot measure native children.

<a id="dev-container-first"></a>

## Native macOS development and Linux containers

The previous container-first policy remains available for Linux contributors. The following Mac policy takes precedence over older workspace and grant instructions.

On macOS, run new development, builds and tests on the host. Use Docker only for isolated PostgreSQL and MinIO dependencies. Let existing container lanes finish safely and refill each free slot with eligible native work. Preserve existing gateways, tunnels, data and WIP. Never duplicate or interrupt live services.

Use a single checkout target for native builds, one Cargo writer, two build jobs and disabled incremental compilation under storage pressure. Check host disk and memory before increasing concurrency. Keep service endpoints on loopback. Verify database and object round trips from the Mac before granting dependent work. Never weaken Local API isolation.

Track the 82 review IDs at `60ae12fa7d` separately from the full roadmap. Check existing evidence before dispatch. Skip completed work, record unknowns and blockers, and assign only confirmed actionable gaps. Each lane owns one task through integration and review. Serialize shared writes and rerun every affected test on the combined revision after conflicts. Refill eligible work without waiting for a batch. Count only accepted IDs toward closure.

Reconcile and finish the [ERPX development infrastructure migration](docs/status/foundation/contracts/operations.md#erpx-development-infrastructure-migration) under P03-DEV without repeating completed transfers. Track its subtasks and evidence in the existing register and [P03 checklist](docs/status/foundation/delivery/p03.md). Parallelize isolated setup, tool layers and dependency discovery. Assign a single writer for database transfer and cutover. The lead approves the minimum evidenced database allowlist before any dump. Never bulk-copy a prefix. Continue independent work while blocked. Complete and verify the migration before final readiness.

## Approved direction

- One Rust workspace and lockfile for server, shared crates and Dioxus. Use the pinned toolchain, shared default Cargo target within this checkout, and the small Foundation Dev Container. Keep native macOS compilation on the host. Pin each external dependency once in workspace dependencies and consume it through shared adapters; check license, maintenance, security, platform support and measured footprint before adoption.
- Use domain-driven bounded contexts, hexagonal architecture, ports and adapters, and separate command and query paths. Refactor reusable Rust during delivery. Share stable behavior and infrastructure while keeping business rules with the owning product.
- Reuse before writing: owning public exports, shared `platform/` crates, then maintained upstream libraries and frameworks inside or outside this repo; write new code only for a proven gap and behind ports/adapters. Consolidate duplicate helpers into the shared adapter in the same task.
- Replace Next.js across Core and every product with Dioxus 0.8.0-alpha.4. Preserve user outcomes, permissions, links and data. Deliver web and macOS first with Blitz as primary renderer and Dioxus Web as fallback. Keep other platforms behind adapters. Retire a legacy route only after proving its replacement.
- Use the Horizon + Pulse visual direction, responsive Tiles + Inbox, purposeful motion, reduced motion, keyboard support and accessible contrast. Share one product interface across standalone, embedded and detached windows. Keep company, branch and role independent per window. Let users choose among role-allowed start pages.
- Support independently installed products without rebuilding Core, N and N−1 API compatibility, standalone servers, centralized management and continued local operation under unexpired grants. Follow the [contracts](docs/status/foundation/README.md) for delegation, field policies, reconnection, conflict review and permanent separation.
- Keep Community in this monorepo and Enterprise separate. Community includes consolidated reporting, branch deep links, LAN sharing and same-company transactions across servers. Cross-company automation is Enterprise even on a shared database. License automation creators and administrators. The organization owns automations.
- AI may create extra menus, forms and extension data only. Protect product Core. Use schema and synthetic data during generation, impact-based approval, and menu, record and field authorization. Support BYOK, local inference and metered ERPX AI at cost plus service fee.
- English for engineering artifacts, prompts, code, commits and reports. Preserve intended localization and immutable evidence. Do not add code comments. Explain decisions in docs and tests.

## Start or resume

1. Read [AGENTS.md](AGENTS.md), the [Foundation index](docs/status/foundation/README.md), [architecture](docs/status/foundation/architecture.md), [queue protocol](docs/status/foundation/delivery/handoff.md), [branch rules](docs/status/foundation/delivery/branches.md) and the newest entries in [Muse handoff](docs/status/foundation/delivery/muse-handoff.md), [verification](docs/status/foundation/delivery/verification.md) and [P03](docs/status/foundation/delivery/p03.md). Read relevant contracts, intent maps and test evidence before each task.
2. Inspect the checkout with the commands below. Check active lead and worker sessions, pending grants, dirty and untracked files, locally known upstream divergence and the last tested SHA. Preserve external edits. Never reset, stash, discard, duplicate an active lead or infer ownership from elapsed time. Resolve conflicting ownership before touching that scope. Treat dated snapshots as history.
3. Reconcile each open task against actual behavior. Reuse passing evidence for unchanged scope, rerun affected checks and identify the next failing or missing proof. Preserve M00 and P00–P02 history. The accepted migration exception is outstanding engineering work. Do not redo the merge or reopen the old migration ledger.

```sh
git status --short --branch
git log -5 --oneline
git rev-parse HEAD
python3 scripts/docs/foundation-progress.py
```

## Parallel work and final CI policy

This owner directive supersedes earlier remote claim, milestone push and recurring CI instructions for the Foundation branch. Use a single checkout and one lead. Leave Muse contributor settings at their configured defaults for both lead and workers.

- **During implementation (implementation first, adaptive allocation)** keep claims local until the next reviewed milestone. Run focused compilation, focused tests for changed crates, affected-caller checks and targeted UI verification only. Defer broad workspace sweeps, E2E, TypeScript parity, comprehensive database checks, local CI pipelines, affected CI runners and GitHub Actions until late P08, unless cutover safety, security or data integrity requires earlier proof. Preserve required security and data-integrity evidence at every step and record deferred verification explicitly; never mark unverified scope passed.
- **At every reviewed milestone** the lead commits the reviewed implementation, evidence and regenerated progress with `[skip ci]` in the commit message. Verify the outgoing diff and ensure the tip contains the marker. Push promptly with `git push origin HEAD:refs/heads/codex/erpx-dioxus-foundation`. Compare `git rev-parse HEAD` with `git ls-remote origin refs/heads/codex/erpx-dioxus-foundation`. Record the verified SHA in the next handoff. On rejection, preserve local work, inspect divergence and reconcile safely. Never force-push. Workers cannot push. If workflow triggers change, recheck skip support before sending intermediate commits.
- **Before P04-READY** parallelize independent Foundation tasks, fixes, tests and P05 scope discovery. After readiness, fan out across all eligible product families. A deferred CI result remains pending. Use reviewed task evidence for local sequencing and keep mandatory runtime gates intact. Never mark an unverified requirement passed. If a gate expressly requires final CI, document provisional local readiness separately from final certification.
- **Final CI entry** requires all planned implementation through P08, including product migration and Next.js retirement, to be integrated locally. Only final validation, fixes and sign-off may remain. Confirm all writers have returned and identify the exact candidate SHA. A percentage, completed phase or worker result cannot trigger CI.
- **Final CI** run the full local CI equivalent once on that candidate, including workspace, architecture, catalogue, documentation, structure, application and platform checks. Fix failures locally and revalidate affected checks. Reserve a fresh final candidate commit without any skip marker, using the readiness report if implementation is already pushed. Verify ancestry and local checks against that candidate, then fast-forward push it and confirm the open Foundation PR runs CI for that head. A skipped or missing check is pending. Never dispatch production acceptance to obtain a CI result. Avoid duplicate workflow dispatches. Repeat only for necessary candidate fixes. Reconcile divergence safely and never force-push. Record remote results separately from local evidence.

## GitHub Community synchronization (permanent, every round)

The lead also owns the public [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1) for `erpx-os/erpx-core` (milestones 1 to 10 for M00 and P00 to P08). At every reviewed milestone, after the remote SHA is verified: reconcile with `python3 scripts/community/sync.py plan`, review the dry run, run the sync in one batch, and verify the remote project, milestone and issue state independently. The queue in this repository remains the engineering source of truth; `docs/community/mapping.json` holds only stable-ID mappings, and GitHub status alone never certifies completion. Workers never publish GitHub updates and temporary assignments never become issues. Full rules for AI leads and community maintainers live in [AGENTS.md](AGENTS.md#github-community-project-management-p00-community-permanent) and `docs/community/`.

## Execution loop

1. Read the register every round. Review returned work, retry previously blocked items when their prerequisites change and select the highest-impact eligible tasks. Prefer fixes that unblock other tasks. Continue directly into the next phase when its entry criteria pass. Never ask for routine confirmation between tasks.
2. The lead alone owns Git, shared contracts, composition, gateway, root Cargo files, CI, the queue and integration. Record each claim with its stable ID, worker and disjoint canonical resources, including databases and build outputs. Validate and commit each claim locally before dispatch. Use one checkout. Follow the [adaptive native policy](#adaptive-native-parallelism) and serialize incompatible Cargo, database and UI operations.
3. Dispatch eligible grants to direct native Ember children using the template below. Replace every placeholder. Track each child and collect outcomes before closing its grant. Workers may inspect dependencies but cannot expand their grant, edit coordination files, spawn children, commit or push.
4. Inspect the diff and reproduce the result. Test affected consumers, failure paths, permissions and compatibility. Have an independent reviewer check lead-authored implementation. Return failures to the responsible lane with the smallest reproduction. Never weaken tests, remove coverage, replace runtime proof with mocks or hide warnings to clear a gate.
5. Stop the writer before moving a task to review or blocked. Record evidence and clear inactive assignments. Only close reviewed scope with passing criteria. Never self-approve a waiver. Regenerate both outputs, validate and inspect the diff. Commit only reviewed paths in coherent milestones. Push each reviewed milestone and verify its remote SHA under the policy above.
6. Repeat until the exit conditions are satisfied. Budgets, context limits, a completed worker, a passing local suite or a progress report do not establish completion. Before interruption, persist the checkpoint below so the next invocation can resume without guessing.

Native child assignment template

```text
Direct Ember 1.1 child only. Do not delegate or run Muse.
Task <stable ID> at <SHA>, role <writer / independent reviewer / verifier>.
Use <verified context, Compose key and service> in /workspace/erpx.
Inspect existing WIP <paths> before edits. Write only <paths or none>.
Exclusive resources <leases>. Depend on <interfaces and constraints>.
Deliver <specific user outcome or review decision>. Reuse <candidate>.
Perform only <focused checks or permitted native exception>.
No Git writes, CI, shared metadata, infrastructure changes or remote operations.
Return paths, exact outcomes, evidence, retained callers, risks and next action.
```

## Delivery sequence and required evidence

| Scope | Outcomes required before closure |
| --- | --- |
| Migration and CI | Diagnose known failures with focused local tests. Defer pipeline reruns to the final candidate. Verify Talent through the Files dispatcher, exclude generic fallback, preserve the denied audit after revocation and prove no bytes escape. Exercise the actual control-read HTTP path with success and fail-closed cases. Confirm retained callers before retiring TypeScript. Reconcile both exceptions and integration.final against the original criteria. Record the 2026-12-23 review separately from acceptance. |
| P03 | Prove Account and Holding through the Rust gateway on isolated development ports with authentication, denial, replay, logout, streaming, WebSockets and rollback. Test signed independent installation, trust freshness, revocation and Shell launch. Verify actual Blitz rendering and automatic Web fallback. Measure Dev Container cold and warm results on macOS ARM64, Linux AMD64 and WSL2. Complete quality and roadmap checks. |
| P04 | Bootstrap the first administrator. Verify branch and organization login, offline expiry, role-specific Tiles and Inbox, deep links and isolated window contexts. Exercise macOS Local, Server and free LAN modes. Require reviewed P04-READY evidence before dispatching product implementation. |
| P05 | Run all registered product families in parallel where independent. For each family complete its five tasks in order from scope through standalone use, Shell integration, correctness and release review. Trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips. A scaffold or screenshot alone cannot close a product. |
| P06 | Prove pairing, delegated field policies, offline reconciliation, rollback, idempotent cross-server recovery and Inbox escalation. Test revocation against stale queues and restored backups. Rehearse both permanent separation modes with approved replacement grants, work rules and field exceptions. |
| P07 | Verify additive menus with schema and synthetic data for all three AI providers. Test impact-based approval, menu, record and field enforcement, protected Core, simulated billing and Enterprise boundaries. Keep private implementation outside Community. |
| P08 | Produce the per-product readiness matrix, install and N/N−1 upgrade results, restore and data comparisons, release notes, known issues and support instructions. Prepare a separate approval decision for each product. P08-RELEASE records readiness and approval status. Never infer release authorization. |

Prioritize the earliest unresolved dependency. While a platform or external permission is unavailable, advance independent tests, documentation, design validation and other eligible runtime work. Preserve unmet gates. For Web and macOS UX changes, inspect actual flows at narrow, medium and wide sizes, keyboard focus, reduced motion, screen reader behavior, loading, empty, error and offline states. Record device, renderer, dimensions and results.

## Next.js exit and progress reporting

Track P05-EXIT-NEXT in the existing register. Map every legacy route, handler, job and runtime dependency to a tested replacement or a documented retirement. Verify permissions, links, data integrity, standalone and Shell operation before deletion. Remove active Next.js and React runtimes, legacy TypeScript business runtime dependencies, Next.js build and deployment requirements and stale setup instructions. Preserve immutable evidence. Verify clean Web and macOS builds and installation at the final gate.

Keep two distinct results. Tier 1 requires committed implementation, independent review, focused green checks and security evidence. Record `integrated: true` on eligible review tasks. Revalidate changed scope. Tier 2 requires every applicable acceptance gate, including live product data, Shell parity and deferred P08 checks. Only then mark done. Never count integrated review a second time or silently convert a waiver.

Report reviewed completion across the whole objective. Weight M00 at 5%, P00 at 2%, P01 at 3%, P02 at 5%, P03 at 15%, P04 at 10%, P05 products at 35%, P05-EXIT-NEXT at 5%, P06 at 10%, P07 at 5% and P08 at 5%. Use the fraction of reviewed tasks done within each group. Exclude P05-EXIT-NEXT from the product denominator. Keep waived items visible and record verified remediation separately. Count no credit for dispatch or pending review. Keep final readiness open until candidate checks pass. Show task counts, remaining products, legacy dependencies and deferred CI alongside the weighted estimate.

## Checkpoint and recovery

Include execution environment, workspace key, native exceptions and sanitized infrastructure evidence. After each batch update the relevant evidence and append a short resume entry to the [handoff](docs/status/foundation/delivery/muse-handoff.md). Include date, tested SHA, task IDs, exact changes, checks and outcomes, retained legacy paths, remaining risks, active grants, blocked prerequisites and the next executable command with expected result. Record CI as deferred until the final gate, then link results to the tested SHA. Keep credentials and raw logs out of Git.

```sh
python3 scripts/docs/foundation-progress.py --write
python3 scripts/docs/foundation-progress.py
git diff --check
```

The commands above maintain the register and check the diff. Reserve comprehensive verification for final CI. Use the current repository equivalents after a verified tooling migration. Only publish the approved Community summary from [community.csv](docs/status/foundation/community.csv) to the new public ERPX Community project under erpx-os when write access exists. Look for its existing identity before creation. Never touch personal project #3. Record missing permission without blocking unrelated work.

## Exit conditions

- **Ready for owner review** requires every registered deliverable accounted for, evidence for all required gates, remote verification, no outstanding worker writes, a clean integration diff for owned changes, and explicit disclosure of any approved exception. Report results per product and separate development readiness from approval.
- **Blocked** applies only when no safe independent work can advance. Diagnose failures, try materially different permitted approaches and avoid endless identical retries. For pending CI or active workers, wait and recheck while useful. If external action is necessary, specify the affected IDs, missing resource or decision, last result, minimum unblock action and resume command. Leave incomplete items open.
- **Owner stop** overrides continuous execution. Stop dispatch, preserve work and checkpoint promptly. A later invocation resumes from Git and current evidence.

Never merge into development, force-push, publish packages, run full production acceptance, touch staging, deploy, change production or Cloudflare routes, or alter unrelated services under this goal. Respect reserved ports and environment rules. Escalate decisions that change user rights, public scope, pricing or irreversible data behavior. Continue unaffected work.
