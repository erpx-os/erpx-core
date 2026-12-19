# ERPX Community milestone and issue conversion plan

> Historical snapshot. Read and update tasks only on the [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1). Use the Stable Task ID field to find individual tasks. Local publication is disabled.

This plan converts the Foundation task register into a small set of GitHub milestones and grouped parent issues for the public ERPX Community project. It is a plan and a mapping only: it creates no GitHub resource, publishes nothing, and changes no Foundation task state.

The machine-readable companion is [`mapping.json`](mapping.json). Both files were prepared at source revision `bd1531d32e1f3cff72aa9a017608d9d76d6a97ed` on branch `codex/erpx-dioxus-foundation`. Task titles, statuses and evidence paths in the mapping are a snapshot of [`../status/foundation/queue.json`](../status/foundation/queue.json) at that revision. The queue file itself did not change between that revision and the integration of this plan, and it remains the only source of truth. Re-read it before relying on any status quoted here.

## How a maintainer applies this plan

Apply the conversion only when the maintainer has write access to the `erpx-os/community` repository and has confirmed the ERPX Community project identity under `erpx-os`. Do not create a replacement project under a personal account.

1. Confirm the checkout is on the Foundation branch and re-read [`../status/foundation/queue.json`](../status/foundation/queue.json). If task states changed after the snapshot in this plan, regenerate [`mapping.json`](mapping.json) first (see [Regeneration and checks](#regeneration-and-checks)).
2. Validate the mapping offline: `python3 scripts/community/sync.py validate`.
3. Preview the full conversion offline: `python3 scripts/community/sync.py plan --offline`. Expect 11 milestones and 29 parent issues, all actions `CREATE`, because the offline plan assumes nothing exists remotely.
4. Run a dry run: `python3 scripts/community/sync.py sync --dry-run --offline`. This prints the same plan and changes nothing.
5. Apply for real only in a separate, deliberate step: `python3 scripts/community/sync.py sync`. The tool creates missing labels, then milestones, then issues, and links issues to the project when its number is set in the mapping. It never closes or deletes an issue or milestone, and it never rewrites text outside its managed body markers.
6. Afterwards, run `python3 scripts/community/sync.py reconcile` to confirm there is no drift between the mapping and GitHub.

The mapping currently sets the project number to `null`. The sync tool then resolves the project by owner and title when possible and otherwise skips project linking without failing. Set the number explicitly once the project exists and has been confirmed.

## Authority and synchronization rules

- [`../status/foundation/queue.json`](../status/foundation/queue.json) is authoritative for Foundation task IDs, titles and states. [`../status/foundation/progress.md`](../status/foundation/progress.md) and [`../status/foundation/community.csv`](../status/foundation/community.csv) are generated views of it, not separate authorities.
- Every stable Foundation task ID appears exactly once in exactly one parent issue checklist in [`mapping.json`](mapping.json). No task gets its own GitHub issue. The snapshot covers 141 tasks: 6 in M00, 40 shared tasks in P00 to P04 and P06 to P08, 90 product tasks in 18 P05 families, and 5 P05-EXIT-NEXT tasks.
- Checkbox state in a parent body mirrors the queue snapshot only: checked means `done` at the snapshot revision. `review` means awaiting lead review and is never shown as done. `waived` stays visible and is never counted as done. `blocked`, `in_progress` and `planned` stay unchecked with their state named in the item text.
- The sync tool matches each remote issue by the `erpx:task-id` marker it writes into the issue body, and matches milestones by exact title. Keep parent `task_id` values and milestone titles stable. Renaming either creates a new remote object instead of updating the old one.
- Regenerate the mapping from the queue whenever queue states change materially, then re-run validation and an offline plan before any sync. Never edit generated bodies by hand on GitHub; change the mapping and sync again so the managed section stays consistent.
- Milestone due dates stay unset (`due_on: null`). The authoritative plans sequence phases by dependency, not by calendar date, so this conversion invents no dates.

Snapshot counts at the preparation revision, from the queue: 43 done, 83 review, 7 in progress, 6 planned, 1 waived and 1 blocked. Per phase: M00 5 of 6 done plus 1 waived; P00 4 of 4; P01 6 of 6; P02 8 of 8; P03 1 of 5; P04 1 of 4; P05 18 of 95; P06 0 of 5; P07 0 of 4; P08 0 of 4.

## Milestones at a glance

| Milestone ID | Title | Foundation tasks | Parent issues | Goal weight |
| --- | --- | --- | --- | --- |
| M00 | Foundation baseline merge | 6 | 1 | 5% |
| P00 | Discovery baseline | 4 | 1 | 2% |
| P01 | Project structure and boundaries | 6 | 1 | 3% |
| P02 | Contracts | 8 | 1 | 5% |
| P03 | Runtime transition | 5 | 1 | 15% |
| P04 | Shared base ready | 4 | 1 | 10% |
| P05 | Product families and Next.js exit | 95 | 19 | 35% products, 5% exit track |
| P06 | Cross-server operation | 5 | 1 | 10% |
| P07 | Extensions and AI | 4 | 1 | 5% |
| P08 | Release readiness | 4 | 1 | 5% |
| P00-COMMUNITY | Community publication preparation | 0 queue tasks | 1 | Not weighted in the Foundation goal |

Weights and the phase order come from [`../../GOAL.md`](../../GOAL.md). P05 counts 95 queue tasks under one milestone: 90 product tasks (18 families × 5) plus the 5 P05-EXIT-NEXT tasks, which keep their own parent issue because the goal weights the exit track separately from the products.

## M00 - Foundation baseline merge

**Purpose.** Integrate the current tree onto `codex/erpx-dioxus-foundation` from the pinned migration source, with an auditable record of source SHAs, conflict ownership and remote verification. This milestone is a development baseline, not production acceptance.

**Outcomes.**

- A recorded merge result whose remote tree matches the verified candidate tree.
- A traceable path from the merged result back to the Rust migration evidence.
- Any verification exception kept visible instead of silently passed.

**Scope.** Six tasks: `M00-HANDOFF`, `M00-REFS`, `M00-CANDIDATE`, `M00-CHECK`, `M00-MERGE`, `M00-VERIFY`. The recorded source, candidate and merge revisions and the check results are in the M00 and P00-BASE table in [`../status/foundation/README.md`](../status/foundation/README.md).

**Deliverables.**

- Handoff inspection, agreed source and target SHAs, and permission and merge-rule checks (`M00-HANDOFF`, `M00-REFS`).
- Simulated merge from the pinned SHA with per-owner conflict assignment (`M00-CANDIDATE`).
- Merged-code and existing-consumer verification with rollback preparation (`M00-CHECK`, waived at the snapshot; the waiver and its follow-up remain tracked in the Foundation README evidence).
- Reviewed merge within stated permissions (`M00-MERGE`) and remote-result comparison that records the verified SHA for P00-BASE (`M00-VERIFY`).

**Dependencies.** Entry point for the Foundation track. Its verified SHA feeds P00-BASE in the P00 milestone. No earlier milestone is required.

**Exit criteria.** `M00-VERIFY` records the remote SHA and evidence, and P00-BASE can trace that SHA back to the migration evidence. The waived `M00-CHECK` item stays visible as a waiver; closing the milestone in GitHub must not present it as a passed check.

**Verification.** Compare local and remote revisions against the Foundation README evidence table. Re-run the recorded candidate checks (ledger validation, repository structure and locked Cargo workspace check) when the underlying tree changes. If integration causes a regression, stop dependent work and follow the rollback review in the same README section; never reset shared branches implicitly.

## P00 - Discovery baseline

**Purpose.** Establish what exists after the merge: every page, API route and background job surveyed from the post-merge base, pending work and shared contracts identified, and a rollback base defined before restructuring begins.

**Outcomes.**

- A reproducible inventory of legacy entry points mapped to user goals and service owners.
- A clear list of in-flight work and contracts that must not change unilaterally.
- A defined rollback base and preservation scope.

**Scope.** Four tasks: `P00-BASE`, `P00-MAP`, `P00-WIP`, `P00-RECOVERY`. The survey registers hold 1,513 route entries and 168 background-job candidates requiring review ([`../status/foundation/trace/README.md`](../status/foundation/trace/README.md), [`../status/foundation/inventory/owners.csv`](../status/foundation/inventory/owners.csv)).

**Deliverables.**

- Recorded base SHA traced to migration evidence (`P00-BASE`, evidence in [`../status/foundation/README.md`](../status/foundation/README.md)).
- Feature survey mapping each entry point to its user goal and owning service (`P00-MAP`, evidence in [`../status/foundation/trace/README.md`](../status/foundation/trace/README.md)).
- Pending-work, occupied-resource and protected-contract record (`P00-WIP`, evidence in [`../status/foundation/delivery/handoff.md`](../status/foundation/delivery/handoff.md)).
- Rollback base and preservation scope (`P00-RECOVERY`, evidence in [`../status/foundation/delivery/recovery.md`](../status/foundation/delivery/recovery.md)).

**Dependencies.** Requires the verified SHA from M00. Its inventory and owner map feed P01 structure choices and every later product scope.

**Exit criteria.** The base SHA is recorded, the survey registers regenerate cleanly from source, and recovery scope is written down. A route in the inventory is a discovery hint only; it certifies nothing by itself.

**Verification.** Regenerate and compare: `python3 scripts/docs/foundation-trace.py --check` for the case map, and the inventory reproduction in [`../status/foundation/README.md`](../status/foundation/README.md#reproduce-the-baseline) with an empty diff against the committed inventory.

## P01 - Project structure and boundaries

**Purpose.** Decide the shape of the new base before contracts are written: one Cargo workspace organized by domain-driven boundaries, one business vocabulary, one branch integration rule, and an explicit Community and Enterprise scope split.

**Outcomes.**

- A single workspace layout for apps, products, modules and platform with named data writers, ports and adapters per context.
- Shared vocabulary, ownership boundaries and decision records that later milestones can cite instead of re-deciding.
- A public Community scope statement that keeps Enterprise capabilities separate.

**Scope.** Six tasks: `P01-INDEX`, `P01-OWN`, `P01-WORDS`, `P01-BRANCH`, `P01-OPEN`, `P01-QUEUE`.

**Deliverables.**

- Reader path through the README, contributor guide and documentation hub (`P01-INDEX`).
- Workspace and crate migration design with a consolidation plan (`P01-OWN`, evidence in [`../status/foundation/delivery/boundaries.md`](../status/foundation/delivery/boundaries.md) and [`../status/foundation/architecture.md`](../status/foundation/architecture.md)).
- Vocabulary, ownership boundaries and decision rationale records (`P01-WORDS`, evidence in [`../status/foundation/delivery/words.md`](../status/foundation/delivery/words.md)).
- Foundation base and per-app integration rule (`P01-BRANCH`, evidence in [`../status/foundation/delivery/branches.md`](../status/foundation/delivery/branches.md)).
- Community and Enterprise scope split with a per-phase public roadmap (`P01-OPEN`, evidence in [`../status/foundation/delivery/community.md`](../status/foundation/delivery/community.md)).
- JSON register in Git plus the reuse-first, no-comments and queue-sync working agreement (`P01-QUEUE`, evidence in [`../status/foundation/delivery/handoff.md`](../status/foundation/delivery/handoff.md)).

**Dependencies.** Requires the P00 inventory and base SHA. `P01-OPEN` gates the P00-COMMUNITY milestone; `P01-OWN` and `P01-QUEUE` gate all later phases.

**Exit criteria.** All six design records exist, the crate register regenerates cleanly, and the Community scope in `P01-OPEN` matches the licensing and governance limits in [`LICENSING.md`](LICENSING.md) and [`GOVERNANCE.md`](GOVERNANCE.md). Design completion certifies no product and no production rollout.

**Verification.** Run `python3 scripts/docs/foundation-crates.py --check` and `python3 scripts/docs/foundation-mounts.py --check`, then `python3 scripts/docs/foundation-progress.py` to confirm the generated views still derive from the queue.

## P02 - Contracts

**Purpose.** Write the shared contracts that every product then builds against: how an app is installed and opened, who may do what in which company, branch, role and window, how data may be shared, and how results are verified without duplicating effects.

**Outcomes.**

- Eight reviewed contract documents covering app, access, data, transactions, UI, extensions and AI, operations, and testing.
- Permission rules separated by app, module and field, with per-field sharing exceptions.
- A testing contract that ties every feature to its purpose, permissions and business outcome.

**Scope.** Eight tasks: `P02-APP`, `P02-AUTH`, `P02-DATA`, `P02-TX`, `P02-UI`, `P02-AI`, `P02-OPS`, `P02-TEST`. Evidence lives under [`../status/foundation/contracts/`](../status/foundation/contracts/).

**Deliverables.**

- App manifest, installation, Shell opening and removal contract (`P02-APP`, [`../status/foundation/contracts/app.md`](../status/foundation/contracts/app.md)).
- Person, company, branch, role and window permission matrix (`P02-AUTH`, [`../status/foundation/contracts/access.md`](../status/foundation/contracts/access.md)).
- Send, retain, stop-sharing and reuse permissions with per-field exceptions (`P02-DATA`, [`../status/foundation/contracts/data.md`](../status/foundation/contracts/data.md)).
- Transaction-result ownership, automated verification, Inbox delivery conditions and command/query separation (`P02-TX`, [`../status/foundation/contracts/transactions.md`](../status/foundation/contracts/transactions.md)).
- Horizon + Pulse screen standards for Core and every service (`P02-UI`, [`../status/foundation/contracts/ui.md`](../status/foundation/contracts/ui.md)).
- Additional-menu scope, permissions and charging boundary (`P02-AI`, [`../status/foundation/contracts/extensions.md`](../status/foundation/contracts/extensions.md)).
- Small shared Dev Container design with size and cache measurement rules (`P02-OPS`, [`../status/foundation/contracts/operations.md`](../status/foundation/contracts/operations.md)).
- Feature-to-test linkage and quality measurement contract (`P02-TEST`, [`../status/foundation/contracts/testing.md`](../status/foundation/contracts/testing.md)).

**Dependencies.** Requires P01 boundaries and vocabulary. These contracts are entry criteria for P03 runtime work, P06 cross-server behavior and P07 extensions.

**Exit criteria.** Each contract document is reviewed and consistent with the architecture record: dependencies point inward, commands and queries stay separate, and no contract requires a product to bypass its owning module.

**Verification.** Cross-check contract statements against [`../status/foundation/architecture.md`](../status/foundation/architecture.md) and run `python3 scripts/docs/foundation-progress.py`. Contract quality is proven later by runtime behavior in P03 and P04, not by the documents alone.

## P03 - Runtime transition

**Purpose.** Prove the new runtime end to end on the smallest honest example: Rust HTTP entry with single sign-on, a page that reads and writes through Rust, a product added outside the Core build set, and a contributor environment anyone can reproduce.

**Outcomes.**

- A working Rust and Dioxus base from the confirmed commit, with HTTP entry and SSO migrated.
- Measured Dev Container results that a new contributor can repeat from a clean fork.
- Quality evidence covering reuse, caller tests, contracts and documentation sync.

**Scope.** Five tasks: `P03-CUT`, `P03-DEV`, `P03-RENDER`, `P03-CAT`, `P03-QUALITY`. Evidence in [`../status/foundation/delivery/p03.md`](../status/foundation/delivery/p03.md) and [`../status/foundation/delivery/p03-quality.md`](../status/foundation/delivery/p03-quality.md); contributor steps in [`../../.devcontainer/foundation/README.md`](../../.devcontainer/foundation/README.md#contributor-quickstart).

**Deliverables.**

- Rust and Dioxus base with migrated HTTP entry and SSO (`P03-CUT`).
- Dev Container fork tests on macOS, Linux and WSL 2 with cache, image-size and download measurements (`P03-DEV`).
- Example page reading and writing through Rust (`P03-RENDER`).
- Proof that a product outside the Core build set can be added (`P03-CAT`).
- Quality gate record: shared reuse, no added source comments, caller results, contracts and Markdown sync (`P03-QUALITY`; blocked at the snapshot and kept visible as blocked).

**Dependencies.** Requires P02 contracts, above all operations and testing. `P03-DEV` also owns the scoped development-infrastructure migration tracked in [`../status/foundation/delivery/p03.md`](../status/foundation/delivery/p03.md). P04 cannot certify the shared base until the runtime proof holds.

**Exit criteria.** The example page works through the real Rust path, an outside-Core product installs without rebuilding Core, container measurements exist per variant and architecture, and the quality record has no hidden failures. A blocked quality item blocks honest closure of this milestone; it is never re-labelled as passed.

**Verification.** Inside the Foundation workspace, run the quickstart probe (bind mount, pinned toolchain and `cargo metadata`) and a focused test such as `cargo test --locked -p erpx-catalog --test trust`. Renderer claims need actual Blitz rendering with automatic Web fallback evidence, recorded per the P03 record. Broad workspace sweeps stay deferred to the final gate; focused checks cover changed crates during implementation.

## P04 - Shared base ready

**Purpose.** Certify the shared base that product teams build on: first administrator setup, branch and organization sign-in, the role-based Shell start page, and the macOS Local, Server and free LAN modes.

**Outcomes.**

- A new machine can create its first administrator and sign in by branch and organization contexts.
- Tiles and Inbox open as the role-appropriate start page with working direct links.
- Each install mode runs without pulling in other apps or Enterprise implicitly.

**Scope.** Four tasks: `P04-LOGIN`, `P04-SHELL`, `P04-LOCAL`, `P04-READY`. Evidence in [`../status/foundation/delivery/p04-login.md`](../status/foundation/delivery/p04-login.md), [`../status/foundation/delivery/p04-shell-convergence.md`](../status/foundation/delivery/p04-shell-convergence.md) and [`../status/foundation/delivery/p04-local.md`](../status/foundation/delivery/p04-local.md).

**Deliverables.**

- First machine administrator plus branch and organization account tests (`P04-LOGIN`).
- Tiles + Inbox role-based start page with direct links (`P04-SHELL`).
- macOS Local, Server and free LAN sharing mode tests (`P04-LOCAL`).
- Shared-base certification for per-app teams (`P04-READY`).

**Dependencies.** Requires P03 runtime proof and the P02 access and app contracts. Reviewed P04-READY evidence is the entry gate before product implementation fans out in P05.

**Exit criteria.** Sign-in, denial, expiry and window-context behavior hold for each role and install mode, and the readiness record states exactly what was exercised. Until `P04-READY` passes review, P05 product work stays in scope definition and preparation.

**Verification.** Exercise the real sign-in flow and Shell links in a browser or native window; health endpoints alone do not prove readiness. Record renderer, window size and offline behavior where the task touches them, following the evidence style of the P04 delivery records.

## P05 - Product families and Next.js exit

**Purpose.** Deliver every registered product family as a Dioxus successor to its legacy surface, then retire the Next.js runtime only behind proven replacements. Each family completes the same five steps in order: define scope, standalone use, open in ERPX (Shell), verify correctness, submit for release review.

**Outcomes.**

- Eighteen families with real user journeys traced to legacy intent, allowed and denied roles tested, and data round trips verified.
- The same screen set working standalone and inside the Shell, with company, branch and role independent per window.
- A complete Next.js exit map with runtimes removed only after replacements pass.

**Scope.** 95 tasks: 90 product tasks (`P05-<FAMILY>-01` to `-05` for 18 families) plus 5 exit tasks (`P05-EXIT-NEXT-MAP`, `P05-EXIT-NEXT-RUNTIME`, `P05-EXIT-NEXT-DEPS`, `P05-EXIT-NEXT-BUILD`, `P05-EXIT-NEXT-VERIFY`). Product coverage and inventory owners are listed in [Product coverage](#product-coverage-from-the-repository-inventory). The exit map is [`../status/foundation/delivery/p05-exit-next.md`](../status/foundation/delivery/p05-exit-next.md).

**Deliverables.**

- One parent issue per family (18) and one for the exit track, each with its five or fewer Foundation tasks as a checklist in [`mapping.json`](mapping.json).
- Per-family scope records under [`../status/foundation/delivery/`](../status/foundation/delivery/) (`p05-<family>.md`) tracing journeys to intent rows and current behavior contracts.
- Tested replacements for every legacy route, handler, job and runtime dependency, or a documented retirement with rationale (`P05-EXIT-NEXT-MAP`).
- Removal of the Next.js and React runtimes, legacy TypeScript business runtime dependencies, and Next.js build and deployment requirements, in that dependency order (`P05-EXIT-NEXT-RUNTIME`, `P05-EXIT-NEXT-DEPS`, `P05-EXIT-NEXT-BUILD`).
- Clean Web and macOS build and installation evidence at the final gate (`P05-EXIT-NEXT-VERIFY`).

**Dependencies.** Requires reviewed P04-READY evidence. Families run in parallel where independent; each family still finishes its own five steps in order. Exit-runtime removal depends on the mapped replacements being proven per product. P06 and P07 build on P02 contracts and the P04 base and can overlap late P05 work where their entry criteria hold; P08 depends on the product results.

**Exit criteria.** Per family: journeys traced, denied roles refused, data round trips proven, and standalone plus Shell operation verified. A scaffold or screenshot alone cannot close a product. For the exit track: no active Next.js or React runtime remains, no legacy TypeScript business dependency remains, and clean builds install. Intentional remainder, if any, is documented in the exit map instead of deleted silently.

**Verification.** Per family, run the focused owner tests and exercise allowed and denied roles through the real screens. For the exit track, re-run the map counts against the current tree and confirm retained callers before deleting each runtime piece. Broad parity sweeps and the full CI equivalent stay deferred to the late-P08 final gate unless cutover safety, security or data integrity requires earlier proof.

## P06 - Cross-server operation

**Purpose.** Prove that companies and branches can cooperate across servers without losing control of their data: pairing with per-app permissions, offline operation under changing field policies, verified transaction results, revocation that really sticks, and rehearsed permanent separation.

**Outcomes.**

- Same-company transactions work across servers; cross-company automation stays an Enterprise boundary.
- A disconnected branch keeps working under its last granted policies and reconciles safely on return.
- Revoked shared data never returns through stale queues or backup recovery.
- Removing a server or separating a branch is a tested procedure, not an improvisation.

**Scope.** Five tasks: `P06-LINK`, `P06-OFF`, `P06-RETRY`, `P06-REVOKE`, `P06-EXIT`. Evidence in [`../status/foundation/delivery/p06-link.md`](../status/foundation/delivery/p06-link.md) and [`../status/foundation/delivery/p06-retry.md`](../status/foundation/delivery/p06-retry.md), under the P02 data, access and transaction contracts.

**Deliverables.**

- Company pairing with per-app permissions, data types and fields (`P06-LINK`).
- Offline-branch simulation while per-field policies change (`P06-OFF`).
- Single-database rollback plus automated cross-server result verification (`P06-RETRY`).
- Revocation proof against stale queues and backup recovery (`P06-REVOKE`).
- Independent-server removal and branch-migration rehearsals with per-field exceptions (`P06-EXIT`).

**Dependencies.** Requires the P02 data, access and transaction contracts and the P04 shared base. Idempotent recovery behavior proven here is reused by P08 restore rehearsals.

**Exit criteria.** Pairing, offline reconciliation, rollback, revocation and both permanent-separation modes have exercised evidence, including stale-queue and restored-backup cases for revocation. Unproven combinations stay listed as remaining risk instead of being assumed.

**Verification.** Run the pairing, offline, retry and revocation scenarios against real isolated installs and record transaction IDs, outcomes and policy decisions. Replays must show no duplicate business effect; reads must show known-at status instead of pretending freshness.

## P07 - Extensions and AI

**Purpose.** Let AI create extra menus, forms and extension data without ever modifying product Core: generated from schema and synthetic data, approved by measured impact, and enforced at menu, record and field level for every provider.

**Outcomes.**

- Menus and forms can be generated and used through BYOK, local AI and ERPX AI alike.
- Editing impact is reviewable before anything takes effect, with protected Core enforced by the system.
- ERPX AI charges reconcile as auditable cost plus service fee in simulation.
- Enterprise-only capabilities stay outside Community even when they share a database.

**Scope.** Four tasks: `P07-MENU`, `P07-REVIEW`, `P07-BILL`, `P07-ENT`. Evidence in [`../status/foundation/delivery/p07-menu.md`](../status/foundation/delivery/p07-menu.md), [`../status/foundation/delivery/p07-bill.md`](../status/foundation/delivery/p07-bill.md) and [`../status/foundation/delivery/p07-ent.md`](../status/foundation/delivery/p07-ent.md), under the P02 extensions contract.

**Deliverables.**

- Menu and form generation with mock data through all three provider modes (`P07-MENU`).
- Impact review for menu, item and field permission edits (`P07-REVIEW`).
- Simulated ERPX AI billing as auditable cost plus service fee (`P07-BILL`).
- Central-command checks by app, module and field proving the Community and Enterprise split (`P07-ENT`).

**Dependencies.** Requires the P02 extensions contract and a P04-certified base. Private Enterprise implementation stays in its separate repository and must never enter this Community tree, its caches or its public evidence.

**Exit criteria.** Generation, approval and enforcement hold for each provider mode, denied edits are refused at the narrowest applicable level, and billing simulation reconciles without inventing a public price. Anything not exercised stays marked as such.

**Verification.** Generate the same menu through each provider mode against synthetic data, attempt unauthorized record and field edits, and reconcile the simulated charges line by line. Keep prompts, synthetic data and results free of customer data and credentials.

## P08 - Release readiness

**Purpose.** Turn finished development work into an honest readiness statement per product: what installs, what upgrades, what restores, what is known-broken, and what still needs a separate approval decision.

**Outcomes.**

- A readiness matrix by app, version, operating system and install mode.
- Rehearsed install, N and N−1 upgrade, restore and data-verification results.
- Release notes, install guidance, known issues and issue-reporting paths a new user can follow.
- Release approval recorded separately for each product.

**Scope.** Four tasks: `P08-MATRIX`, `P08-UPGRADE`, `P08-NOTES`, `P08-RELEASE`. Evidence in [`../status/foundation/delivery/p08-matrix.md`](../status/foundation/delivery/p08-matrix.md), [`../status/foundation/delivery/p08-upgrade.md`](../status/foundation/delivery/p08-upgrade.md) and [`../status/foundation/delivery/p08-notes.md`](../status/foundation/delivery/p08-notes.md).

**Deliverables.**

- Readiness matrix by app, version, operating system and install mode (`P08-MATRIX`).
- Install, upgrade, restore and data-verification rehearsals (`P08-UPGRADE`).
- Release notes, install guide, known issues and issue reporting (`P08-NOTES`).
- Approval decision kept separate from development completion (`P08-RELEASE`).

**Dependencies.** Requires P05 product results and the P06 recovery behavior; P07 boundaries constrain what may be marked ready in Community. Publication itself remains gated by [`open-source.md`](open-source.md) and is not authorized by this milestone.

**Exit criteria.** Every product has a matrix row backed by rehearsal evidence, deferred verification is named explicitly, and each product carries its own approval status. Readiness evidence never infers release authorization, and a skipped check stays pending rather than passed.

**Verification.** This milestone hosts the final verification gate: the full local CI equivalent on one exact candidate, fix-and-revalidate loops for failures, and a fresh candidate without any skip marker for hosted CI. Until that gate runs, earlier phases rely on focused checks only, with security and data-integrity gates never deferred.

## P00-COMMUNITY - Community publication preparation

**Purpose.** Prepare the public Community surface honestly: maintainer-led governance, clear licensing and provenance, a safe open-source checklist, and this conversion from the internal Foundation register to public milestones and parent issues.

**Outcomes.**

- Contributors can find governance, licensing, security reporting and contribution paths without private knowledge.
- Public material contains only approved Community fields; private hosts, credentials and operational logs never appear.
- A maintainer can create or update the GitHub milestones and parent issues repeatably with the sync tool.

**Scope.** Repository documents, not Foundation queue tasks: [`GOVERNANCE.md`](GOVERNANCE.md), [`LICENSING.md`](LICENSING.md), [`open-source.md`](open-source.md), [`historical-references.md`](historical-references.md), [`discovery.md`](discovery.md), [`provenance.json`](provenance.json), this plan, [`mapping.json`](mapping.json) and [`../../scripts/community/sync.py`](../../scripts/community/sync.py). The scope boundary comes from `P01-OPEN` in [`../status/foundation/delivery/community.md`](../status/foundation/delivery/community.md).

**Deliverables.**

- Discovery report inventorying products, owners, registers and a proposed public-content allowlist (COMM-01, [`discovery.md`](discovery.md)).
- Governance, licensing, open-source preparation and historical-reference documents listed above.
- This conversion plan and its validated mapping (COMM-03): 11 milestones, 29 parent issues, 141 Foundation tasks preserved as checklist references.
- A maintainer sync path (validate, offline plan, dry run, apply, reconcile) that creates nothing until a human deliberately runs the apply step.

**Dependencies.** Scope-gated by P01-OPEN. Publication remains gated by the eight public-release gates in [`open-source.md`](open-source.md#public-release-gates), including rights and provenance review and a pre-publication visibility check. This milestone blocks no code phase and authorizes no publication by itself.

**Exit criteria.** The mapping validates offline, an offline plan shows exactly the intended creates, and a reviewer confirms from an unauthenticated perspective that no private identifier, credential, customer data or operational log is present. Repository visibility, history replacement and registry publication stay separate explicit release operations.

**Verification.** Run `python3 scripts/community/sync.py validate`, `python3 scripts/community/sync.py plan --offline` and `python3 scripts/community/sync.py sync --dry-run --offline` inside the Foundation workspace. Confirm the counts in this plan still match the queue, then check the files with `bun run docs:check`.

## Grouped parent issues

One parent issue per shared phase, one per P05 product family, one for the Next.js exit track, and one for Community preparation: 29 parents for 141 Foundation tasks. Each parent body carries its tasks as a checklist with queue status and evidence path, so no stable ID is lost and no task needs its own issue.

Grouping rule: `M00-*` → parent `M00`; `P00-*`, `P01-*`, `P02-*`, `P03-*`, `P04-*`, `P06-*`, `P07-*`, `P08-*` → the matching phase parent; `P05-<FAMILY>-01..05` → parent `P05-<FAMILY>`; `P05-EXIT-NEXT-*` → parent `P05-EXIT-NEXT`. The `P00-COMMUNITY` parent lists Community documents instead of queue tasks and adds no queue coverage.

| Parent `task_id` | Milestone | Covers | Parent title |
| --- | --- | --- | --- |
| M00 | M00 | 6 tasks | M00 - Foundation baseline merge |
| P00 | P00 | 4 tasks | P00 - Discovery baseline |
| P01 | P01 | 6 tasks | P01 - Project structure and boundaries |
| P02 | P02 | 8 tasks | P02 - Contracts |
| P03 | P03 | 5 tasks | P03 - Runtime transition |
| P04 | P04 | 4 tasks | P04 - Shared base ready |
| P05-APPS | P05 | 5 tasks | P05-APPS - Apps launcher |
| P05-POS | P05 | 5 tasks | P05-POS - Point of Sale |
| P05-PMS | P05 | 5 tasks | P05-PMS - Property Management (PMS) |
| P05-FINANCE | P05 | 5 tasks | P05-FINANCE - Finance |
| P05-PEOPLE | P05 | 5 tasks | P05-PEOPLE - People |
| P05-SALES | P05 | 5 tasks | P05-SALES - Sales |
| P05-SUPPLY | P05 | 5 tasks | P05-SUPPLY - Supply |
| P05-ASSETS | P05 | 5 tasks | P05-ASSETS - Assets |
| P05-PROJECTS | P05 | 5 tasks | P05-PROJECTS - Projects |
| P05-RECRUIT | P05 | 5 tasks | P05-RECRUIT - Recruit |
| P05-LEARN | P05 | 5 tasks | P05-LEARN - Learn |
| P05-SUPPORT | P05 | 5 tasks | P05-SUPPORT - Support |
| P05-SERVICE | P05 | 5 tasks | P05-SERVICE - Service |
| P05-LEGAL | P05 | 5 tasks | P05-LEGAL - Legal |
| P05-MANUFACTURING | P05 | 5 tasks | P05-MANUFACTURING - Manufacturing |
| P05-IT | P05 | 5 tasks | P05-IT - IT administration |
| P05-CRM | P05 | 5 tasks | P05-CRM - CRM |
| P05-CUSTOMER | P05 | 5 tasks | P05-CUSTOMER - Customer |
| P05-EXIT-NEXT | P05 | 5 tasks | P05-EXIT-NEXT - Next.js exit |
| P06 | P06 | 5 tasks | P06 - Cross-server operation |
| P07 | P07 | 4 tasks | P07 - Extensions and AI |
| P08 | P08 | 4 tasks | P08 - Release readiness |
| P00-COMMUNITY | P00-COMMUNITY | Community documents | P00-COMMUNITY - Community publication preparation |

Labels stay small and predictable: `foundation` on every parent, `phase-<id>` on shared-phase parents, `product` on family parents, plus `nextjs-exit` and `community` where they apply. The sync tool creates any missing label automatically.

## Product coverage from the repository inventory

Coverage below comes from the repository inventory, not from this plan: the owner register [`../status/foundation/inventory/owners.csv`](../status/foundation/inventory/owners.csv) (40 owners with their legacy product mapping), the route register [`../status/foundation/inventory/routes.csv`](../status/foundation/inventory/routes.csv) (1,513 entries), the background candidates (168), the trace map [`../status/foundation/trace/README.md`](../status/foundation/trace/README.md), the intent maps under [`../status/foundation/intents/`](../status/foundation/intents/), and the discovery inventory in [`discovery.md`](discovery.md).

The `products/` tree holds 24 product directories. Eighteen of them have a Dioxus successor surface and exactly match the eighteen registered P05 families. The other six (`account`, `admin`, `booking`, `forms`, `legal-portal`, `portal`) have no P05 family in the queue; they remain legacy surfaces covered by the P00 survey and intent maps, and this conversion does not silently drop or invent them.

| Family | Display name | Inventory owners | Scope record |
| --- | --- | --- | --- |
| APPS | Apps launcher | collaboration, operations; launcher identity | [`p05-apps.md`](../status/foundation/delivery/p05-apps.md) |
| POS | Point of Sale | pos | [`p05-pos.md`](../status/foundation/delivery/p05-pos.md) |
| PMS | Property Management (PMS) | pms | [`p05-pms.md`](../status/foundation/delivery/p05-pms.md) |
| FINANCE | Finance | finance | [`p05-finance.md`](../status/foundation/delivery/p05-finance.md) |
| PEOPLE | People | people-payroll, benefits | [`p05-people.md`](../status/foundation/delivery/p05-people.md) |
| SALES | Sales | sales, ecommerce, marketing | [`p05-sales.md`](../status/foundation/delivery/p05-sales.md) |
| SUPPLY | Supply | inventory, procurement, quality, commerce | [`p05-supply.md`](../status/foundation/delivery/p05-supply.md) |
| ASSETS | Assets | assets, maintenance | [`p05-assets.md`](../status/foundation/delivery/p05-assets.md) |
| PROJECTS | Projects | projects | [`p05-projects.md`](../status/foundation/delivery/p05-projects.md) |
| RECRUIT | Recruit | talent | [`p05-recruit.md`](../status/foundation/delivery/p05-recruit.md) |
| LEARN | Learn | learning | [`p05-learn.md`](../status/foundation/delivery/p05-learn.md) |
| SUPPORT | Support | support | [`p05-support.md`](../status/foundation/delivery/p05-support.md) |
| SERVICE | Service | field-service | [`p05-service.md`](../status/foundation/delivery/p05-service.md) |
| LEGAL | Legal | legal | [`p05-legal.md`](../status/foundation/delivery/p05-legal.md) |
| MANUFACTURING | Manufacturing | manufacturing, planning | [`p05-manufacturing.md`](../status/foundation/delivery/p05-manufacturing.md) |
| IT | IT administration | Admin Technology surfaces | [`p05-it.md`](../status/foundation/delivery/p05-it.md) |
| CRM | CRM | crm | [`p05-crm.md`](../status/foundation/delivery/p05-crm.md) |
| CUSTOMER | Customer | customer-360, customer-authority | [`p05-customer.md`](../status/foundation/delivery/p05-customer.md) |

Customer slices inside the legacy sales mapping are tracked by the CRM and Customer families above, so the SALES parent covers the sales, ecommerce and marketing remainder. Each family scope record remains authoritative for its journeys, roles and data; this table only proves that every registered family maps to inventory owners and every Dioxus product surface maps to a family.

## Regeneration and checks

[`mapping.json`](mapping.json) was derived mechanically from [`../status/foundation/queue.json`](../status/foundation/queue.json): milestones follow the phase prefixes, parents follow the grouping rule above, and each checklist item copies the queue title, status and evidence path verbatim. Checkboxes are checked only for `done`. No checked-in generator is added by this plan; a maintainer regenerating it later needs only a short script that reads the queue and applies the same rule, followed by the same validation steps.

Run inside the Foundation Dev Container workspace at `/workspace/erpx`:

```sh
python3 scripts/community/sync.py validate
python3 scripts/community/sync.py plan --offline
python3 scripts/community/sync.py sync --dry-run --offline
bun run docs:check
```

Expected results: validation prints 11 milestones and 29 issues for `erpx-os/community`; both offline plans list 40 intended creates (11 milestones + 29 issues) and change nothing. Before any real sync, also confirm coverage independently: every queue task ID appears in exactly one parent checklist, per-milestone counts are M00 6, P00 4, P01 6, P02 8, P03 5, P04 4, P05 95, P06 5, P07 4, P08 4, and status totals still read 43 done, 83 review, 7 in progress, 6 planned, 1 waived, 1 blocked at the snapshot revision. After queue changes, update those expectations from `python3 scripts/docs/foundation-progress.py` instead of copying this paragraph.

## Public-safety checklist

Before any real sync, a reviewer confirms all of the following, following the authorization review in [`../status/foundation/delivery/community.md`](../status/foundation/delivery/community.md#authorization-review-before-publication-and-release):

- Only approved public Community fields are published, including a safe description of blocked work; internal handoff text stays out.
- No private hostnames, credentials, tokens, customer data, private links or operational logs appear in either file or in any synced body.
- Enterprise capabilities and private Enterprise identifiers stay out; the mapping references Community documents and public contracts only.
- The view is checked from an unauthenticated reader perspective, and the full internal document set is never published as the public repository.
- The generated board projection [`../status/foundation/community.csv`](../status/foundation/community.csv) remains the only board export; this plan does not replace the queue or the progress views.

Waivers, blocked items and unverified scope stay visible in checklists and milestone text. Deferred broad verification is recorded as deferred, never as passed.
