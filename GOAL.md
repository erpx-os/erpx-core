# ERPX 1.5 continuous delivery goal

## Owner command for Muse Code

> Act as the sole Muse Ember 1.1 lead in this checkout. Execute GOAL.md end to end on codex/erpx-dioxus-foundation. Reconcile the current work, finish the migration exceptions and CI repairs, then deliver every remaining eligible task through P08-RELEASE readiness. Use Muse Ember 1.1 for every direct subagent. Implement, test, review, integrate, document and continue automatically across batches and phases. Never finish merely because one milestone, prompt or worker completed. Keep advancing independent work around blockers. Preserve all authorization boundaries. Finish with verified readiness evidence or an actionable account of why no authorized work remains possible. Do not publish a release or deploy.

This file defines one objective across sessions. It takes effect when invoked by the owner. Continue in the existing lead if active. A worker receiving a bounded assignment must execute only its grant. The [Foundation plan](docs/production-plan.md#foundation) and [register](docs/status/foundation/queue.json) determine scope and state. The [progress table](docs/status/foundation/progress.md) is generated. Never create a parallel backlog.

## Approved direction

- One Rust workspace and lockfile for server, shared crates and Dioxus. Use the pinned toolchain, shared default Cargo target within this checkout, and the small Foundation Dev Container. Keep native macOS compilation on the host.
- Use domain-driven bounded contexts, hexagonal architecture, ports and adapters, and separate command and query paths. Refactor reusable Rust during delivery. Share stable behavior and infrastructure while keeping business rules with the owning product.
- Replace Next.js across Core and every product with Dioxus 0.8.0-alpha.4. Preserve user outcomes, permissions, links and data. Deliver web and macOS first with Blitz as primary renderer and Dioxus Web as fallback. Keep other platforms behind adapters. Retire a legacy route only after proving its replacement.
- Use the Horizon + Pulse visual direction, responsive Tiles + Inbox, purposeful motion, reduced motion, keyboard support and accessible contrast. Share one product interface across standalone, embedded and detached windows. Keep company, branch and role independent per window. Let users choose among role-allowed start pages.
- Support independently installed products without rebuilding Core, N and N−1 API compatibility, standalone servers, centralized management and continued local operation under unexpired grants. Follow the [contracts](docs/status/foundation/README.md) for delegation, field policies, reconnection, conflict review and permanent separation.
- Keep Community in this monorepo and Enterprise separate. Community includes consolidated reporting, branch deep links, LAN sharing and same-company transactions across servers. Cross-company automation is Enterprise even on a shared database. License automation creators and administrators. The organization owns automations.
- AI may create extra menus, forms and extension data only. Protect product Core. Use schema and synthetic data during generation, impact-based approval, and menu, record and field authorization. Support BYOK, local inference and metered ERPX AI at cost plus service fee.
- English for engineering artifacts, prompts, code, commits and reports. Preserve intended localization and immutable evidence. Do not add code comments. Explain decisions in docs and tests.

## Start or resume

1. Read [AGENTS.md](AGENTS.md), the [Foundation index](docs/status/foundation/README.md), [architecture](docs/status/foundation/architecture.md), [queue protocol](docs/status/foundation/delivery/handoff.md), [branch rules](docs/status/foundation/delivery/branches.md) and the newest entries in [Muse handoff](docs/status/foundation/delivery/muse-handoff.md), [verification](docs/status/foundation/delivery/verification.md) and [P03](docs/status/foundation/delivery/p03.md). Read relevant contracts, intent maps and test evidence before each task.
2. Inspect the checkout with the commands below. Check active lead and worker sessions, pending grants, dirty and untracked files, upstream divergence and the SHA under CI. Preserve external edits. Never reset, stash, discard, duplicate an active lead or infer ownership from elapsed time. Resolve conflicting ownership before touching that scope. Treat dated snapshots as history.
3. Reconcile each open task against actual behavior. Reuse passing evidence for unchanged scope, rerun affected checks and identify the next failing or missing proof. Preserve M00 and P00–P02 history. The accepted migration exception is outstanding engineering work. Do not redo the merge or reopen the old migration ledger.

```sh
git status --short --branch
git log -5 --oneline
git rev-parse HEAD
git ls-remote origin refs/heads/codex/erpx-dioxus-foundation
python3 scripts/docs/foundation-progress.py
gh pr checks 60 --repo erpx-os/erpx-core
```

## Execution loop

1. Read the register every round. Review returned work, retry previously blocked items when their prerequisites change and select the highest-impact eligible tasks. Prefer fixes that unblock other tasks. Continue directly into the next phase when its entry criteria pass. Never ask for routine confirmation between tasks.
2. The lead alone owns Git, shared contracts, composition, gateway, root Cargo files, CI, the queue and integration. Record each claim with its stable ID, worker and disjoint canonical resources, including databases and build outputs. Follow the queue protocol for a verified fast-forward claim before dispatch. Use one checkout. Keep up to 64 direct workers within actual capacity and available independent scopes. Refill eligible lanes as results arrive. Serialize incompatible Cargo, database and UI operations.
3. Send each worker a concrete grant using the command below. Replace every placeholder. Keep agent logs private under ignored `.scratch/dev/`. Workers may inspect dependencies but cannot expand their grant, edit shared coordination files, spawn children, commit or push.
4. Inspect the diff and reproduce the result. Test affected consumers, failure paths, permissions and compatibility. Have an independent reviewer check lead-authored implementation. Return failures to the responsible lane with the smallest reproduction. Never weaken tests, remove coverage, replace runtime proof with mocks or hide warnings to clear a gate.
5. Stop the writer before moving a task to review or blocked. Record evidence and clear inactive assignments. Only close reviewed scope with passing criteria. Never self-approve a waiver. Regenerate both outputs, validate and inspect the diff. Commit only reviewed paths in coherent milestones. Push only fast-forward updates to the Foundation branch and compare remote SHA with the intended commit. On divergence, fetch and reconcile before retrying. Check CI for that SHA and repair regressions while other independent work proceeds.
6. Repeat until the exit conditions are satisfied. Budgets, context limits, a completed worker, a passing local suite or a progress report do not establish completion. Before interruption, persist the checkpoint below so the next invocation can resume without guessing.

```sh
muse exec --model muse-ember-1.1 --contributor-mode off "Worker only. Task <ID> at <SHA>. Write only <paths>. Exclusive resources <resources>. Deliver <behavior>. Preserve <constraints>. Run <checks>. Return changed paths, results, remaining callers, risks and next command. No Git writes, shared metadata edits or delegation."
```

## Delivery sequence and required evidence

| Scope | Outcomes required before closure |
| --- | --- |
| Migration and CI | Check current native and affected jobs. Verify Talent through the Files dispatcher, exclude generic fallback, preserve the denied audit after revocation and prove no bytes escape. Exercise the actual control-read HTTP path with success and fail-closed cases. Confirm retained callers before retiring TypeScript. Reconcile both exceptions and integration.final against the original criteria. Record the 2026-12-23 review separately from acceptance. |
| P03 | Prove Account and Holding through the Rust gateway on isolated development ports with authentication, denial, replay, logout, streaming, WebSockets and rollback. Test signed independent installation, trust freshness, revocation and Shell launch. Verify actual Blitz rendering and automatic Web fallback. Measure Dev Container cold and warm results on macOS ARM64, Linux AMD64 and WSL2. Complete quality and roadmap checks. |
| P04 | Bootstrap the first administrator. Verify branch and organization login, offline expiry, role-specific Tiles and Inbox, deep links and isolated window contexts. Exercise macOS Local, Server and free LAN modes. Require reviewed P04-READY evidence before dispatching product implementation. |
| P05 | Run all registered product families in parallel where independent. For each family complete its five tasks in order from scope through standalone use, Shell integration, correctness and release review. Trace real user journeys to legacy intent, test allowed and denied roles and verify data round trips. A scaffold or screenshot alone cannot close a product. |
| P06 | Prove pairing, delegated field policies, offline reconciliation, rollback, idempotent cross-server recovery and Inbox escalation. Test revocation against stale queues and restored backups. Rehearse both permanent separation modes with approved replacement grants, work rules and field exceptions. |
| P07 | Verify additive menus with schema and synthetic data for all three AI providers. Test impact-based approval, menu, record and field enforcement, protected Core, simulated billing and Enterprise boundaries. Keep private implementation outside Community. |
| P08 | Produce the per-product readiness matrix, install and N/N−1 upgrade results, restore and data comparisons, release notes, known issues and support instructions. Prepare a separate approval decision for each product. P08-RELEASE records readiness and approval status. Never infer release authorization. |

Prioritize the earliest unresolved dependency. While a platform or external permission is unavailable, advance independent tests, documentation, design validation and other eligible runtime work. Preserve unmet gates. For Web and macOS UX changes, inspect actual flows at narrow, medium and wide sizes, keyboard focus, reduced motion, screen reader behavior, loading, empty, error and offline states. Record device, renderer, dimensions and results.

## Checkpoint and recovery

After each batch update the relevant evidence and append a short resume entry to the [handoff](docs/status/foundation/delivery/muse-handoff.md). Include date, tested SHA, task IDs, exact changes, checks and outcomes, retained legacy paths, remaining risks, active grants, blocked prerequisites and the next executable command with expected result. Record CI links against the tested SHA. Keep credentials and raw logs out of Git.

```sh
python3 scripts/docs/foundation-progress.py --write
python3 scripts/docs/foundation-progress.py
python3 scripts/docs/foundation-crates.py --check
bun run docs:check
bun run structure:check
git diff --check
```

Run the affected Rust, application, architecture, catalogue, integration and UI checks in addition to these documentation checks. Use the current repository equivalents after a verified tooling migration. Only publish the approved Community summary from [community.csv](docs/status/foundation/community.csv) to the new public ERPX Community project under erpx-os when write access exists. Look for its existing identity before creation. Never touch personal project #3. Record missing permission without blocking unrelated work.

## Exit conditions

- **Ready for owner review** requires every registered deliverable accounted for, evidence for all required gates, remote verification, no outstanding worker writes, a clean integration diff for owned changes, and explicit disclosure of any approved exception. Report results per product and separate development readiness from approval.
- **Blocked** applies only when no safe independent work can advance. Diagnose failures, try materially different permitted approaches and avoid endless identical retries. For pending CI or active workers, wait and recheck while useful. If external action is necessary, specify the affected IDs, missing resource or decision, last result, minimum unblock action and resume command. Leave incomplete items open.
- **Owner stop** overrides continuous execution. Stop dispatch, preserve work and checkpoint promptly. A later invocation resumes from Git and current evidence.

Never merge into development, force-push, publish packages, run full production acceptance, touch staging, deploy, change production or Cloudflare routes, or alter unrelated services under this goal. Respect reserved ports and environment rules. Escalate decisions that change user rights, public scope, pricing or irreversible data behavior. Continue unaffected work.
