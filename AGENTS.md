# AGENTS.md

ERPX is an operations platform for finance, purchasing, inventory, and field service rooted at this directory. This `codex/erpx-dioxus-foundation` branch carries the Rust and Dioxus foundation; legacy Next.js applications remain only during the migration recorded in `docs/adr/ADR-052-rust-backend-and-domain-aligned-frontend.md` and `docs/adr/ADR-059-dioxus-foundation.md`. Implementation status is explicit and foundation code is not a migrated business backend or production acceptance. Do not use Next.js agent rules or `node_modules/next` guidance for new work on this branch.

## Foundation branch coordination

Use English for all documentation, plans, task descriptions, issue and pull request text, commit messages, code, tests, diagnostics and generated reports. Preserve localized product strings, Unicode fixtures, legal identifiers and immutable evidence. Keep translations in localization resources. Review generated output after editing its source.

On `codex/erpx-dioxus-foundation`, follow `docs/production-plan.md#foundation` and GitHub Project #1. The previous migration coordinator and its branch-only push instructions apply only on the migration branch. Do not change its ledger, claim its tasks or overwrite its evidence. Owner-approved Master Goal v4.1 supersedes the previous Muse sole-lead rule on this branch: Codex is exclusively the lead orchestrator and Muse Ember 1.1 workers perform all engineering and operational execution. Codex alone inspects Project #1 and milestones, prioritizes eligible work, dispatches and reallocates workers, allocates exclusive file and resource ownership, routes returned work to independent reviewers, authorizes serialized integration and Git operations, confirms acceptance against reported evidence, and reports progress. Codex must never personally implement source code, fix bugs, refactor, implement or run tests, compile, edit documentation, migrate databases, implement UI or verify in a browser, commit, push, resolve Git conflicts, investigate engineering assigned to workers, or directly modify delivery artifacts; every executable task, including coordination-document updates, integration, verification, Git operations, authorized GitHub writes and final CI, is dispatched to a Muse Ember 1.1 worker. All workers are direct local `muse exec --model muse-ember-1.1` processes: target 64 active workers excluding Codex, maximum 64, fully adaptive allocation with no fixed percentages, preferred lower ranges or batch boundaries, and immediate event-driven refill on every completion. Operate below 64 only when no meaningful independent assignment exists, prerequisites are unavailable, ownership prevents safe concurrent work with no alternative remaining, the runtime or provider refuses workers, measured resource pressure makes concurrency unsafe, or the owner pauses; first exhaust review, mapping, test preparation, caller analysis, verification, integration and blocker investigation, and never create artificial tasks. Do not launch nested workers, additional supervisors, competing leads or new worktrees; workers never spawn further workers. One worker may receive an exclusive serialized write grant (named shared paths, single writer) when Codex serializes it. Start with the [combined goal and WIP](GOAL.md#resume-the-local-wip) and check for newer evidence in the [handoff](docs/status/foundation/delivery/muse-handoff.md). This v4.1 owner takeover supersedes the Muse sole-lead, native-subagent and lead-only-Git rules on this branch; older coordinator instructions are historical, and the migration-branch history below is preserved for that branch only. Maintain three private queues (Ready, Active, Integration) with at least 32 ready assignments whenever enough work exists, scheduled in this priority: returned work eligible for immediate Done; integration and review blocking completed implementations; shared dependencies unlocking multiple cards; existing Verification cards; Next.js replacement and retirement; remaining Foundation implementation; ARCH dependencies supporting Foundation; independent GRAPH and BUILD work; final readiness and remaining milestone acceptance. Target 0–20 dirty paths (`git status --porcelain -uall`): at 21–40 increase review, integration and commit throughput, at 41–60 redirect workers toward existing changes, at 61–99 freeze new feature writers and prioritize integration, and at 100 or more run emergency cleanup on existing WIP; always restrict new writers before reducing total concurrency, while read-only investigation, review, verification and test preparation continue. Follow the [adaptive policy](GOAL.md#adaptive-parallelism), preserve contributor settings and verify live project claims. Live denominators stay independent — Foundation 81/141 Done (60 remaining), ARCH 2/34 (32), GRAPH 10/24 (14), BUILD 2/21 (19), combined 95/220 (125) at v4.1 approval — excluding the 29 roadmap summaries; refresh live status before starting and throughout. Approved direction: one independent service and database per product, a mandatory local-default workflow (develop and verify locally first), cross-product actions with no remote waits inside transactions, and total Dioxus cutover (no retained Next.js business runtime at exit). Workers return short receipts naming changed paths, checks run, tested SHA, risks and blockers; actual integrated code, not advice or patches alone, is the deliverable. Defer broad tests, TypeScript parity, E2E, comprehensive database sweeps and CI until late P08 unless cutover safety, security or data integrity requires them earlier. Reviewed changes are committed and pushed by dispatched Muse workers through a serialized Git queue that Codex authorizes: implementation worker, independent reviewer, Codex authorization, one worker holding the Git lock committing only approved paths with `[skip ci]` during implementation, pushing `codex/erpx-dioxus-foundation`, and verifying the remote SHA, after which a Muse GitHub worker updates the board and Codex confirms the recorded result; only one worker mutates Git at a time, with no force-push, broad staging, destructive resets or unreviewed shared changes. Defer local and hosted CI until the [final CI gate](GOAL.md#parallel-work-and-final-ci-policy), then push a fresh candidate without the skip marker. Outcome-based lanes may touch shared files and folders when the outcome requires it; Codex serializes grants per file (one writer at a time per file, one owner per mutable resource) while dispatched Muse workers edit, shared semantics are refactored in place rather than duplicated, every affected caller is tested on conflict, and domain ownership stays with the owning bounded context. The numbered pick, dispatch, integration and verify lists in this file and GOAL.md are evidence checkpoints for sequencing and proof; they add no accepted scope beyond the board card and its acceptance criteria. Keep one writer per file at a time and one writer per exclusive resource. Never commit credentials or raw agent logs.

