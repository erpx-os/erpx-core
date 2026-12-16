# Foundation Handoff

## P00-WIP

The Git base is the full commit in [queue.json](../queue.json) after merging PR 1. Review history only, using `bun scripts/testing/rust-migration-work.ts status --json` and `bun scripts/testing/rust-migration-work.ts validate`. New work uses only the Foundation queue on this base. Registry revision 52054: the previous coordinator, muse-lead generation 367, holds no work. The reservation external-wip-2026-11-10 has been released. Expired rights do not transfer work to anyone. Do not seize the queue or overwrite existing evidence.

| Scope | Owner and what to preserve |
| --- | --- |
| Git, root Cargo, lockfile, CI, shared contracts, and registry | Codex reviews results and merges work one set at a time. When a contract changes, check N and N−1 consumers |
| application, domain, and adapter | The owner in [the crate table](crates.csv); separate write rights per file and test database |
| Talent and Files | Do not remove the authorization check and lease while reading attachments until every caller has migrated, with test results |
| Identity Access and POS | Do not expand user scope when changing a read plan; check company, branch, and assignee |
| Existing work with exceptions | [The account](migration.csv) has 156 tasks blocked at task level and 153 blocked packets. Do not add these two numbers. Two retirement tasks and integration.final are also pending internal review by 2026-12-23, excluding production acceptance |
| Live systems | Preserve dev 3100, private production 3101, and PostgreSQL 5432. Do not modify staging or run full acceptance |

## P01-QUEUE

Git decides status. Codex reads the latest HEAD and checks the diff before claiming. Specify worker and resources as folder-path names or resource names, identical on every machine. Use canonical lowercase names such as `modules/pos` and `db/pos-fixture`; never use aliases. Hold a claim only once the claim commit has reached the central branch by fast-forward. If two machines start from the same base, the machine whose push is rejected must stop, fetch, and review the new items. No force push. A local check alone cannot lock another machine.

1. Change planned to in_progress with worker and resources. Instruct Muse with the task ID, SHA, write scope, and check list.
2. Return the task ID, SHA, files changed, actual check results, remaining callers, limitations, and the next command. Keep temporary logs only in .scratch/dev.
3. Stop the writer before submitting for review or blocked. Record evidence as paths relative to Foundation. Wait for Codex to review the results and change to done only when the criteria are met. Waived work must name the approver and limitations. The implementer must not accept their own work.
4. Run `python3 scripts/docs/foundation-progress.py --write`, then run it again without --write. The in-memory rehearsal rejects duplicate IDs and a claim on modules/pos/server overlapping modules/pos, then accepts the handoff after A stops writing and gives the evidence to B.
5. Commit JSON and Markdown together. Verify the SHA on the remote again. Send to GitHub Projects only the columns in [community.csv](../community.csv), using Phase as the key to update the existing row. Check the totals in every column after sync. If the board is broken, recreate it from Git. Never revert Git status to match the board. Never send machine names, user names, paths, customers, permission data, or Enterprise details.

Example handoff from P01-OWN to P02-APP: use `python3 scripts/docs/foundation-crates.py --check` to verify the scope of 42 crates and to test the simulated case of pulling SQLx/Axum through a dependency. There is currently no Rust UI to certify. Read [manifest](../contracts/app.md) before placing a loader in P03.

## Reading Migration Evidence After Foundation

Use task as the search key in `executionPlan.tasks` of [the previous registry](../../rust-delivery-bundles.json). Read handoff, checks, retainedLegacy, and nextAction in full. Short text may be cut mid-sentence. This list preserves status at the original base so it can be verified retrospectively.

- `impl.r15w22.staff` has been handed to Work Projection. Check commit `44f5bdfa0a` and the native_r3_staff files in adapters and domain before closing the duplicate item.
- `mount.platform.page_layouts_account` has replacement work in PDA at `aa8efb812b`. The origin configuration and the real request must be confirmed again.
- `zverify.recovery-noop-sql-20261116` has a status different from the source task. Check the work receipt before changing its status. Do not use a commit number shared with the staff task as the sole evidence.
- `retire.talent.standing-delegation-residue` at `819dec3657` removes the unused reader and adds a Rust lease with 19 mock-port test cases. It must be bound to the single Files transaction. Recheck permissions, users, data image, and rejection evidence; check rollback, and do not release bytes before commit. The previous user implementation is at `modules/files/server/src/adapters/attachments/service.ts`.
- `retire.technology.next-read-family-20` at the same commit removes an export with no caller and points to a file that no longer exists. Check `record-source-authority.ts`, which still needs iam-probe-sql. Do not remove it until the caller has migrated and the central permission change mid-request has been tested.
- `integration.final` is still open. The items above must be checked together with exceptions separated by owner. Do not treat a merge or a passing Cargo run as closure evidence.
