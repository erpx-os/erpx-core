# Foundation Handoff

## Superseded resume instructions — PAR-13 (Master Goal 5.0)

The former resume instructions in this file — the P00-WIP and P01-QUEUE procedures and every earlier restart, checkpoint or takeover instruction below — are superseded as active instructions. They are retained below only as dated evidence of the original migration; do not follow them to resume, restart or hand off work. The sole resume procedure is [Resume the local WIP](../../../../GOAL.md#resume-the-local-wip) in Master Goal 5.0, and the [latest handoff](muse-handoff.md) is the evidence log that procedure links to: a newer verified entry there may supersede older evidence, never that procedure. This PAR-13 supersession changes resume authority only. The dated evidence below is preserved unchanged, and the live deferred (DEF) register in the [latest handoff](muse-handoff.md) is preserved intact and remains live; no DEF entry is closed, waived or replaced by this note.

For the current Foundation branch follow [Resume the local WIP](../../../../GOAL.md#resume-the-local-wip) in the [combined goal and WIP](../../../../GOAL.md) and the [latest handoff](muse-handoff.md). Use the [Community Roadmap](https://github.com/orgs/erpx-os/projects/1) as the sole live tracker. The P00 and P01 procedures below describe the original migration. Do not replay their container, local claim or board synchronization instructions.

## P00-WIP

The Git base is the full commit in [queue.json](../queue.json) after merging PR 1. Review history only, using `bun scripts/testing/rust-migration-work.ts status --json` and `bun scripts/testing/rust-migration-work.ts validate`. New work uses only the Foundation queue on this base. Registry revision 52054: the previous coordinator, muse-lead generation 367, holds no work. The reservation external-wip-2026-11-10 has been released. An expired lease does not reassign work. Do not seize the queue or overwrite existing evidence.

| Scope | Owner and what to preserve |
| --- | --- |
| Git, root Cargo, lockfile, CI, shared contracts, and registry | The Muse Ember 1.1 lead reviews results and merges work one set at a time. When a contract changes, check N and N−1 consumers |
| application, domain, and adapter | The owner in [the crate table](crates.csv); separate write rights per file and test database |
| Talent and Files | Do not remove the authorization check and lease while reading attachments until every caller has migrated, with test results |
| Identity Access and POS | Do not expand user scope when changing a read plan; check company, branch, and assignee |
| Existing work with exceptions | The [migration register](migration.csv) lists 156 blocked tasks and 153 blocked packets. Do not add these two numbers. Two retirement tasks and integration.final are also pending internal review by 2026-12-23, excluding production acceptance |
| Live systems | Preserve dev 3100, private production 3101, and PostgreSQL 5432. Do not modify staging or run full acceptance |

## P01-QUEUE

**Historical procedure only.** Current grants use the [native Mac policy](../../../../GOAL.md#four-service-policy) and [GitHub ownership rules](../../../../GOAL.md#execution-loop).

Include the verified Foundation Compose context, key, service and focused command in each grant. See [Dev Container first](../../../../GOAL.md#dev-container-first). Git decides status. The Muse Ember 1.1 lead reads the latest HEAD and checks the diff before claiming. Specify worker and resources as folder-path names or resource names, identical on every machine. Use canonical lowercase names such as `modules/pos` and `db/pos-fixture`; never use aliases. Use validated local claim commits in this single checkout. Do not coordinate parallel clones. Push reviewed milestones with `[skip ci]` and defer CI to the [final CI gate](../../../../GOAL.md#parallel-work-and-final-ci-policy).

1. Change planned to in_progress with worker and resources. Instruct Muse Ember 1.1 with the task ID, SHA, write scope, and checklist.
2. Return the task ID, SHA, files changed, actual check results, remaining callers, limitations, and the next command. Keep temporary logs only in .scratch/dev.
3. Stop the writer before submitting for review or blocked. Record evidence as paths relative to Foundation. Wait for the Muse Ember 1.1 lead to review the results and change to done only when the criteria are met. Waived work must name the approver and limitations. The implementer must not accept their own work.
4. Run `python3 scripts/docs/foundation-progress.py --write`, then run it again without --write. The in-memory rehearsal rejects duplicate IDs and a claim on modules/pos/server overlapping modules/pos, then accepts the handoff after A stops writing and gives the evidence to B.
5. Commit JSON, generated Markdown and CSV together. The lead pushes each reviewed milestone and verifies the remote SHA. Omit the skip marker on the final candidate. Send to GitHub Projects only the columns in [community.csv](../community.csv), using Phase as the key to update the existing row. Check the totals in every column after sync. If the board is broken, recreate it from Git. Never revert Git status to match the board. Never send machine names, user names, paths, customers, permission data, or Enterprise details.

Example handoff from P01-OWN to P02-APP: use `python3 scripts/docs/foundation-crates.py --check` to verify the scope of 42 crates and to test the simulated case of pulling SQLx/Axum through a dependency. There is currently no Rust UI to certify. Read [manifest](../contracts/app.md) before placing a loader in P03.

## Reading Migration Evidence After Foundation

Use task as the search key in `executionPlan.tasks` of [the previous registry](../../rust-delivery-bundles.json). Read handoff, checks, retainedLegacy, and nextAction in full. Short text may be cut mid-sentence. This list preserves status at the original base so it can be verified retrospectively.

- `impl.r15w22.staff` has been handed to Work Projection. Check commit `44f5bdfa0a` and the native_r3_staff files in adapters and domain before closing the duplicate item.
- `mount.platform.page_layouts_account` has replacement work in PDA at `aa8efb812b`. The origin configuration and the real request must be confirmed again.
- `zverify.recovery-noop-sql-20261116` has a status different from the source task. Check the work receipt before changing its status. Do not use a commit number shared with the staff task as the sole evidence.
- `retire.talent.standing-delegation-residue` at `819dec3657` removes the unused reader and adds a Rust lease with 19 mock-port test cases. It must be bound to the single Files transaction. Recheck permissions, users, data image, and rejection evidence; check rollback, and do not release bytes before commit. The previous user implementation is at `modules/files/server/src/adapters/attachments/service.ts`.
- `retire.technology.next-read-family-20` now uses the full Rust revocation predicate in the remaining record source scope builder. Keep the prior head available for N-1. The [verification record](verification.md) distinguishes the probe from the wider consumer inventory.
- `integration.final` is still open. The items above must be checked together with exceptions separated by owner. Do not treat a merge or a passing Cargo run as closure evidence.