## GitHub Community project management (P00-COMMUNITY, permanent)

Use [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1) as the sole live source for task status, ownership, priorities and progress. This supersedes older queue and handoff instructions. The 141 Foundation task cards use Stable Task ID and are the only cards in the Foundation denominator on [ERPX Community Roadmap (Project #1)](https://github.com/orgs/erpx-os/projects/1). Maintain each denominator independently and do not merge the counts: 141 Foundation task cards, the separate 34 ARCH issues under GitHub milestone #12, 24 GRAPH and 21 BUILD (combined 220 at v4.1 approval). The 29 linked issues are roadmap summaries. Do not count summaries as tasks. The repository stores implementation, contracts and evidence. Treat queue.json, community.csv, mapping snapshots and generated progress as historical only. Never sync their state back to GitHub.

1. Read the live board with `python3 scripts/community/board.py` and inspect an exact ID with `python3 scripts/community/board.py P04-READY`. If unavailable, retry before assigning or closing work. Preserve existing edits.
2. Codex reserves each scope privately and dispatches before work starts. Keep private resource locks and temporary worker IDs out of public fields. Workers report evidence to Codex. Only an authorized Muse GitHub worker changes project fields, through the serialized queue after remote-SHA verification; Codex confirms the recorded result.
3. Update the card directly on GitHub or use `python3 scripts/community/board.py TASK_ID --expect "In Progress" --set-status "In Review"`. Re-read after each write. Keep implementation, verification and release readiness separate. A waiver does not count as acceptance.
4. Preserve other contributors' changes. Publish only sanitized evidence links. Never publish secrets, private hosts, customer data, logs or transcripts. Never delete issues or milestones automatically.

Views that GitHub only supports in the web UI (the fifteen named roadmap, board, and readiness views) are configured by a maintainer following `docs/community/views.md`; never fabricate that they exist. Progress is reported in five separate dimensions (implementation, verification, release readiness, migration, Next.js retirement) from reviewed deliverables only, never from agent percentages, commit counts, or elapsed time.

## Foundation execution environment

On this Mac, keep only PostgreSQL, MinIO, Nginx and Cloudflare Tunnel (cloudflared) in Docker. The tunnel shares the Nginx network namespace. Preserve both containers and their routing. Run all other ERPX workloads, including the 3100 gateway, API, jobs, development tools, agents, builds and tests, directly on macOS. Reuse existing services and preserve data and WIP. Follow the [four-service policy](GOAL.md#four-service-policy) and [migration safeguards](docs/status/foundation/contracts/operations.md#erpx-development-infrastructure-migration).

## Development with AI agents

- Target 64 active direct local `muse exec --model muse-ember-1.1` workers across all roles, excluding Codex, with a hard maximum of 64 and fully adaptive, continuously redistributed allocation (every workstream dynamic; Foundation and Next.js retirement first, remaining capacity to ARCH, GRAPH and BUILD). Refill immediately on completion: receive evidence, release eligible resources, route returned work, dispatch the highest-priority available assignment. Operate below 64 only under the v4.1 conditions above. Control dirty paths (target 0–20) by restricting new writers before reducing concurrency. If no card closes for 30 minutes, dispatch bottleneck diagnosis and redirect toward achievable closures; after 60 minutes prioritize the three closest achievable cards while keeping independent workers elsewhere, without automatically reducing worker count solely because Done is unchanged. Prioritize returned work eligible for Done, then blocking review and integration. Never launch nested agents, additional supervisors, competing leads or new worktrees; workers must not spawn further workers. Limit grants by outcome, real dependencies, available resources and review capacity. Outcome-based lanes may touch shared files and folders; Codex serializes grants per file and may name one Muse worker to hold an exclusive shared-code integration grant for those paths while serialized. Refactor shared semantics in place rather than duplicating them, test every affected caller on conflict, and keep domain ownership with the owning bounded context. Refill immediately whenever an eligible assignment exists. Only Codex dispatches, authorizes, reallocates and confirms acceptance; dispatched Muse workers perform all execution, including serialized Git commits and pushes, conflict resolution, shared-contract maintenance and authorized GitHub, Project #1, milestone and resource-lock updates.
- Apply Domain-Driven Design and Hexagonal Architecture using Ports and Adapters. Keep each business rule with its bounded context and point dependencies inward.
- Separate commands and queries with CQRS. Queries must not change business state. Use the simplest storage and deployment model that satisfies the use case.
- Migrate user tasks from Next.js to Dioxus. Preserve business outcomes, data, permissions and supported links. Redesign screens and flows for usability across platforms.
- Use one Dioxus business UI for standalone and Shell. Keep platform-specific behavior behind adapters.
- Reuse before you write, in this order: owning public exports and shared platform crates, then other in-repo owners, then maintained upstream libraries/frameworks (including outside this repo), then new code only for a proven gap. Search existing Rust and TypeScript code and the Cargo workspace before adding anything; consolidate duplicates in the same task. Before adopting upstream, record license, maintenance activity, security advisories, platform support (Web/WASM, Blitz, native macOS/Linux) and measured footprint (binary/download/build impact) in the grant or report. Never vendor, fork or copy upstream code without Codex authorization; wrap it behind a shared adapter instead.
- Keep business rules with their owner. Default to one shared workspace version pin and one shared adapter in `platform/` (for example `platform/client`) for identical semantics; product-local copies and per-crate version drift are defects. Codex alone authorizes promotion of shared contracts, versions and adapters, performed by a dispatched Muse worker. Preserve API compatibility, permissions and data behavior.
- Keep optional contributor images small and shared. Do not start a Dev Container or a per-worker container on this Mac.
- Prioritize implementation and verified closure during feature work when dependencies permit, with allocation redistributed continuously by closure opportunity. Adapt for recovery, integration and release gates under GOAL.md. Run only focused compilation and focused tests for changed crates, plus every affected caller when a shared change conflicts; defer broad test suites, E2E, TypeScript parity, comprehensive database checks and CI to the final P08 gate unless cutover safety, security or data integrity requires earlier proof. Record deferred verification explicitly; never mark unverified scope passed. Security and data-integrity gates are never deferred.
- Write code only in source and test files. Add no comments, including line, block, TODO, FIXME and Rust documentation comments. Do not leave commented-out code.
- Express intent through names, types, small functions and executable tests. Keep rationale, examples and API guides in docs/ and ADRs. Update affected documentation in the same change.
- Preserve required legal notices and existing evidence. Do not modify generated files by hand or disable checks to bypass these rules.
- Verify affected callers before removing obsolete code. Return a concise result with changed paths, checks, blockers and evidence references.

## Rust migration task coordination

`codex/rust-backend-migration` only; Foundation branch follows L9/L28 above. For Rust migration work, every AI/model starts at `docs/production-plan.md#rust-migration-current` and reads `executionPlan` in `docs/status/rust-delivery-bundles.json`. The 2026-11-10 migration-first instructions supersede older model-specific assignments and browser-first queues. The lead goal must name that plan, its stable task ID and its goal ID; a chat-local checklist is not the shared work queue.

Run `bun scripts/testing/rust-migration-work.ts status --json` and `validate` before choosing work. One lead (`muse-lead`, muse-ember-1.1) owns coordination, shared contracts, review, integration, final checks, the tracked ledger and Git in this checkout; it claims every task for `muse-lead` before editing. The lead may run up to sixty-four active direct `muse-subagent` children (muse-ember-1.1) when their file and resource scopes never overlap, for owner-local implementation, consumer cutover and targeted checks; the lead claims each worker's exact scope first, and a worker must not edit the ledger, plan, this file, shared composition/gateway/catalogue, root Cargo manifests/lockfile, or run Git commit/push. Workers must not spawn nested subagents. Do not run parallel leads except an operator-authorized takeover (below), add worktrees, or exceed sixty-four workers. The operator raised this cap from forty to sixty-four on 2026-12-14 (the root execution pool capacity); keep the fleet filled to the cap and refill a replacement in the same round a lane finishes. The 2026-12-09 lead-plus-three-bounded-workers policy (`g5-lead`/`g5-qwen-worker`), the 2026-12-06 single-lead `omlx/Qwen4-35B-A3B-oQ4e-mtp` policy, the earlier single-worker `sushi/...-3bpw` rule and the earlier multi-worker roster are dated history; do not restore them. Edit only the claimed paths and resources, preserve recorded external WIP and other writers' work, and treat an expired lease as a warning that needs reviewed recovery, never automatic reassignment. Operator-authorized takeover: when the operator explicitly directs another session to lead this checkout, that session may run reviewed recovery (`recover` with `--wip-reviewed` and `--previous-run-stopped`, the reason recording the operator direction and WIP review) after inspecting branch/remote/dirty WIP and confirming no task is actively claimed; the ledger still enforces exactly one coordinator, the superseded run must stop heartbeating and claiming, and the recovery entry is the audit record. This exception lifts only the parallel-lead ban for that takeover; the sixty-four-worker cap, the worktree ban, staging and push rules are unchanged. AI agents in another clone must coordinate through this checkout's lead; a local lock is not a distributed lock. AI agents in another clone must coordinate through this checkout's lead; a local lock is not a distributed lock.

Before stopping, record source SHA, actual checks, retained TS consumers, blockers and an executable next action, then hand off or release the claim. Commit/push coherent milestones only to `origin/codex/rust-backend-migration`, verify the remote SHA and preserve unrelated changes. Migration progress is separate from existing owner/workflow certification; full acceptance stays deferred.

Run ordinary Rust build, check, and test commands against the checkout's default Cargo `target/`. Reuse it across tasks in that checkout and reserve `CARGO_TARGET_DIR` overrides for isolated builds. Keep compiled targets separate across physical checkouts, architectures, and toolchains.

## Tooling

Use Bun 1.4.3, Node.js 26.11.1, Next.js 16.4 and the Rust toolchain pinned by `rust-toolchain.toml`. New standalone releases target Node.js 26.11.1; the installed private production service remains on Node.js 24.20.0 until a reviewed release is deployed. PostgreSQL 18.6, private local files and durable PostgreSQL jobs run behind Cloudflare Tunnel (ADR-024). ADR-052 introduces the new Cargo workspace incrementally; the migration register, rather than scaffold existence, identifies completed owners. The earlier Rust/Dioxus/Tonic system remains archived on `backup/rust-2026-09-02` tag `rust-archive-2026-09-02` and baseline `cc0887d` per the recovery references in `README.md`; do not restore its obsolete runtime or schema.

```bash
bun --version  # 1.4.3
bun run dev    # Next.js on http://localhost:3100
bun run typecheck
bun run lint
bun run deploy:build
```

## Dev & Verify

```bash
bun install --frozen-lockfile; bun run dev
bun run test:dev --app=finance
bun run test:dev --watch
bun run test:ci --base=<sha> --head=<sha>
bun run build:affected
```

Use `bun run cache:report` to measure local build output. `bun run cache:prune --next=finance` previews removal of that app's `.next` directory. With the development gateway and any Next process using that app stopped, add `--apply` to remove it. Restart dev after pruning.

## Form presentation

Long forms opened from the current page must use a right drawer, not a centered modal or an expanded inline form. Use `Dialog presentation="form-drawer"`, `FormDrawer` for editors shared with standalone pages, or `FormDisclosure` for disclosure triggers. Keep dedicated full-page forms inline. Small confirmations, search, and pickers may remain dialogs. Drawers keep a fixed header, scroll their body, and use the full viewport width on small screens.

## Port safety

Ports `3000`, `3001`, and `8080` are reserved for other projects. Never start ERPX or any ERPX helper service on those ports, and never stop the processes using them.

- Next.js development: `3100` → registered Holding hosts, for example `https://acme.jesadakorn.com`
- Staging standalone: `3103` → `https://erpx.jesadakorn.com`
- Private production standalone: `3101` (loopback only)
- Shared PostgreSQL 18.6: `5432` (dev `erpx_dev_*`, private production `erpx_*`, staging `erpx_stage_*` databases)
- Retired ERPX PostgreSQL ports: `5433` and `5435` (disabled; source data directories retained for rollback)

Check that the intended port is available before starting a service. Reuse an existing ERPX process when it is already running. If `3100` is occupied by an unrelated process, report the blocker; do not terminate it, take production port `3101`, or silently change the public origin.

## Required end-of-work environment availability

Use exact registered Holding hosts (`acme.jesadakorn.com`, `northstar.jesadakorn.com`, `erpx-internal.jesadakorn.com`) and central `account-dev-erpx.jesadakorn.com` for development work and normal SSO. Former app hosts, including Apps, return generic404 without business aliases. The Holding owns the host; app, branch and department use paths. See `ops/macos/holding-development.md`. The user-authorized development Console cutover is active: `https://console-dev-erpx.jesadakorn.com/` and local gateway Console pages/APIs return a generic404 without Console branding or a migration page; exact health/ready reads remain200 through Account. The shared gateway remains at `http://127.0.0.1:3100`. Keep the installed production web/jobs service on `3101` private and the shared PostgreSQL service on `5432` available. Do not restart the retired `5433`/`5435` clusters during normal work.

Do not touch staging unless the user explicitly instructs you to do so. This includes staging browser visits, health checks, deployments, builds in staging directories, migrations, configuration or route changes, and starting, stopping, or restarting staging services. Staging uses port `3103`, `https://erpx.jesadakorn.com`, `https://console-erpx.jesadakorn.com`, and `erpx_stage_*` databases. Routine development work and end-of-work verification do not authorize staging access.

- Before starting dev, inspect its port and process working directory. Reuse a healthy ERPX process; never start duplicate servers. Apply the same checks to staging only when the user explicitly requests staging work.
- After completing work and verification, leave `bun run dev` running on `3100` in a detached background process that survives the command/task ending. Use pinned Node 26.11.1 and Bun 1.4.3. Keep logs and PID information under ignored `.scratch/dev/`; never print secrets from logs.
- If a build, configuration change, or verification requires stopping dev, restart it before finishing. Do not run a build against the same Next output directory while dev is using it; use the isolated release build or stop and restore dev.
- Start and verify the authorized environment locally before changing its Cloudflare routes. Preserve other Tunnel routes and services; staging route changes require an explicit user instruction.
- Before the final response, verify HTTP 200 from `http://127.0.0.1:3100/api/health`, `https://console-dev-erpx.jesadakorn.com/api/health`, and the private production service at `http://127.0.0.1:3101/api/health`. Also inspect the affected Holding app page and the retired Console404 response through their public development URLs. Check staging health and pages only when the user explicitly requests staging work.
- For UI work, inspect the actual browser page and confirm the requested appearance/behavior. Health checks alone do not establish completion. Use the user's existing authenticated session when available; never bypass authentication. Report explicitly if login prevents verification.
- Recheck the listener and HTTP response after the startup command has returned, so an initial startup message is not mistaken for a persistent server.
- On 502, 404, or other failures, inspect relevant logs and fix the issue before claiming success. If blocked, state exactly what remains unverified or broken. Include the public URL and actual verification results in the final response.

This is an end-of-work availability requirement, not an uptime guarantee or an instruction to install an automatic boot service.

Env `.env/.env.local` ignored (see `.env.example`). Legacy `.runtime/target/.cargo` not used — see `backup`. Keep `.env/node_modules/.next/out` and Cargo build output out of Git; no secrets. Rust workspace changes follow ADR-052; archived Rust recovery is reference material, not the current schema or runtime.

Development browser login credentials are stored locally in ignored `.scratch/dev/credentials/console-dev.json` (mode `0600`). The user authorized saving and reusing this account for `https://console-dev-erpx.jesadakorn.com` without asking again. Use the normal sign-in flow; never print, commit, or copy these credentials to another environment.

## Structure

> Map: `docs/TOC.md` (single hub).

- `apps/<id>/src/app/` owns each Next app's routes/layouts/config/generated types and output. Never import another app's implementation. Apps keeps the stable `apps` app/CLI identity in `apps/launcher/`.
- Business owners live in modules/<owner>/ with ui/ and server/ workspaces. Product-specific page assembly lives in products/<product>/ui/. Shared contracts, UI, runtime, and the Rust composition root live in platform/. Keep business logic in the owning server workspace and bind typed owner ports in platform/composition/.
- `bun run dev` runs the host gateway on3100 and opens apps on demand; `bun run dev -- --app=finance` prewarms one. Only3200–3299 may be used by owned app processes. Development verification and smoke receipts are never acceptance. Full acceptance is deferred during this migration and is an intentional clean-candidate production preparation command only; never invoke it from daily CI, merge hooks or schedules.
- Browser workspace aliases always resolve into the owned case. Turbopack vendor dependencies must also resolve within that case root; clone them rather than broadening the root to another case. Webpack may share the immutable vendor installation. Retain declared app startup logs before disposable-case cleanup, with private permissions and no auth/config-file collection.
- `migrations/postgres/` active schema tracks; `ops/macos/` native deployment; remaining Wrangler/D1 fixtures serve the historical E2E adapter. Removed Workers/OpenNext tooling is recoverable through `README.md#recovery`.
- `docs/production-plan.md` is the sole active delivery plan; `TOC.md` is the entry point. `contracts/next/` owns current behavior, `CONTEXT.md` vocabulary, `adr/` decisions, and `archive/` immutable dated evidence. Superseded plans are recoverable through the verified Git references in `README.md#recovery`. The generated capability inventory is a reference, not additional pilot scope.
- `public/brand/` runtime brand assets · `fixtures/` `ops/` (runbooks `nextjs-incident/recovery.md`) · `.agents/skills/` 6

## File placement

- Write temporary logs, test output, and working files to an ignored per-task directory under `.scratch/dev/`.

- Executable tests belong in `tests/<lane>/<suite-owner>/`; use the catalogue lane and owner, not filename guesses. Helpers/setup live in `tests/support/`, registers in `tests/catalogue/`, and runner/typecheck configs in `tests/config/`.
- Test/engineering tools live in `scripts/testing/`, benchmarks in `scripts/performance/`, seeds in `scripts/seed/`, documentation tooling in `scripts/docs/`, assets tooling in `scripts/assets/`, and runtime operations in `scripts/local/`.
- Fixture data and factories live in fixtures/<owner>/. Reusable UI primitives live in platform/ui/. Shells live in platform/workplace/ and platform/front/.
- Server owners use domain, application, adapters, and public source directories. Consumers use named public exports. The TypeScript jobs runtime lives in platform/runtime/server/src/adapters/runtime/jobs.ts until its Rust replacement passes migration gates.
- Keep dated evidence and checksum-protected files unchanged. Update active registers and regenerate derived inventories after moving files.
- Run `bun run structure:check` alongside catalogue, architecture, documentation and normal verification checks.

## Recovery

The former `backup/rust-2026-09-02` branch and `rust-archive-2026-09-02` tag were removed during the 2026-11-04 cleanup. The recovery baseline is recorded as commit `cc0887d`; see the README recovery boundary.

<!-- skills:start -->
## barlevalon workflow skills

Workflow skills are installed in `.agents/skills`.
When asked for a named workflow, read that skill's `SKILL.md` before acting.
If the skill links helper files, read those too.

Installed skills:
- `domain-modeling`: `.agents/skills/domain-modeling/SKILL.md`
- `grilling`: `.agents/skills/grilling/SKILL.md`
- `prototype`: `.agents/skills/prototype/SKILL.md`
- `research`: `.agents/skills/research/SKILL.md`
- `wayfinder`: `.agents/skills/wayfinder/SKILL.md`
<!-- skills:end -->
