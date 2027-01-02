# ERPX Foundation 1.5

Use the [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1) and [architecture](architecture.md) on `codex/erpx-dioxus-foundation`. Codex coordinates the branch unless the owner hands the single lead role to Muse Ember 1.1. Muse Ember 1.1 workers receive disjoint paths, a base revision, a check and a return condition. Only the lead closes work after review. Keep the original Rust migration ledger unchanged.

## Start here

For the operator Mac, start with the [combined master goal and WIP](../../../GOAL.md) and check [newer handoff evidence](delivery/muse-handoff.md). Follow the [four-service policy](../../../GOAL.md#four-service-policy) for every worker. Other contributors can use the [shared Foundation workspace](../../../.devcontainer/foundation/README.md#contributor-quickstart).

Open [ERPX Community Roadmap](https://github.com/orgs/erpx-os/projects/1) for reviewed deliverables and the next task. See the [verification record](delivery/verification.md) for checks and remaining migration work. P00–P02 cover discovery, project structure and contract design. Track the [P03 runtime transition](delivery/p03.md) separately. A completed design does not certify a product, a production rollout or the remaining migration work.

| Phase | Read first | Inspect or reproduce |
| --- | --- | --- |
| P00 | [Source inventory](inventory/source.json) · [handoff](delivery/handoff.md) · [recovery](delivery/recovery.md) | [1,513 entries and 168 candidates](trace/README.md) · [Rust registrations](mounts/README.md) · [migration review](delivery/migration.csv) |
| P01 | [Architecture](architecture.md) · [decision](../../adr/ADR-060-feature-first-architecture.md) · [terms](delivery/words.md) · [boundaries](delivery/boundaries.md) | [Crates](delivery/crates.csv) · [branches](delivery/branches.md) · [Open Core](delivery/community.md) · [board export](community.csv) |
| P02 | [App](contracts/app.md) · [access](contracts/access.md) · [data](contracts/data.md) · [transactions](contracts/transactions.md) | [UI](contracts/ui.md) · [extensions](contracts/extensions.md) · [operations](contracts/operations.md) · [testing](contracts/testing.md) |

Run from the repository root with Python 3.11+ and the pinned Rust toolchain.

```bash
python3 scripts/docs/foundation-progress.py
python3 scripts/docs/foundation-trace.py --check
python3 scripts/docs/foundation-mounts.py --check
python3 scripts/docs/foundation-crates.py --check
cargo test --locked -p erpx-talent-server --test talent_attachment_lease
```

Resume through [Master Goal 5.1](../../../GOAL.md#start-or-resume). Project #1 is the only live registry. Local reports, board exports and previous handoffs are historical references.

## M00 and P00-BASE

On 2026-12-16 the owner explicitly approved integrating the current tree and carrying incomplete migration and CI checks forward. This is a development baseline, not production acceptance.

| Evidence | Revision or result |
| --- | --- |
| Source | `c97eefea8b7dec6421db00f0f8a102ebe9ab3ee3` |
| Previous remote development | `fce92bf47917402423add1dfbc269c7f47158548` |
| Previous local development | `84d3a4ae99`, an ancestor of the source |
| Candidate tree | `a5aaebbcd70558a106405a68fad730eae76f95fb` |
| [Merge PR 1](https://github.com/erpx-os/erpx-core/pull/1) | `d1f9fee6ee1be2b888a6421271c0c0aa555f23da` |
| Handoff | Clean working tree, no active task claims in migration revision 52054. No coordinator takeover. |
| Candidate checks | Ledger validation, repository structure and locked Cargo workspace check passed locally with compiler warnings. |
| M00-CHECK exception | Native compilation lacked sccache and the attachment probe ran before its worker was built. Retain both failures as historical evidence. Track fixes in [Foundation PR 60](https://github.com/erpx-os/erpx-core/pull/60). |
| Remote verification | Both parents matched the revisions above. The merge tree matched the candidate and the source. The initial Foundation remote pointed at that merge. |

If integration causes a regression, stop dependent work. Compare the affected paths against both parents. Prefer a focused fix. If a full rollback is authorized, review a revert of the merge against parent one in a separate PR and retest subsequent changes. Never reset shared branches or roll back data implicitly.

## Remaining migration work

The baseline ledger reports 3,861 of 4,016 packets migrated, 153 blocked and two pending. Its separate task view records 156 blocked tasks with waivers, due for review on 2026-12-23. Neither count proves feature acceptance.

1. Review `retire.talent.standing-delegation-residue` and `retire.technology.next-read-family-20` against their remaining consumers. Preserve authorization, identity boundaries and attachment handling.
2. Reassess every waived task by owner. Keep source evidence and new checks separate. Reconcile `integration.final` only after the non-acceptance prerequisites are resolved.
3. Review [routes](inventory/routes.csv), [owners](inventory/owners.csv) and [possible jobs](inventory/background-candidates.csv) against the [source inventory](inventory/source.json). A route is a discovery hint. Record the user task, permission, outcome, Dioxus destination and evidence before retiring a capability. Verify API mounts outside the Next tree independently.

## Reproduce the baseline

Use Python 3.11 or newer, with a fresh output directory.

```bash
python3 scripts/docs/foundation-inventory.py . d1f9fee6ee1be2b888a6421271c0c0aa555f23da .scratch/dev/foundation-inventory
diff -ru docs/status/foundation/inventory .scratch/dev/foundation-inventory
```

The immutable inventory is a discovery snapshot. Store reviewed mappings separately. The 136 delivery tasks include six M00 checks, 40 shared tasks and 90 product tasks. A waiver is visible separately and never counted as a passing check.
